//! Inverted anchor-based index over NIP-01 filters, shared by observations and relays.

use std::collections::{BTreeMap, BTreeSet};

use crate::{EventId, FilterSnapshot, FilterTagMask, PreparedEvent, PublicKey, SingleLetterTag};

type Posting<K> = BTreeSet<(K, usize)>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Anchor {
    Ids(Vec<EventId>),
    Authors(Vec<PublicKey>),
    Tag(SingleLetterTag, Vec<String>),
    Kinds(Vec<u16>),
    Broad,
    Empty,
}

impl Anchor {
    fn of(filter: &FilterSnapshot) -> Self {
        if filter.matches_nothing() {
            return Self::Empty;
        }
        if let Some(ids) = &filter.ids
            && !ids.is_empty()
        {
            return Self::Ids(ids.iter().copied().collect());
        }
        if let Some(authors) = &filter.authors
            && !authors.is_empty()
        {
            return Self::Authors(authors.iter().copied().collect());
        }
        if let Some((tag, values)) = filter
            .generic_tags
            .iter()
            .min_by_key(|(_, values)| values.len())
        {
            return Self::Tag(*tag, values.iter().cloned().collect());
        }
        if let Some(kinds) = &filter.kinds
            && !kinds.is_empty()
        {
            return Self::Kinds(kinds.iter().copied().collect());
        }
        Self::Broad
    }
}

/// Inverted index mapping registered keys (`K`) and their NIP-01 filters to matching events.
#[derive(Debug, Clone)]
pub struct FilterIndex<K: Ord + Clone> {
    entries: BTreeMap<K, Vec<(FilterSnapshot, Anchor)>>,
    ids: BTreeMap<EventId, Posting<K>>,
    authors: BTreeMap<PublicKey, Posting<K>>,
    kinds: BTreeMap<u16, Posting<K>>,
    tags: BTreeMap<SingleLetterTag, BTreeMap<String, Posting<K>>>,
    broad: Posting<K>,
    tag_letter_counts: [usize; 52],
    tag_mask: FilterTagMask,
}

