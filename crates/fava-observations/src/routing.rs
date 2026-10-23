use lru::LruCache;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Arc;

use fava_event_model::{Event, PreparedEvent};
use nostr::prelude::{EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag};

type FilterKey = (usize, usize);
type Posting = BTreeSet<FilterKey>;

#[derive(Clone)]
enum Anchor {
    Ids(Vec<EventId>),
    Authors(Vec<PublicKey>),
    Tag(SingleLetterTag, Vec<String>),
    Kinds(Vec<Kind>),
    Broad,
    Empty,
}

impl Anchor {
    fn of(filter: &Filter) -> Self {
        if filter.generic_tags.values().any(BTreeSet::is_empty) {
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

pub(super) struct Routing {
    filters: BTreeMap<usize, Registration>,
    next_context: usize,
    scopes: BTreeMap<Option<BTreeSet<RelayUrl>>, usize>,
    contexts: BTreeMap<usize, Context>,
    relay_contexts: BTreeMap<RelayUrl, BTreeSet<usize>>,
    unscoped: Option<usize>,
    completed: LruCache<(EventId, usize), ()>,
}
struct Context {
    scope: Option<BTreeSet<RelayUrl>>,
    references: usize,
    index: Index,
}
impl Default for Routing {
    fn default() -> Self {
        Self {
            filters: BTreeMap::new(),
            next_context: 0,
            scopes: BTreeMap::new(),
            contexts: BTreeMap::new(),
            relay_contexts: BTreeMap::new(),
            unscoped: None,
            completed: LruCache::new(NonZeroUsize::new(16_384).unwrap()),
        }
    }
}
#[derive(Default)]
struct Index {
    ids: BTreeMap<EventId, Posting>,
    authors: BTreeMap<PublicKey, Posting>,
    kinds: BTreeMap<Kind, Posting>,
    tags: BTreeMap<SingleLetterTag, BTreeMap<String, Posting>>,
    broad: Posting,
}

struct Registration {
    generation: usize,
    context: usize,
    filters: Vec<(Arc<Filter>, Anchor)>,
}

impl Routing {
    pub fn insert(
        &mut self,
        view: usize,
        generation: usize,
        filters: &[Arc<Filter>],
        scope: Option<&BTreeSet<RelayUrl>>,
    ) {
        self.remove(view);
        self.completed.clear();
        let scope = scope.cloned();
        let context = if let Some(id) = self.scopes.get(&scope) {
            *id
        } else {
            let id = self.next_context;
            self.next_context += 1;
            if let Some(relays) = &scope {
                for relay in relays {
                    self.relay_contexts
                        .entry(relay.clone())
                        .or_default()
                        .insert(id);
                }
            } else {
                self.unscoped = Some(id);
            }
            self.scopes.insert(scope.clone(), id);
            self.contexts.insert(
                id,
                Context {
                    scope,
                    references: 0,
                    index: Index::default(),
                },
            );
            id
        };
        let context_state = self.contexts.get_mut(&context).unwrap();
        context_state.references += 1;
        let mut entries = Vec::with_capacity(filters.len());
        for (slot, filter) in filters.iter().enumerate() {
            let anchor = Anchor::of(filter);
            context_state.index.edit((view, slot), &anchor, true);
            entries.push((Arc::clone(filter), anchor));
        }
        self.filters.insert(
            view,
            Registration {
                generation,
                context,
                filters: entries,
            },
        );
    }

    pub fn generation(&self, view: usize) -> usize {
        self.filters[&view].generation
    }

    pub fn remove(&mut self, view: usize) {
        if let Some(entries) = self.filters.remove(&view) {
            self.completed.clear();
            let context = self.contexts.get_mut(&entries.context).unwrap();
            for (slot, (_, anchor)) in entries.filters.into_iter().enumerate() {
                context.index.edit((view, slot), &anchor, false);
            }
            context.references -= 1;
            if context.references == 0 {
                let context = self.contexts.remove(&entries.context).unwrap();
                self.scopes.remove(&context.scope);
                if let Some(relays) = context.scope {
                    for relay in relays {
                        let ids = self.relay_contexts.get_mut(&relay).unwrap();
                        ids.remove(&entries.context);
                        if ids.is_empty() {
                            self.relay_contexts.remove(&relay);
                        }
                    }
                } else {
                    self.unscoped = None;
                }
            }
        }
    }

    pub fn pending(&mut self, event: EventId, relays: &BTreeSet<RelayUrl>) -> Vec<usize> {
        let mut eligible = BTreeSet::new();
        eligible.extend(self.unscoped);
        for relay in relays {
            if let Some(contexts) = self.relay_contexts.get(relay) {
                eligible.extend(contexts);
            }
        }
        eligible
            .into_iter()
            .filter(|context| self.completed.get(&(event, *context)).is_none())
            .collect()
    }
    /// Drops the routing memo of an event that left the observations, so a later arrival of the
    /// same event (a stopped publication confirmed by a relay, a restored version) is routed again.
    pub fn forget(&mut self, event: EventId) {
        for context in self.contexts.keys() {
            self.completed.pop(&(event, *context));
        }
    }
    pub fn complete(&mut self, event: EventId, contexts: &[usize]) {
        for context in contexts {
            self.completed.put((event, *context), ());
        }
    }
    #[cfg(test)]
    pub fn memo_state(&self) -> (usize, usize) {
        (self.completed.len(), self.contexts.len())
    }

    pub fn matching(
        &self,
        event: &Event,
        prepared: &PreparedEvent<'_>,
        contexts: &[usize],
        holders: Option<&BTreeSet<usize>>,
    ) -> BTreeMap<usize, Vec<usize>> {
        let mut matching = BTreeMap::<usize, Vec<usize>>::new();
        for context in contexts {
            let candidates = self.contexts[context].index.candidates(event, prepared);
            #[cfg(test)]
            {
                let mut previous = None;
                for (view, _) in &candidates {
                    if !holders.is_some_and(|holders| holders.contains(view))
                        && previous != Some(*view)
                    {
                        super::burst::work(|work| work.candidates += 1);
                        previous = Some(*view);
                    }
                }
            }
            for (view, slot) in candidates {
                if holders.is_some_and(|holders| holders.contains(&view)) {
                    continue;
                }
                let filter = &self.filters[&view].filters[slot].0;
                #[cfg(test)]
                super::burst::work(|work| work.predicates += 1);
                if prepared.matches(filter) {
                    matching.entry(view).or_default().push(slot);
                }
            }
        }
        matching
    }
}

impl Index {
    fn edit(&mut self, key: FilterKey, anchor: &Anchor, insert: bool) {
        match anchor {
            Anchor::Ids(ids) => edit(&mut self.ids, ids.iter().copied(), key, insert),
            Anchor::Authors(authors) => {
                edit(&mut self.authors, authors.iter().copied(), key, insert)
            }
            Anchor::Kinds(kinds) => edit(&mut self.kinds, kinds.iter().copied(), key, insert),
            Anchor::Tag(letter, values) => {
                let tags = self.tags.entry(*letter).or_default();
                edit(tags, values.iter().cloned(), key, insert);
                if tags.is_empty() {
                    self.tags.remove(letter);
                }
            }
            Anchor::Broad if insert => {
                self.broad.insert(key);
            }
            Anchor::Broad => {
                self.broad.remove(&key);
            }
            Anchor::Empty => {}
        }
    }

    fn candidates(&self, event: &Event, prepared: &PreparedEvent<'_>) -> Posting {
        let mut candidates = self.broad.clone();
        for posting in [
            self.ids.get(&event.id),
            self.authors.get(&event.pubkey),
            self.kinds.get(&event.kind),
        ]
        .into_iter()
        .flatten()
        {
            candidates.extend(posting);
        }
        for (tag, value) in prepared.tag_values() {
            if let Some(posting) = self.tags.get(&tag).and_then(|values| values.get(value)) {
                candidates.extend(posting);
            }
        }
        candidates
    }
}

fn edit<K: Ord>(
    map: &mut BTreeMap<K, Posting>,
    keys: impl IntoIterator<Item = K>,
    entry: FilterKey,
    insert: bool,
) {
    for key in keys {
        if insert {
            map.entry(key).or_default().insert(entry);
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
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag, Timestamp};

    #[test]
    fn indexed_candidates_match_a_full_scan_for_alternatives_and_empty_fields() {
        let keys = Keys::generate();
        let other = Keys::generate();
        let event: Event = EventBuilder::new(Kind::TextNote, "matching")
            .tags([Tag::hashtag("rust"), Tag::hashtag("nostr")])
            .custom_created_at(Timestamp::from_secs(10))
            .finalize(&keys)
            .unwrap()
            .into();
        let mut empty_fields = Filter::new();
        empty_fields.ids = Some(BTreeSet::new());
        empty_fields.authors = Some(BTreeSet::new());
        empty_fields.kinds = Some(BTreeSet::new());
        let mut impossible = Filter::new();
        impossible
            .generic_tags
            .insert(SingleLetterTag::from_char('t').unwrap(), BTreeSet::new());
        let filters = [
            Filter::new(),
            Filter::new().ids([event.id, EventId::from_byte_array([0; 32])]),
            Filter::new()
                .authors([other.public_key(), keys.public_key()])
                .hashtag("rust"),
            Filter::new().kinds([Kind::Metadata, Kind::TextNote]),
            Filter::new().hashtags(["absent", "nostr"]),
            Filter::new().hashtag("absent"),
            Filter::new()
                .author(keys.public_key())
                .until(Timestamp::from_secs(9)),
            Filter::new()
                .author(keys.public_key())
                .since(Timestamp::from_secs(11)),
            Filter::new().kind(Kind::Metadata),
            empty_fields,
            impossible,
        ];
        let expected: Vec<_> = filters
            .iter()
            .enumerate()
            .filter_map(|(slot, filter)| {
                fava_event_model::matches_filter(&event, filter).then_some(slot)
            })
            .collect();
        let mut routing = Routing::default();
        routing.insert(
            7,
            1,
            &filters.into_iter().map(Arc::new).collect::<Vec<_>>(),
            None,
        );
        let contexts = routing.pending(event.id, &BTreeSet::new());
        assert_eq!(
            routing.matching(&event, &PreparedEvent::new(&event), &contexts, None)[&7],
            expected
        );
        routing.remove(7);
        let contexts = routing.pending(event.id, &BTreeSet::new());
        assert!(
            routing
                .matching(&event, &PreparedEvent::new(&event), &contexts, None)
                .is_empty()
        );
    }
}
