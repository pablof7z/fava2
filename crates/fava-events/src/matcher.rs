use std::collections::{BTreeSet, HashMap};

use nostr::prelude::{
    Event, EventId, Filter, Kind, MatchEventOptions, PublicKey, SingleLetterTag, Timestamp,
};

pub(crate) type WatchId = u64;

#[derive(Clone)]
enum Anchor {
    Id([u8; 32]),
    HexTag(SingleLetterTag, [u8; 32]),
    Tag(SingleLetterTag, Box<str>),
    Author([u8; 32]),
    Kind(Kind),
    Always,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Registration {
    watch: WatchId,
    since: Option<Timestamp>,
    until: Option<Timestamp>,
}

struct Entry {
    filter: Filter,
    watches: Vec<Registration>,
    checked: u64,
    anchors: Vec<Anchor>,
}

/// Index of canonical filters to the watches that use them.
#[derive(Default)]
pub(crate) struct Matcher {
    entries: Vec<Option<Entry>>,
    free: Vec<usize>,
    by_filter: HashMap<Filter, usize>,
    ids: HashMap<[u8; 32], Vec<usize>>,
    hex_tags: HashMap<SingleLetterTag, HashMap<[u8; 32], Vec<usize>>>,
    tags: HashMap<SingleLetterTag, HashMap<Box<str>, Vec<usize>>>,
    authors: HashMap<[u8; 32], Vec<usize>>,
    kinds: HashMap<Kind, Vec<usize>>,
    always: Vec<usize>,
    probe: u64,
    checks: u64,
}

impl Matcher {
    pub(crate) fn register(&mut self, watch: WatchId, filters: &[Filter]) {
        for filter in filters {
            self.register_filter(watch, filter);
        }
    }

    pub(crate) fn unregister(&mut self, watch: WatchId, filters: &[Filter]) {
        for filter in filters {
            self.unregister_filter(watch, filter);
        }
    }

    pub(crate) fn unregister_watch(&mut self, watch: WatchId) {
        let filters: Vec<_> = self
            .entries
            .iter()
            .filter_map(Option::as_ref)
            .filter(|entry| entry.watches.iter().any(|item| item.watch == watch))
            .map(|entry| entry.filter.clone())
            .collect();
        for filter in filters {
            while self
                .by_filter
                .get(&filter)
                .and_then(|index| self.entries[*index].as_ref())
                .is_some_and(|entry| entry.watches.iter().any(|item| item.watch == watch))
            {
                self.unregister_canonical(watch, &filter);
            }
        }
    }

    pub(crate) fn matching(&mut self, event: &Event) -> Vec<WatchId> {
        self.probe = self.probe.wrapping_add(1);
        if self.probe == 0 {
            for entry in self.entries.iter_mut().filter_map(Option::as_mut) {
                entry.checked = 0;
            }
            self.probe = 1;
        }
        let probe = self.probe;
        let tags = EventTags::new(event);
        let mut candidates = Vec::new();
        if let Some(found) = self.ids.get(&event.id.to_bytes()) {
            candidates.extend_from_slice(found);
        }
        for (letter, values) in &tags.values {
            if *letter == SingleLetterTag::LOWERCASE_E || *letter == SingleLetterTag::LOWERCASE_P {
                if let Some(index) = self.hex_tags.get(letter) {
                    for value in values {
                        if let Some(bytes) = decode_hex_tag(*letter, value)
                            && let Some(found) = index.get(&bytes)
                        {
                            candidates.extend_from_slice(found);
                        }
                    }
                }
            } else if let Some(index) = self.tags.get(letter) {
                for value in values {
                    if let Some(found) = index.get(*value) {
                        candidates.extend_from_slice(found);
                    }
                }
            }
        }
        if let Some(found) = self.authors.get(&event.pubkey.to_bytes()) {
            candidates.extend_from_slice(found);
        }
        if let Some(found) = self.kinds.get(&event.kind) {
            candidates.extend_from_slice(found);
        }
        candidates.extend_from_slice(&self.always);

        let mut watches = BTreeSet::new();
        for index in candidates {
            let Some(entry) = self.entries[index].as_mut() else {
                continue;
            };
            if entry.checked == probe {
                continue;
            }
            entry.checked = probe;
            self.checks = self.checks.saturating_add(1);
            if !entry.filter.match_event(
                event,
                MatchEventOptions::new()
                    .tags(false)
                    .since(false)
                    .until(false),
            ) || !tags_match(&entry.filter, &tags)
            {
                continue;
            }
            for registration in &entry.watches {
                if registration
                    .since
                    .is_none_or(|since| event.created_at >= since)
                    && registration
                        .until
                        .is_none_or(|until| event.created_at <= until)
                {
                    watches.insert(registration.watch);
                }
            }
        }
        watches.into_iter().collect()
    }

    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, u64) {
        (self.by_filter.len(), self.checks)
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.by_filter.is_empty()
    }