impl<K: Ord + Clone> Default for FilterIndex<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Ord + Clone> FilterIndex<K> {
    /// Creates an empty filter index.
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            ids: BTreeMap::new(),
            authors: BTreeMap::new(),
            kinds: BTreeMap::new(),
            tags: BTreeMap::new(),
            broad: BTreeSet::new(),
            tag_letter_counts: [0; 52],
            tag_mask: FilterTagMask::EMPTY,
        }
    }

    /// Active single-letter tag predicates across all indexed (non-empty) filters.
    pub fn tag_mask(&self) -> FilterTagMask {
        self.tag_mask
    }

    /// Registers or replaces the filters associated with `key`.
    pub fn insert(&mut self, key: K, filters: Vec<FilterSnapshot>) {
        self.remove(&key);
        let mut stored = Vec::with_capacity(filters.len());
        for (slot, filter) in filters.into_iter().enumerate() {
            let anchor = Anchor::of(&filter);
            if anchor != Anchor::Empty {
                self.edit_tag_mask(&filter, true);
            }
            self.edit_anchor((key.clone(), slot), &anchor, true);
            stored.push((filter, anchor));
        }
        self.entries.insert(key, stored);
    }

    /// Removes `key` and all of its indexed filters. Returns `true` if `key` was present.
    pub fn remove(&mut self, key: &K) -> bool {
        let Some(stored) = self.entries.remove(key) else {
            return false;
        };
        for (slot, (filter, anchor)) in stored.into_iter().enumerate() {
            if anchor != Anchor::Empty {
                self.edit_tag_mask(&filter, false);
            }
            self.edit_anchor((key.clone(), slot), &anchor, false);
        }
        true
    }

    /// Whether no keys are registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of registered keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Deduplicated matching keys in ascending key order.
    pub fn matching(&self, prepared: &PreparedEvent<'_>) -> Vec<K> {
        let mut matched = Vec::new();
        for (key, slot) in self.candidates(prepared) {
            if matched.last().is_some_and(|last| last == key) {
                continue;
            }
            let filter = &self.entries[key][*slot].0;
            if prepared.matches(filter) {
                matched.push(key.clone());
            }
        }
        matched
    }

    /// Slot-preserving matches with an optional key skip predicate.
    ///
    /// Keys for which `skip(key)` returns `true` are omitted without evaluating their filters.
    pub fn matching_slots(
        &self,
        prepared: &PreparedEvent<'_>,
        skip: impl Fn(&K) -> bool,
    ) -> BTreeMap<K, Vec<usize>> {
        let mut matched = BTreeMap::<K, Vec<usize>>::new();
        for (key, slot) in self.candidates(prepared) {
            if skip(key) {
                continue;
            }
            let filter = &self.entries[key][*slot].0;
            if prepared.matches(filter) {
                matched.entry(key.clone()).or_default().push(*slot);
            }
        }
        matched
    }

    fn edit_tag_mask(&mut self, filter: &FilterSnapshot, insert: bool) {
        for &letter in filter.generic_tags.keys() {
            let idx = FilterTagMask::bit_index(letter);
            if insert {
                if self.tag_letter_counts[idx] == 0 {
                    self.tag_mask.insert(letter);
                }
                self.tag_letter_counts[idx] += 1;
            } else {
                self.tag_letter_counts[idx] -= 1;
                if self.tag_letter_counts[idx] == 0 {
                    self.tag_mask.remove(letter);
                }
            }
        }
    }

    fn edit_anchor(&mut self, entry: (K, usize), anchor: &Anchor, insert: bool) {
        match anchor {
            Anchor::Ids(ids) => edit_bucket(&mut self.ids, ids.iter().copied(), entry, insert),
            Anchor::Authors(authors) => {
                edit_bucket(&mut self.authors, authors.iter().copied(), entry, insert)
            }
            Anchor::Kinds(kinds) => {
                edit_bucket(&mut self.kinds, kinds.iter().copied(), entry, insert)
            }
            Anchor::Tag(letter, values) => {
                if insert {
                    let tags = self.tags.entry(*letter).or_default();
                    edit_bucket(tags, values.iter().cloned(), entry, true);
                } else if let Some(tags) = self.tags.get_mut(letter) {
                    edit_bucket(tags, values.iter().cloned(), entry, false);
                    if tags.is_empty() {
                        self.tags.remove(letter);
                    }
                }
            }
            Anchor::Broad if insert => {
                self.broad.insert(entry);
            }
            Anchor::Broad => {
                self.broad.remove(&entry);
            }
            Anchor::Empty => {}
        }
    }

    fn candidates<'a>(&'a self, prepared: &PreparedEvent<'_>) -> BTreeSet<&'a (K, usize)> {
        let event = prepared.event();
        let mut candidates: BTreeSet<&(K, usize)> = self.broad.iter().collect();
        for posting in [
            self.ids.get(&event.id),
            self.authors.get(&event.pubkey),
            self.kinds.get(&event.kind),
        ]
        .into_iter()
        .flatten()
        {
            candidates.extend(posting.iter());
        }
        for (tag, value) in prepared.tag_values() {
            if let Some(posting) = self.tags.get(&tag).and_then(|values| values.get(value)) {
                candidates.extend(posting.iter());
            }
        }
        candidates
    }
}