    fn register_filter(&mut self, watch: WatchId, filter: &Filter) {
        let since = filter.since;
        let until = filter.until;
        let canonical = canonical(filter);
        if let Some(index) = self.by_filter.get(&canonical).copied() {
            self.entries[index]
                .as_mut()
                .expect("matcher entry missing")
                .watches
                .push(Registration {
                    watch,
                    since,
                    until,
                });
            return;
        }

        let anchors = anchors(&canonical);
        let index = self.free.pop().unwrap_or_else(|| {
            self.entries.push(None);
            self.entries.len() - 1
        });
        self.entries[index] = Some(Entry {
            filter: canonical.clone(),
            watches: vec![Registration {
                watch,
                since,
                until,
            }],
            checked: 0,
            anchors: anchors.clone(),
        });
        self.by_filter.insert(canonical, index);
        for anchor in anchors {
            self.file(index, anchor);
        }
    }

    fn unregister_filter(&mut self, watch: WatchId, filter: &Filter) {
        let canonical = canonical(filter);
        let Some(index) = self.by_filter.get(&canonical).copied() else {
            return;
        };
        let entry = self.entries[index].as_mut().expect("matcher entry missing");
        let registration = Registration {
            watch,
            since: filter.since,
            until: filter.until,
        };
        if let Some(position) = entry.watches.iter().position(|item| *item == registration) {
            entry.watches.swap_remove(position);
        }
        if entry.watches.is_empty() {
            self.remove_entry(index, &canonical);
        }
    }

    fn unregister_canonical(&mut self, watch: WatchId, canonical: &Filter) {
        let Some(index) = self.by_filter.get(canonical).copied() else {
            return;
        };
        let entry = self.entries[index].as_mut().expect("matcher entry missing");
        if let Some(position) = entry.watches.iter().position(|item| item.watch == watch) {
            entry.watches.swap_remove(position);
        }
        if !entry.watches.is_empty() {
            return;
        }
        self.remove_entry(index, canonical);
    }

    fn remove_entry(&mut self, index: usize, canonical: &Filter) {
        let entry = self.entries[index].take().expect("matcher entry missing");
        self.by_filter.remove(canonical);
        for anchor in entry.anchors {
            self.unfile(index, anchor);
        }
        self.free.push(index);
    }

    fn file(&mut self, index: usize, anchor: Anchor) {
        match anchor {
            Anchor::Id(value) => self.ids.entry(value).or_default().push(index),
            Anchor::HexTag(letter, value) => self
                .hex_tags
                .entry(letter)
                .or_default()
                .entry(value)
                .or_default()
                .push(index),
            Anchor::Tag(letter, value) => self
                .tags
                .entry(letter)
                .or_default()
                .entry(value)
                .or_default()
                .push(index),
            Anchor::Author(value) => self.authors.entry(value).or_default().push(index),
            Anchor::Kind(value) => self.kinds.entry(value).or_default().push(index),
            Anchor::Always => self.always.push(index),
        }
    }

    fn unfile(&mut self, index: usize, anchor: Anchor) {
        match anchor {
            Anchor::Id(value) => remove_index(&mut self.ids, &value, index),
            Anchor::HexTag(letter, value) => {
                if let Some(values) = self.hex_tags.get_mut(&letter) {
                    remove_index(values, &value, index);
                    if values.is_empty() {
                        self.hex_tags.remove(&letter);
                    }
                }
            }
            Anchor::Tag(letter, value) => {
                if let Some(values) = self.tags.get_mut(&letter) {
                    remove_index(values, &value, index);
                    if values.is_empty() {
                        self.tags.remove(&letter);
                    }
                }
            }
            Anchor::Author(value) => remove_index(&mut self.authors, &value, index),
            Anchor::Kind(value) => remove_index(&mut self.kinds, &value, index),
            Anchor::Always => self.always.retain(|candidate| *candidate != index),
        }
    }
}

fn remove_index<K>(map: &mut HashMap<K, Vec<usize>>, key: &K, index: usize)
where
    K: Eq + std::hash::Hash,
{
    if let Some(entries) = map.get_mut(key) {
        entries.retain(|candidate| *candidate != index);
        if entries.is_empty() {
            map.remove(key);
        }
    }
}

fn canonical(filter: &Filter) -> Filter {
    let mut filter = filter.clone();
    filter.limit = None;
    filter.since = None;
    filter.until = None;
    filter
}

fn anchors(filter: &Filter) -> Vec<Anchor> {
    if filter.generic_tags.values().any(BTreeSet::is_empty) {
        return Vec::new();
    }
    if let Some(ids) = filter.ids.as_ref().filter(|ids| !ids.is_empty()) {
        return ids.iter().map(|id| Anchor::Id(id.to_bytes())).collect();
    }

    let preferred = [
        SingleLetterTag::LOWERCASE_E,
        SingleLetterTag::LOWERCASE_P,
        SingleLetterTag::LOWERCASE_A,
        SingleLetterTag::LOWERCASE_Q,
    ];
    if let Some((letter, values)) = preferred
        .iter()
        .filter_map(|letter| {
            filter
                .generic_tags
                .get(letter)
                .map(|values| (*letter, values))
        })
        .min_by_key(|(_, values)| values.len())
    {
        return tag_anchors(letter, values);
    }
    if let Some(authors) = filter
        .authors
        .as_ref()
        .filter(|authors| !authors.is_empty())
    {
        return authors
            .iter()
            .map(|author| Anchor::Author(author.to_bytes()))
            .collect();
    }
    if let Some((letter, values)) = filter
        .generic_tags
        .iter()
        .min_by_key(|(_, values)| values.len())
    {
        return tag_anchors(*letter, values);
    }
    if let Some(kinds) = filter.kinds.as_ref().filter(|kinds| !kinds.is_empty()) {
        return kinds.iter().copied().map(Anchor::Kind).collect();
    }
    vec![Anchor::Always]
}

fn tag_anchors(letter: SingleLetterTag, values: &BTreeSet<String>) -> Vec<Anchor> {
    if letter == SingleLetterTag::LOWERCASE_E || letter == SingleLetterTag::LOWERCASE_P {
        values
            .iter()
            .filter_map(|value| decode_hex_tag(letter, value))
            .map(|value| Anchor::HexTag(letter, value))
            .collect()
    } else {
        values
            .iter()
            .map(|value| Anchor::Tag(letter, value.clone().into_boxed_str()))
            .collect()
    }
}

fn decode_hex_tag(letter: SingleLetterTag, value: &str) -> Option<[u8; 32]> {
    if letter == SingleLetterTag::LOWERCASE_E {
        EventId::from_hex(value).ok().map(|id| id.to_bytes())
    } else {
        PublicKey::from_hex(value).ok().map(|key| key.to_bytes())
    }
}

struct EventTags<'a> {
    values: HashMap<SingleLetterTag, Vec<&'a str>>,
}

impl<'a> EventTags<'a> {
    fn new(event: &'a Event) -> Self {
        let mut values: HashMap<SingleLetterTag, Vec<&str>> = HashMap::new();
        for tag in event.tags.iter() {
            if let (Some(letter), Some(value)) = (tag.single_letter_tag(), tag.content()) {
                values.entry(letter).or_default().push(value);
            }
        }
        Self { values }
    }
}