fn edit_bucket<B: Ord, K: Ord + Clone>(
    map: &mut BTreeMap<B, Posting<K>>,
    keys: impl IntoIterator<Item = B>,
    entry: (K, usize),
    insert: bool,
) {
    for key in keys {
        if insert {
            map.entry(key).or_default().insert(entry.clone());
        } else if let Some(posting) = map.get_mut(&key) {
            posting.remove(&entry);
            if posting.is_empty() {
                map.remove(&key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, KIND_METADATA, KIND_TEXT_NOTE, Tag, Tags, Timestamp, compute_id};

    fn make_event(author_byte: u8, kind: u16, created_at: u64, tags: Vec<Tag>) -> Event {
        let pubkey = PublicKey::from_byte_array([author_byte; 32]);
        let created_at = Timestamp::from_secs(created_at);
        let tags = Tags::from_list(tags);
        Event {
            id: compute_id(&pubkey, &created_at, kind, &tags, ""),
            pubkey,
            created_at,
            kind,
            tags,
            content: String::new(),
            sig: None,
        }
    }

    #[test]
    fn anchor_selectivity_prefers_empty_then_ids_authors_smallest_tag_kinds_broad() {
        let id = EventId::from_byte_array([1; 32]);
        let author = PublicKey::from_byte_array([2; 32]);

        let mut empty_ids = FilterSnapshot::new().author(author).kind(KIND_TEXT_NOTE);
        empty_ids.ids = Some(BTreeSet::new());
        assert_eq!(Anchor::of(&empty_ids), Anchor::Empty);

        let mut empty_authors = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        empty_authors.authors = Some(BTreeSet::new());
        assert_eq!(Anchor::of(&empty_authors), Anchor::Empty);

        let mut empty_kinds = FilterSnapshot::new().hashtag("rust");
        empty_kinds.kinds = Some(BTreeSet::new());
        assert_eq!(Anchor::of(&empty_kinds), Anchor::Empty);

        let empty_tag = FilterSnapshot::new()
            .id(id)
            .custom_tags(SingleLetterTag::LOWERCASE_T, Vec::<String>::new());
        assert_eq!(Anchor::of(&empty_tag), Anchor::Empty);

        let with_id = FilterSnapshot::new()
            .id(id)
            .author(author)
            .hashtag("rust")
            .kind(KIND_TEXT_NOTE);
        assert_eq!(Anchor::of(&with_id), Anchor::Ids(vec![id]));

        let with_author = FilterSnapshot::new()
            .author(author)
            .hashtag("rust")
            .kind(KIND_TEXT_NOTE);
        assert_eq!(Anchor::of(&with_author), Anchor::Authors(vec![author]));

        let with_tags = FilterSnapshot::new()
            .hashtags(["a", "b", "c"])
            .custom_tag(SingleLetterTag::LOWERCASE_D, "slug")
            .kind(KIND_TEXT_NOTE);
        assert_eq!(
            Anchor::of(&with_tags),
            Anchor::Tag(SingleLetterTag::LOWERCASE_D, vec!["slug".into()])
        );

        let with_kind = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        assert_eq!(Anchor::of(&with_kind), Anchor::Kinds(vec![KIND_TEXT_NOTE]));

        let broad = FilterSnapshot::new().since(Timestamp::from_secs(10));
        assert_eq!(Anchor::of(&broad), Anchor::Broad);
    }

    #[test]
    fn empty_array_filters_are_not_placed_in_broad_and_never_match() {
        let mut index = FilterIndex::<&str>::new();

        let mut empty_ids = FilterSnapshot::new();
        empty_ids.ids = Some(BTreeSet::new());
        let mut empty_authors = FilterSnapshot::new();
        empty_authors.authors = Some(BTreeSet::new());
        let mut empty_kinds = FilterSnapshot::new();
        empty_kinds.kinds = Some(BTreeSet::new());
        let empty_tags =
            FilterSnapshot::new().custom_tags(SingleLetterTag::LOWERCASE_T, Vec::<String>::new());

        index.insert("ids", vec![empty_ids]);
        index.insert("authors", vec![empty_authors]);
        index.insert("kinds", vec![empty_kinds]);
        index.insert("tags", vec![empty_tags]);

        assert!(index.broad.is_empty());
        assert!(index.ids.is_empty());
        assert!(index.authors.is_empty());
        assert!(index.kinds.is_empty());
        assert!(index.tags.is_empty());
        assert_eq!(index.len(), 4);

        let event = make_event(1, KIND_TEXT_NOTE, 10, vec![Tag::hashtag("rust")]);
        let prepared = PreparedEvent::new(&event);
        assert!(index.matching(&prepared).is_empty());
        assert!(index.matching_slots(&prepared, |_| false).is_empty());
    }

    #[test]
    fn matches_deduplicates_keys_and_preserves_slots_with_skip() {
        let event = make_event(
            1,
            KIND_TEXT_NOTE,
            100,
            vec![Tag::hashtag("rust"), Tag::identifier("doc")],
        );
        let other = make_event(2, KIND_METADATA, 100, vec![]);

        let mut index = FilterIndex::<usize>::new();
        assert!(index.is_empty());
        index.insert(
            1,
            vec![
                FilterSnapshot::new().id(event.id),
                FilterSnapshot::new().kind(KIND_METADATA),
                FilterSnapshot::new().hashtag("rust"),
            ],
        );
        index.insert(2, vec![FilterSnapshot::new().author(event.pubkey)]);
        index.insert(3, vec![FilterSnapshot::new().kind(KIND_METADATA)]);
        index.insert(
            4,
            vec![FilterSnapshot::new().since(Timestamp::from_secs(50))],
        );
        assert_eq!(index.len(), 4);

        let prepared = PreparedEvent::new(&event);
        assert_eq!(index.matching(&prepared), vec![1, 2, 4]);
        assert_eq!(
            index.matching_slots(&prepared, |key| *key == 2),
            BTreeMap::from([(1, vec![0, 2]), (4, vec![0])])
        );

        let other_prepared = PreparedEvent::new(&other);
        assert_eq!(index.matching(&other_prepared), vec![1, 3, 4]);
        assert_eq!(
            index.matching_slots(&other_prepared, |_| false),
            BTreeMap::from([(1, vec![1]), (3, vec![0]), (4, vec![0])])
        );
    }

    #[test]
    fn replace_and_remove_clean_up_all_buckets() {
        let event = make_event(1, KIND_TEXT_NOTE, 10, vec![Tag::hashtag("rust")]);
        let mut index = FilterIndex::<usize>::new();

        index.insert(
            1,
            vec![
                FilterSnapshot::new().id(event.id),
                FilterSnapshot::new().author(event.pubkey),
                FilterSnapshot::new().hashtag("rust"),
                FilterSnapshot::new().kind(KIND_TEXT_NOTE),
                FilterSnapshot::new(),
            ],
        );
        assert_eq!(index.len(), 1);
        assert_eq!(index.matching(&PreparedEvent::new(&event)), vec![1]);

        // Re-inserting replaces old filters completely.
        index.insert(1, vec![FilterSnapshot::new().kind(KIND_METADATA)]);
        assert_eq!(index.len(), 1);
        assert!(index.ids.is_empty());
        assert!(index.authors.is_empty());
        assert!(index.tags.is_empty());
        assert!(index.broad.is_empty());
        assert!(index.matching(&PreparedEvent::new(&event)).is_empty());

        assert!(index.remove(&1));
        assert!(!index.remove(&1));
        assert!(index.is_empty());
        assert!(index.kinds.is_empty());
        assert_eq!(index.tag_mask(), FilterTagMask::EMPTY);
    }

    #[test]
    fn tag_mask_tracks_active_filter_tag_letters_across_anchors_and_mutations() {
        let author = PublicKey::from_byte_array([7; 32]);
        let mut index = FilterIndex::<usize>::new();
        assert_eq!(index.tag_mask(), FilterTagMask::EMPTY);

        // Author-anchored filter with a #t predicate still contributes #t to tag_mask.
        index.insert(1, vec![FilterSnapshot::new().author(author).hashtag("rust")]);
        assert!(index.tag_mask().contains(SingleLetterTag::LOWERCASE_T));
        assert!(!index.tag_mask().contains(SingleLetterTag::LOWERCASE_P));

        // Second key adds #p and shares #t.
        index.insert(
            2,
            vec![
                FilterSnapshot::new()
                    .hashtag("nostr")
                    .pubkey(author),
            ],
        );
        assert!(index.tag_mask().contains(SingleLetterTag::LOWERCASE_T));
        assert!(index.tag_mask().contains(SingleLetterTag::LOWERCASE_P));

        // Empty-anchor filter contributes nothing to tag_mask.
        let empty_tag =
            FilterSnapshot::new().custom_tags(SingleLetterTag::LOWERCASE_E, Vec::<String>::new());
        index.insert(3, vec![empty_tag]);
        assert!(!index.tag_mask().contains(SingleLetterTag::LOWERCASE_E));

        // Removing key 1 keeps #t because key 2 still needs it.
        assert!(index.remove(&1));
        assert!(index.tag_mask().contains(SingleLetterTag::LOWERCASE_T));
        assert!(index.tag_mask().contains(SingleLetterTag::LOWERCASE_P));

        // Replacing key 2 with kind-only filter clears both #t and #p.
        index.insert(2, vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
        assert_eq!(index.tag_mask(), FilterTagMask::EMPTY);
    }
}