fn tags_match(filter: &Filter, event: &EventTags<'_>) -> bool {
    filter.generic_tags.iter().all(|(letter, wanted)| {
        !wanted.is_empty()
            && event
                .values
                .get(letter)
                .is_some_and(|actual| wanted.iter().any(|want| actual.contains(&want.as_str())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Instant;

    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag};

    struct CountingAllocator;
    static COUNT: AtomicBool = AtomicBool::new(false);
    static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if COUNT.load(Ordering::Relaxed) {
                ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            }
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    fn event(keys: &Keys, index: u64, tags: Vec<Tag>) -> Event {
        EventBuilder::new(Kind::TextNote, index.to_string())
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(index + 10))
            .finalize(keys)
            .unwrap()
    }

    #[test]
    fn filing_uses_the_decision_order() {
        let keys = Keys::generate();
        let other = Keys::generate();
        let sample = event(&keys, 1, vec![]);
        let cases = [
            Filter::new().id(sample.id).author(other.public_key()),
            Filter::new().event(sample.id).author(other.public_key()),
            Filter::new()
                .author(other.public_key())
                .custom_tag(SingleLetterTag::LOWERCASE_H, "g"),
            Filter::new()
                .custom_tag(SingleLetterTag::LOWERCASE_H, "g")
                .kind(Kind::TextNote),
            Filter::new().kind(Kind::TextNote),
            Filter::new(),
        ];
        assert!(matches!(anchors(&cases[0])[0], Anchor::Id(_)));
        assert!(matches!(
            anchors(&cases[1])[0],
            Anchor::HexTag(SingleLetterTag::LOWERCASE_E, _)
        ));
        assert!(matches!(anchors(&cases[2])[0], Anchor::Author(_)));
        assert!(matches!(
            anchors(&cases[3])[0],
            Anchor::Tag(SingleLetterTag::LOWERCASE_H, _)
        ));
        assert!(matches!(
            anchors(&cases[4])[0],
            Anchor::Kind(Kind::TextNote)
        ));
        assert!(matches!(anchors(&cases[5])[0], Anchor::Always));

        let preferred = Filter::new()
            .custom_tag(SingleLetterTag::LOWERCASE_A, "a")
            .custom_tag(SingleLetterTag::LOWERCASE_A, "b")
            .custom_tag(SingleLetterTag::LOWERCASE_Q, "q");
        assert!(matches!(
            anchors(&preferred)[0],
            Anchor::Tag(SingleLetterTag::LOWERCASE_Q, _)
        ));
    }

    #[test]
    fn limit_since_and_until_share_one_entry_but_keep_per_watch_bounds() {
        let keys = Keys::generate();
        let sample = event(&keys, 50, vec![]);
        let base = Filter::new().author(keys.public_key());
        let filters = [
            base.clone().limit(1),
            base.clone().since(Timestamp::from_secs(100)),
            base.until(Timestamp::from_secs(20)),
        ];
        let mut matcher = Matcher::default();
        for (watch, filter) in filters.iter().enumerate() {
            matcher.register(watch as u64, std::slice::from_ref(filter));
        }
        assert_eq!(matcher.by_filter.len(), 1);
        assert_eq!(matcher.matching(&sample), vec![0]);
    }

    #[test]
    fn empty_id_author_and_kind_sets_are_absent_but_empty_tags_are_nowhere() {
        let mut id = Filter::new().kind(Kind::TextNote);
        id.ids = Some(BTreeSet::new());
        let mut author = Filter::new().kind(Kind::TextNote);
        author.authors = Some(BTreeSet::new());
        let mut kind = Filter::new();
        kind.kinds = Some(BTreeSet::new());
        assert!(matches!(anchors(&id)[0], Anchor::Kind(_)));
        assert!(matches!(anchors(&author)[0], Anchor::Kind(_)));
        assert!(matches!(anchors(&kind)[0], Anchor::Always));

        let mut tag = Filter::new().kind(Kind::TextNote);
        tag.generic_tags
            .insert(SingleLetterTag::LOWERCASE_H, BTreeSet::new());
        assert!(anchors(&tag).is_empty());
        let mut matcher = Matcher::default();
        matcher.register(1, &[tag]);
        assert!(
            matcher
                .matching(&event(&Keys::generate(), 1, vec![]))
                .is_empty()
        );
    }

    #[test]
    fn decoded_hex_and_borrowed_string_probes_allocate_nothing() {
        let keys = Keys::generate();
        let target = event(&keys, 1, vec![]);
        let p = keys.public_key().to_hex();
        let e = target.id.to_hex();
        let sample = event(
            &keys,
            2,
            vec![
                Tag::parse(["e", e.as_str()]).unwrap(),
                Tag::parse(["p", p.as_str()]).unwrap(),
                Tag::parse(["h", "group"]).unwrap(),
            ],
        );
        let mut matcher = Matcher::default();
        matcher.register(1, &[Filter::new().event(target.id)]);
        matcher.register(2, &[Filter::new().pubkey(keys.public_key())]);
        matcher.register(
            3,
            &[Filter::new().custom_tag(SingleLetterTag::LOWERCASE_H, "group")],
        );
        let tags = EventTags::new(&sample);
        let group = Filter::new().custom_tag(SingleLetterTag::LOWERCASE_H, "group");
        ALLOCATIONS.store(0, Ordering::Relaxed);
        COUNT.store(true, Ordering::Relaxed);
        assert!(
            matcher.hex_tags[&SingleLetterTag::LOWERCASE_E].contains_key(&target.id.to_bytes())
        );
        assert!(
            matcher.hex_tags[&SingleLetterTag::LOWERCASE_P]
                .contains_key(&keys.public_key().to_bytes())
        );
        assert!(matcher.tags[&SingleLetterTag::LOWERCASE_H].contains_key("group"));
        assert!(tags_match(&group, &tags));
        COUNT.store(false, Ordering::Relaxed);
        assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn prebuilt_tag_check_matches_nostr_for_ten_thousand_pairs() {
        let keys = Keys::generate();
        for index in 0..10_000 {
            let value = format!("g{}", index % 17);
            let sample = event(
                &keys,
                index,
                vec![Tag::parse(["h", value.as_str()]).unwrap()],
            );
            let wanted = format!("g{}", (index * 7) % 17);
            let filter = Filter::new().custom_tag(SingleLetterTag::LOWERCASE_H, wanted);
            let tags = EventTags::new(&sample);
            assert_eq!(
                tags_match(&filter, &tags),
                filter.match_event(&sample, MatchEventOptions::unmatch().tags(true))
            );
        }
    }

    fn seeded_filters(events: &[Event]) -> Vec<Filter> {
        (0..2_000)
            .map(|index| match index % 8 {
                0 => Filter::new().id(events[index % events.len()].id),
                1 => Filter::new().author(events[index % events.len()].pubkey),
                2 => Filter::new().kind(if index % 3 == 0 {
                    Kind::Metadata
                } else {
                    Kind::TextNote
                }),
                3 => Filter::new()
                    .custom_tag(SingleLetterTag::LOWERCASE_H, format!("g{}", index % 17)),
                4 => Filter::new()
                    .author(events[index % events.len()].pubkey)
                    .since(Timestamp::from_secs((index % 100) as u64)),
                5 => {
                    let mut filter = Filter::new().kind(Kind::TextNote);
                    filter.ids = Some(BTreeSet::new());
                    filter
                }
                6 => {
                    let mut filter = Filter::new();
                    filter
                        .generic_tags
                        .insert(SingleLetterTag::LOWERCASE_H, BTreeSet::new());
                    filter
                }
                _ => Filter::new(),
            })
            .collect()
    }

    #[test]
    fn differential_matches_linear_under_register_drop_and_refilter() {
        let keys: Vec<_> = (0..32).map(|_| Keys::generate()).collect();
        let events: Vec<_> = (0..128)
            .map(|index| {
                event(
                    &keys[index % keys.len()],
                    index as u64,
                    vec![Tag::parse(vec!["h".to_owned(), format!("g{}", index % 17)]).unwrap()],
                )
            })
            .collect();
        let filters = seeded_filters(&events);
        let mut active: HashMap<u64, Filter> = HashMap::new();
        let mut matcher = Matcher::default();
        for (watch, filter) in filters.into_iter().enumerate() {
            matcher.register(watch as u64, std::slice::from_ref(&filter));
            active.insert(watch as u64, filter);
        }
        let mut random = 0x9e37_79b9_7f4a_7c15_u64;
        for step in 0..5_000 {
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let watch = random % 2_000;
            if step % 11 == 0 {
                if let Some(old) = active.remove(&watch) {
                    matcher.unregister(watch, &[old]);
                }
            } else if step % 7 == 0 {
                if let Some(old) = active.remove(&watch) {
                    matcher.unregister(watch, &[old]);
                }
                let filter = seeded_filters(&events)[(random as usize) % 2_000].clone();
                matcher.register(watch, std::slice::from_ref(&filter));
                active.insert(watch, filter);
            }
            let sample = &events[(random as usize) % events.len()];
            let actual: BTreeSet<_> = matcher.matching(sample).into_iter().collect();
            let expected: BTreeSet<_> = active
                .iter()
                .filter(|(_, filter)| filter.match_event(sample, MatchEventOptions::default()))
                .map(|(watch, _)| *watch)
                .collect();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn decision_nine_matcher_counts_are_index_bounded() {
        let authors: Vec<_> = (0..10_000).map(|_| Keys::generate()).collect();
        let sample = event(&authors[0], 1, vec![]);
        let mut profiles = Matcher::default();
        for (watch, author) in authors.iter().enumerate() {
            profiles.register(
                watch as u64,
                &[Filter::new()
                    .author(author.public_key())
                    .kind(Kind::Metadata)],
            );
        }
        let before = profiles.checks;
        assert!(profiles.matching(&sample).is_empty());
        assert_eq!(profiles.checks - before, 1);

        let mut identical = Matcher::default();
        for watch in 0..10_000 {
            identical.register(watch, &[Filter::new().author(sample.pubkey)]);
        }
        let before = identical.checks;
        assert_eq!(identical.matching(&sample).len(), 10_000);
        assert_eq!(identical.by_filter.len(), 1);
        assert_eq!(identical.checks - before, 1);

        let mut live_kinds = Matcher::default();
        for watch in 0..1_000 {
            live_kinds.register(
                watch,
                &[Filter::new()
                    .kind(Kind::TextNote)
                    .since(Timestamp::from_secs(watch))],
            );
        }
        let before = live_kinds.checks;
        let _ = live_kinds.matching(&sample);
        assert_eq!(live_kinds.by_filter.len(), 1);
        assert_eq!(live_kinds.checks - before, 1);

        let mut huge = Matcher::default();
        huge.register(
            1,
            &[Filter::new()
                .authors(authors.iter().map(Keys::public_key))
                .kind(Kind::TextNote)],
        );
        let outsider = event(&Keys::generate(), 2, vec![]);
        let before = huge.checks;
        assert!(huge.matching(&outsider).is_empty());
        assert_eq!(huge.checks - before, 0);
    }

    #[test]
    #[ignore = "records the matcher linear baseline"]
    fn bench() {
        let keys: Vec<_> = (0..64).map(|_| Keys::generate()).collect();
        let events: Vec<_> = (0..1_000)
            .map(|i| event(&keys[i % keys.len()], i as u64, vec![]))
            .collect();
        let filters: Vec<_> = (0..10_000)
            .map(|i| {
                Filter::new()
                    .author(keys[i % keys.len()].public_key())
                    .kind(Kind::TextNote)
            })
            .collect();
        let mut matcher = Matcher::default();
        for (watch, filter) in filters.iter().enumerate() {
            matcher.register(watch as u64, std::slice::from_ref(filter));
        }
        let started = Instant::now();
        let linear: usize = events
            .iter()
            .map(|event| {
                filters
                    .iter()
                    .filter(|filter| filter.match_event(event, MatchEventOptions::default()))
                    .count()
            })
            .sum();
        let linear_time = started.elapsed();
        let started = Instant::now();
        let indexed: usize = events
            .iter()
            .map(|event| matcher.matching(event).len())
            .sum();
        let indexed_time = started.elapsed();
        assert_eq!(indexed, linear);
        println!(
            "matcher before linear={linear_time:?} indexed={indexed_time:?} matches={indexed}"
        );
    }
}
