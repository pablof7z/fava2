#![allow(dead_code, unused_macros)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use fava_event_model::{EventRecord, ManualClock, Retention, Source, VerifiedEvent};
use fava_event_store::EventStore;
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, MatchEventOptions, PublicKey,
    RelayUrl, SecretKey, SingleLetterTag, Tag, Timestamp,
};

static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

/// Adapter supplied by each store implementation to the shared suite.
trait StoreFixture: Sized {
    type Store: EventStore + Clone;

    const FILE_BACKED: bool = false;

    /// Creates an empty store at `path` using the supplied shared clock.
    fn create(clock: ManualClock, path: &Path) -> Self;

    /// Opens an existing file store. File-backed fixtures override this.
    fn open(_clock: ManualClock, _path: &Path) -> Self {
        panic!("open is only available for file-backed fixtures")
    }

    /// Returns a clone of the fixture's current store handle.
    fn store(&self) -> Self::Store;

    /// Closes and reopens a file store in place. File-backed fixtures override this.
    fn reopen(&mut self) {
        panic!("reopen is only available for file-backed fixtures")
    }
}

struct Harness<F: StoreFixture> {
    fixture: Option<F>,
    clock: ManualClock,
    path: PathBuf,
}

impl<F: StoreFixture> Harness<F> {
    fn new(now: u64) -> Self {
        let path = unique_path();
        cleanup(&path);
        let clock = ManualClock::new(Timestamp::from_secs(now));
        let fixture = F::create(clock.clone(), &path);
        Self {
            fixture: Some(fixture),
            clock,
            path,
        }
    }

    fn store(&self) -> F::Store {
        self.fixture.as_ref().unwrap().store()
    }

    fn reopen(&mut self) {
        self.fixture.as_mut().unwrap().reopen();
    }
}

impl<F: StoreFixture> Drop for Harness<F> {
    fn drop(&mut self) {
        drop(self.fixture.take());
        cleanup(&self.path);
    }
}

struct CleanupPath(PathBuf);

impl Drop for CleanupPath {
    fn drop(&mut self) {
        cleanup(&self.0);
    }
}

fn unique_path() -> PathBuf {
    let sequence = NEXT_PATH.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "fava-event-store-conformance-{}-{sequence}.db",
        std::process::id()
    ))
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut value = OsString::from(path.as_os_str());
    value.push(suffix);
    PathBuf::from(value)
}

fn cleanup(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(suffixed(path, "-wal"));
    let _ = fs::remove_file(suffixed(path, "-shm"));
    let _ = fs::remove_dir_all(path);
}

fn event(
    author: &Keys,
    kind: Kind,
    created_at: u64,
    content: impl Into<String>,
    tags: impl IntoIterator<Item = Tag>,
) -> Arc<Event> {
    Arc::new(
        EventBuilder::new(kind, content.into())
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(author)
            .unwrap(),
    )
}

fn source(url: &str) -> Source {
    Source::Relay(RelayUrl::parse(url).unwrap())
}

fn verified(event: &Arc<Event>) -> VerifiedEvent {
    VerifiedEvent::new(event.as_ref().clone()).unwrap()
}

fn save<S: EventStore>(store: &S, events: &[Arc<Event>], source: Source) -> Vec<Retention> {
    let events: Vec<_> = events.iter().map(verified).collect();
    store.save(&events, &source).unwrap()
}

fn save_one<S: EventStore>(store: &S, event: &Arc<Event>, source: Source) -> Retention {
    save(store, std::slice::from_ref(event), source)[0]
}

fn query<S: EventStore>(
    store: &S,
    filters: &[Filter],
    sources: Option<&BTreeSet<Source>>,
) -> Vec<EventRecord> {
    store.query(filters, sources).unwrap()
}

fn ids(records: &[EventRecord]) -> Vec<EventId> {
    records.iter().map(|record| record.event().id).collect()
}

fn record_values(records: &[EventRecord]) -> Vec<(EventId, BTreeSet<Source>)> {
    records
        .iter()
        .map(|record| (record.event().id, record.sources().clone()))
        .collect()
}

fn scan(events: &[Arc<Event>], filters: &[Filter]) -> Vec<EventId> {
    let mut union = BTreeMap::<EventId, Arc<Event>>::new();
    for filter in filters {
        let mut matches: Vec<_> = events
            .iter()
            .filter(|event| filter.match_event(event, MatchEventOptions::default()))
            .cloned()
            .collect();
        matches.sort_by(|left, right| left.as_ref().cmp(right.as_ref()));
        if let Some(limit) = filter.limit {
            matches.truncate(limit);
        }
        for event in matches {
            union.insert(event.id, event);
        }
    }
    let mut events: Vec<_> = union.into_values().collect();
    events.sort_by(|left, right| left.as_ref().cmp(right.as_ref()));
    events.into_iter().map(|event| event.id).collect()
}

mod cases {
    use super::*;

    pub(super) fn has_event_id_finds_saved_note_after_reopen<F: StoreFixture>() {
        let mut harness = Harness::<F>::new(100);
        let note = event(&Keys::generate(), Kind::TextNote, 10, "saved", []);
        save_one(&harness.store(), &note, Source::Local);
        assert!(harness.store().has_event_id(&note.id).unwrap());

        if F::FILE_BACKED {
            harness.reopen();
            assert!(harness.store().has_event_id(&note.id).unwrap());
        }
    }

    pub(super) fn has_event_id_drops_replaced_note<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let monday = event(&alice, Kind::Metadata, 10, "monday", []);
        let tuesday = event(&alice, Kind::Metadata, 20, "tuesday", []);
        save_one(&store, &monday, Source::Local);
        assert!(store.has_event_id(&monday.id).unwrap());

        save_one(&store, &tuesday, Source::Local);

        assert!(!store.has_event_id(&monday.id).unwrap());
        assert!(store.has_event_id(&tuesday.id).unwrap());
    }

    pub(super) fn has_event_id_rejects_expired_note<F: StoreFixture>() {
        let harness = Harness::<F>::new(10);
        let store = harness.store();
        let note = event(
            &Keys::generate(),
            Kind::TextNote,
            5,
            "brief",
            [Tag::expiration(Timestamp::from_secs(20))],
        );
        save_one(&store, &note, Source::Local);
        assert!(store.has_event_id(&note.id).unwrap());

        harness.clock.set(Timestamp::from_secs(21));

        assert!(!store.has_event_id(&note.id).unwrap());
    }

    pub(super) fn has_event_id_drops_deleted_note<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let note = event(&alice, Kind::TextNote, 10, "note", []);
        let deletion = event(&alice, Kind::EventDeletion, 11, "", [Tag::event(note.id)]);
        save_one(&store, &note, Source::Local);
        assert!(store.has_event_id(&note.id).unwrap());

        save_one(&store, &deletion, Source::Local);

        assert!(!store.has_event_id(&note.id).unwrap());
    }

    pub(super) fn has_event_id_rejects_unknown_note<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let unknown = event(&Keys::generate(), Kind::TextNote, 10, "unknown", []);

        assert!(!harness.store().has_event_id(&unknown.id).unwrap());
    }

    pub(super) fn sources_and_duplicates<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let note = event(&Keys::generate(), Kind::TextNote, 10, "one event", []);
        let relay = source("wss://one.example");

        assert_eq!(save_one(&store, &note, Source::Local), Retention::Held);
        assert_eq!(save_one(&store, &note, relay.clone()), Retention::Held);
        assert_eq!(save_one(&store, &note, relay.clone()), Retention::Held);

        let records = query(&store, &[Filter::new()], None);
        assert_eq!(ids(&records), vec![note.id]);
        assert_eq!(
            records[0].sources(),
            &BTreeSet::from([Source::Local, relay])
        );
        assert_eq!(store.count(&[Filter::new()], None).unwrap(), 1);
    }

    pub(super) fn replacement_addressing_and_deletion_are_arrival_order_independent<
        F: StoreFixture,
    >() {
        let alice = Keys::generate();
        let replaceable = Kind::Custom(10_001);
        let old = event(&alice, replaceable, 10, "old", []);
        let middle = event(&alice, replaceable, 20, "middle", []);
        let new = event(&alice, replaceable, 30, "new", []);
        for order in [
            vec![old.clone(), middle.clone(), new.clone()],
            vec![new.clone(), old.clone(), middle.clone()],
        ] {
            let harness = Harness::<F>::new(100);
            let store = harness.store();
            for event in order {
                save_one(&store, &event, Source::Local);
            }
            assert_eq!(
                ids(&query(&store, &[Filter::new().kind(replaceable)], None)),
                vec![new.id]
            );
        }

        let addressable = Kind::Custom(30_023);
        let first_old = event(
            &alice,
            addressable,
            10,
            "first old",
            [Tag::identifier("first")],
        );
        let first_new = event(
            &alice,
            addressable,
            20,
            "first new",
            [Tag::identifier("first")],
        );
        let second = event(
            &alice,
            addressable,
            15,
            "second",
            [Tag::identifier("second")],
        );
        for order in [
            vec![first_old.clone(), first_new.clone(), second.clone()],
            vec![first_new.clone(), second.clone(), first_old.clone()],
        ] {
            let harness = Harness::<F>::new(100);
            let store = harness.store();
            for event in order {
                save_one(&store, &event, Source::Local);
            }
            assert_eq!(
                ids(&query(&store, &[Filter::new().kind(addressable)], None)),
                vec![first_new.id, second.id]
            );
        }

        let target = event(&alice, Kind::TextNote, 40, "target", []);
        let deletion = event(&alice, Kind::EventDeletion, 41, "", [Tag::event(target.id)]);
        for order in [
            vec![target.clone(), deletion.clone()],
            vec![deletion.clone(), target.clone()],
        ] {
            let harness = Harness::<F>::new(100);
            let store = harness.store();
            for event in order {
                save_one(&store, &event, Source::Local);
            }
            assert!(query(&store, &[Filter::new().id(target.id)], None).is_empty());
        }
    }

    pub(super) fn indexed_queries_equal_match_event_scan<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let events = vec![
            event(
                &alice,
                Kind::TextNote,
                10,
                "one exact",
                [
                    Tag::parse(["t", "Exact"]).unwrap(),
                    Tag::public_key(bob.public_key()),
                ],
            ),
            event(
                &alice,
                Kind::TextNote,
                20,
                "two exact",
                [Tag::parse(["t", "Exact"]).unwrap()],
            ),
            event(&bob, Kind::Metadata, 30, "three", []),
        ];
        save(&store, &events, Source::Local);

        let filters = [
            Filter::new().id(events[0].id),
            Filter::new().author(alice.public_key()),
            Filter::new().kind(Kind::Metadata),
            Filter::new()
                .author(alice.public_key())
                .kind(Kind::TextNote)
                .since(Timestamp::from_secs(10))
                .until(Timestamp::from_secs(20))
                .custom_tag(SingleLetterTag::LOWERCASE_T, "Exact")
                .limit(1),
        ];
        for filter in filters {
            assert_eq!(
                ids(&query(&store, std::slice::from_ref(&filter), None)),
                scan(&events, std::slice::from_ref(&filter))
            );
        }
    }

    pub(super) fn expiry_is_enforced<F: StoreFixture>() {
        let harness = Harness::<F>::new(10);
        let store = harness.store();
        let note = event(
            &Keys::generate(),
            Kind::TextNote,
            5,
            "expires",
            [Tag::expiration(Timestamp::from_secs(20))],
        );
        save_one(&store, &note, Source::Local);
        assert_eq!(ids(&query(&store, &[Filter::new()], None)), vec![note.id]);
        harness.clock.set(Timestamp::from_secs(21));
        assert!(query(&store, &[Filter::new()], None).is_empty());
        assert_eq!(store.count(&[Filter::new()], None).unwrap(), 0);
    }

    pub(super) fn overlapping_reads_observe_committed_batches<F: StoreFixture>() {
        let harness = Harness::<F>::new(1_000);
        let store = harness.store();
        let writer_store = store.clone();
        let author = Keys::generate();
        let done = Arc::new(AtomicBool::new(false));
        let writer_done = Arc::clone(&done);
        let writer = std::thread::spawn(move || {
            for batch in 0..32 {
                let first = event(&author, Kind::TextNote, batch * 2, "first", []);
                let second = event(&author, Kind::TextNote, batch * 2 + 1, "second", []);
                save(&writer_store, &[first, second], Source::Local);
            }
            writer_done.store(true, Ordering::Release);
        });
        while !done.load(Ordering::Acquire) {
            assert_eq!(query(&store, &[Filter::new()], None).len() % 2, 0);
        }
        writer.join().unwrap();
        assert_eq!(query(&store, &[Filter::new()], None).len(), 64);
    }

    pub(super) fn empty_store<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        assert!(query(&store, &[Filter::new()], None).is_empty());
        assert_eq!(store.count(&[Filter::new()], None).unwrap(), 0);
    }

    pub(super) fn rule_same_timestamp_uses_lowest_id<F: StoreFixture>() {
        let alice = Keys::generate();
        let left = event(&alice, Kind::Metadata, 10, "left", []);
        let right = event(&alice, Kind::Metadata, 10, "right", []);
        let winner_id = left.id.min(right.id);
        for order in [vec![left.clone(), right.clone()], vec![right, left]] {
            let harness = Harness::<F>::new(100);
            let store = harness.store();
            for event in order {
                save_one(&store, &event, Source::Local);
            }
            assert_eq!(
                ids(&query(&store, &[Filter::new().kind(Kind::Metadata)], None)),
                vec![winner_id]
            );
        }
    }

    pub(super) fn rule_deletion_before_target_is_permanent<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let note = event(&alice, Kind::TextNote, 10, "target", []);
        let deletion = event(&alice, Kind::EventDeletion, 11, "", [Tag::event(note.id)]);
        save_one(&store, &deletion, Source::Local);
        save_one(&store, &note, Source::Local);
        save_one(&store, &note, source("wss://again.example"));
        assert!(query(&store, &[Filter::new().id(note.id)], None).is_empty());
    }

    pub(super) fn rule_address_deletion_allows_later_version<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let kind = Kind::Custom(30_023);
        let old = event(&alice, kind, 40, "old", [Tag::identifier("post")]);
        let coordinate = old.coordinate().unwrap();
        let deletion = event(
            &alice,
            Kind::EventDeletion,
            50,
            "",
            [Tag::coordinate(coordinate, None)],
        );
        let new = event(&alice, kind, 60, "new", [Tag::identifier("post")]);
        save_one(&store, &old, Source::Local);
        save_one(&store, &deletion, Source::Local);
        assert!(query(&store, &[Filter::new().id(old.id)], None).is_empty());
        save_one(&store, &new, Source::Local);
        assert_eq!(
            ids(&query(&store, &[Filter::new().kind(kind)], None)),
            vec![new.id]
        );
    }

    pub(super) fn rule_foreign_deletion_does_not_apply<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let note = event(&Keys::generate(), Kind::TextNote, 10, "protected", []);
        let deletion = event(
            &Keys::generate(),
            Kind::EventDeletion,
            11,
            "",
            [Tag::event(note.id)],
        );
        save(&store, &[note.clone(), deletion], Source::Local);
        assert_eq!(
            ids(&query(&store, &[Filter::new().id(note.id)], None)),
            vec![note.id]
        );
    }

    pub(super) fn rule_expired_newer_version_hides_older<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let old = event(&alice, Kind::Metadata, 10, "monday", []);
        let expired_new = event(
            &alice,
            Kind::Metadata,
            20,
            "tuesday",
            [Tag::expiration(Timestamp::from_secs(50))],
        );
        save_one(&store, &old, Source::Local);
        save_one(&store, &expired_new, Source::Local);
        assert!(query(&store, &[Filter::new().kind(Kind::Metadata)], None).is_empty());
        save_one(&store, &old, Source::Local);
        assert!(query(&store, &[Filter::new().kind(Kind::Metadata)], None).is_empty());
    }

    pub(super) fn rule_ephemeral_is_not_stored<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let ephemeral = event(&Keys::generate(), Kind::Custom(20_001), 10, "ephemeral", []);
        save_one(&store, &ephemeral, Source::Local);
        assert!(query(&store, &[Filter::new()], None).is_empty());
        assert_eq!(store.count(&[Filter::new()], None).unwrap(), 0);
    }

    pub(super) fn nostr_expiration_uses_first_tag_and_strict_time<F: StoreFixture>() {
        let harness = Harness::<F>::new(99);
        let store = harness.store();
        let note = event(
            &Keys::generate(),
            Kind::TextNote,
            10,
            "first expiration wins",
            [
                Tag::expiration(Timestamp::from_secs(100)),
                Tag::expiration(Timestamp::from_secs(90)),
            ],
        );
        save_one(&store, &note, Source::Local);
        assert_eq!(ids(&query(&store, &[Filter::new()], None)), vec![note.id]);
        harness.clock.set(Timestamp::from_secs(100));
        assert_eq!(ids(&query(&store, &[Filter::new()], None)), vec![note.id]);
        harness.clock.set(Timestamp::from_secs(101));
        assert!(query(&store, &[Filter::new()], None).is_empty());
    }

    pub(super) fn expiry_without_save_and_old_coordinate_stays_hidden<F: StoreFixture>() {
        let harness = Harness::<F>::new(10);
        let store = harness.store();
        let alice = Keys::generate();
        let current = event(
            &alice,
            Kind::Metadata,
            10,
            "current",
            [Tag::expiration(Timestamp::from_secs(20))],
        );
        save_one(&store, &current, Source::Local);
        harness.clock.set(Timestamp::from_secs(21));
        assert!(query(&store, &[Filter::new().kind(Kind::Metadata)], None).is_empty());
        assert_eq!(
            store
                .count(&[Filter::new().kind(Kind::Metadata)], None)
                .unwrap(),
            0
        );

        let older = event(&alice, Kind::Metadata, 5, "older", []);
        save_one(&store, &older, Source::Local);
        assert!(query(&store, &[Filter::new().kind(Kind::Metadata)], None).is_empty());
    }

    pub(super) fn filters_match_every_field_and_combination<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let first = event(
            &alice,
            Kind::TextNote,
            10,
            "Hello World",
            [
                Tag::parse(["t", "x"]).unwrap(),
                Tag::public_key(bob.public_key()),
            ],
        );
        let second = event(
            &alice,
            Kind::TextNote,
            20,
            "Rust",
            [Tag::parse(["t", "y"]).unwrap()],
        );
        let third = event(&bob, Kind::Metadata, 15, "profile", []);
        save(
            &store,
            &[first.clone(), second.clone(), third.clone()],
            Source::Local,
        );

        let cases = [
            (Filter::new().id(first.id), vec![first.id]),
            (
                Filter::new().ids([first.id, third.id]),
                vec![third.id, first.id],
            ),
            (Filter::new().author(bob.public_key()), vec![third.id]),
            (
                Filter::new().authors([alice.public_key()]),
                vec![second.id, first.id],
            ),
            (Filter::new().kind(Kind::Metadata), vec![third.id]),
            (
                Filter::new().kinds([Kind::TextNote]),
                vec![second.id, first.id],
            ),
            (
                Filter::new().custom_tag(SingleLetterTag::LOWERCASE_T, "x"),
                vec![first.id],
            ),
            (
                Filter::new().since(Timestamp::from_secs(15)),
                vec![second.id, third.id],
            ),
            (
                Filter::new().until(Timestamp::from_secs(15)),
                vec![third.id, first.id],
            ),
            (Filter::new().search("hello"), vec![first.id]),
            (
                Filter::new()
                    .id(first.id)
                    .author(alice.public_key())
                    .kind(Kind::TextNote)
                    .custom_tag(SingleLetterTag::LOWERCASE_T, "x")
                    .since(Timestamp::from_secs(10))
                    .until(Timestamp::from_secs(10))
                    .search("WORLD"),
                vec![first.id],
            ),
        ];
        for (filter, expected) in cases {
            assert_eq!(
                ids(&query(&store, std::slice::from_ref(&filter), None)),
                expected
            );
        }
    }

    pub(super) fn filters_match_two_tag_letters_case_and_empty_sets<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let target = event(&alice, Kind::TextNote, 1, "target", []);
        let both = event(
            &alice,
            Kind::TextNote,
            4,
            "both",
            [Tag::event(target.id), Tag::public_key(bob.public_key())],
        );
        let only_e = event(&alice, Kind::TextNote, 3, "only e", [Tag::event(target.id)]);
        let only_p = event(
            &alice,
            Kind::TextNote,
            2,
            "only p",
            [Tag::public_key(bob.public_key())],
        );
        let lower = event(
            &alice,
            Kind::TextNote,
            6,
            "lower",
            [Tag::parse(["t", "case"]).unwrap()],
        );
        let upper = event(
            &alice,
            Kind::TextNote,
            5,
            "upper",
            [Tag::parse(["T", "case"]).unwrap()],
        );
        let target_id = target.id;
        let events = [
            target,
            both.clone(),
            only_e,
            only_p,
            lower.clone(),
            upper.clone(),
        ];
        save(&store, &events, Source::Local);

        let two_letters = Filter::new().event(target_id).pubkey(bob.public_key());
        assert_eq!(ids(&query(&store, &[two_letters], None)), vec![both.id]);
        assert_eq!(
            ids(&query(
                &store,
                &[Filter::new().custom_tag(SingleLetterTag::LOWERCASE_T, "case")],
                None,
            )),
            vec![lower.id]
        );
        assert_eq!(
            ids(&query(
                &store,
                &[Filter::new().custom_tag(SingleLetterTag::UPPERCASE_T, "case")],
                None,
            )),
            vec![upper.id]
        );

        let all_ids = ids(&query(&store, &[Filter::new()], None));
        assert_eq!(
            ids(&query(
                &store,
                &[Filter::new().ids(std::iter::empty::<EventId>())],
                None,
            )),
            all_ids
        );
        assert_eq!(
            ids(&query(
                &store,
                &[Filter::new().authors(std::iter::empty::<PublicKey>())],
                None,
            )),
            all_ids
        );
        assert_eq!(
            ids(&query(
                &store,
                &[Filter::new().kinds(std::iter::empty::<Kind>())],
                None,
            )),
            all_ids
        );
        assert!(
            query(
                &store,
                &[Filter::new()
                    .custom_tags(SingleLetterTag::LOWERCASE_T, std::iter::empty::<String>(),)],
                None,
            )
            .is_empty()
        );
    }

    pub(super) fn filters_time_limits_distinct_ties_and_search<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let author = Keys::generate();
        let oldest = event(
            &author,
            Kind::TextNote,
            10,
            "old hello",
            [Tag::parse(["t", "x"]).unwrap()],
        );
        let middle = event(
            &author,
            Kind::TextNote,
            20,
            "middle",
            [
                Tag::parse(["t", "x"]).unwrap(),
                Tag::parse(["t", "y"]).unwrap(),
            ],
        );
        let tied = event(&author, Kind::TextNote, 20, "tied", []);
        let reaction = event(&author, Kind::Reaction, 30, "+", []);
        save(
            &store,
            &[oldest.clone(), middle.clone(), tied.clone(), reaction],
            Source::Local,
        );

        let mut tied_ids = vec![middle.id, tied.id];
        tied_ids.sort();
        assert_eq!(
            ids(&query(
                &store,
                &[Filter::new()
                    .kind(Kind::TextNote)
                    .since(Timestamp::from_secs(20))
                    .until(Timestamp::from_secs(20))],
                None,
            )),
            tied_ids
        );
        assert!(query(&store, &[Filter::new().limit(0)], None).is_empty());
        assert_eq!(query(&store, &[Filter::new().limit(1)], None).len(), 1);
        assert_eq!(query(&store, &[Filter::new().limit(10)], None).len(), 4);
        assert_eq!(
            query(
                &store,
                &[Filter::new()
                    .custom_tags(SingleLetterTag::LOWERCASE_T, ["x", "y"])
                    .limit(2)],
                None,
            )
            .len(),
            2,
            "one event matching two tag values counts once against the limit"
        );
        assert_eq!(
            query(
                &store,
                &[
                    Filter::new().kind(Kind::TextNote).limit(1),
                    Filter::new().kind(Kind::Reaction).limit(1),
                ],
                None,
            )
            .len(),
            2
        );
        assert_eq!(
            ids(&query(&store, &[Filter::new().search("HELLO")], None)),
            vec![oldest.id]
        );
    }

    pub(super) fn source_restrictions_and_count<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let author = Keys::generate();
        let first = event(&author, Kind::TextNote, 10, "r1", []);
        let second = event(&author, Kind::TextNote, 20, "r2", []);
        let local = event(&author, Kind::TextNote, 30, "local", []);
        let r1 = source("wss://r1.example");
        let r2 = source("wss://r2.example");
        save_one(&store, &first, r1.clone());
        save_one(&store, &second, r2.clone());
        save_one(&store, &local, Source::Local);

        let only_r1 = BTreeSet::from([r1.clone()]);
        assert_eq!(
            ids(&query(&store, &[Filter::new()], Some(&only_r1))),
            vec![first.id]
        );
        assert_eq!(store.count(&[Filter::new()], Some(&only_r1)).unwrap(), 1);

        let only_local = BTreeSet::from([Source::Local]);
        assert_eq!(
            ids(&query(&store, &[Filter::new()], Some(&only_local))),
            vec![local.id]
        );

        let two_sources = BTreeSet::from([r1, Source::Local]);
        assert_eq!(
            ids(&query(&store, &[Filter::new()], Some(&two_sources))),
            vec![local.id, first.id]
        );
        assert_eq!(
            store.count(&[Filter::new()], Some(&two_sources)).unwrap(),
            2
        );
        assert_eq!(query(&store, &[Filter::new()], None).len(), 3);
    }

    pub(super) fn count_equals_query_without_limit<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let author = Keys::generate();
        for index in 0..6 {
            let kind = if index % 2 == 0 {
                Kind::TextNote
            } else {
                Kind::Reaction
            };
            let event = event(&author, kind, 10 + index, index.to_string(), []);
            save_one(&store, &event, Source::Local);
        }
        let filters = [
            Filter::new().kind(Kind::TextNote),
            Filter::new().since(Timestamp::from_secs(13)),
        ];
        assert_eq!(
            store.count(&filters, None).unwrap() as usize,
            query(&store, &filters, None).len()
        );
        assert_eq!(
            store
                .count(&[Filter::new().kind(Kind::TextNote).limit(1)], None)
                .unwrap(),
            3,
            "count ignores filter limits"
        );
    }

    pub(super) fn batch_note_then_deletion_leaves_no_note<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let note = event(&alice, Kind::TextNote, 10, "note", []);
        let deletion = event(&alice, Kind::EventDeletion, 11, "", [Tag::event(note.id)]);
        assert_eq!(
            save(&store, &[note.clone(), deletion], Source::Local),
            vec![Retention::Dropped, Retention::Held]
        );
        assert!(query(&store, &[Filter::new().id(note.id)], None).is_empty());
    }

    pub(super) fn batch_replacement_reports_final_ordered_retention<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let alice = Keys::generate();
        let kind = Kind::Custom(10_001);
        let old = event(&alice, kind, 10, "old", []);
        let new = event(&alice, kind, 20, "new", []);
        assert_eq!(
            save(&store, &[old.clone(), new.clone()], Source::Local),
            vec![Retention::Dropped, Retention::Held]
        );
        assert_eq!(
            ids(&query(&store, &[Filter::new().kind(kind)], None)),
            vec![new.id]
        );
    }

    pub(super) fn concurrent_reads_are_saved_prefixes<F: StoreFixture>() {
        let harness = Harness::<F>::new(1_000);
        let store = harness.store();
        let author = Keys::generate();
        let events: Vec<_> = (0..32)
            .map(|index| event(&author, Kind::TextNote, index, index.to_string(), []))
            .collect();
        let writer_events = events.clone();
        let writer_store = store.clone();
        let done = Arc::new(AtomicBool::new(false));
        let writer_done = Arc::clone(&done);
        let writer = std::thread::spawn(move || {
            for event in writer_events {
                save_one(&writer_store, &event, Source::Local);
            }
            writer_done.store(true, Ordering::Release);
        });

        loop {
            let observed = ids(&query(&store, &[Filter::new()], None));
            let mut expected: Vec<_> = events[..observed.len()].to_vec();
            expected.sort_by(|left, right| left.as_ref().cmp(right.as_ref()));
            assert_eq!(
                observed,
                expected
                    .into_iter()
                    .map(|event| event.id)
                    .collect::<Vec<_>>()
            );
            if done.load(Ordering::Acquire) && observed.len() == events.len() {
                break;
            }
        }
        writer.join().unwrap();
    }

    pub(super) fn clones_save_concurrently<F: StoreFixture>() {
        let harness = Harness::<F>::new(100);
        let store = harness.store();
        let author = Keys::generate();
        let left: Vec<_> = (0..16)
            .map(|index| event(&author, Kind::TextNote, index, format!("left {index}"), []))
            .collect();
        let right: Vec<_> = (16..32)
            .map(|index| event(&author, Kind::TextNote, index, format!("right {index}"), []))
            .collect();
        let left_store = store.clone();
        let left_events = left.clone();
        let left_thread = std::thread::spawn(move || {
            save(&left_store, &left_events, Source::Local);
        });
        let right_store = store.clone();
        let right_events = right.clone();
        let right_thread = std::thread::spawn(move || {
            save(&right_store, &right_events, Source::Local);
        });
        left_thread.join().unwrap();
        right_thread.join().unwrap();
        assert_eq!(query(&store, &[Filter::new()], None).len(), 32);
    }

    pub(super) fn file_store_reopens_identically<F: StoreFixture>() {
        if !F::FILE_BACKED {
            return;
        }
        let mut harness = Harness::<F>::new(100);
        let store = harness.store();
        let author = Keys::generate();
        let relay = source("wss://reopen.example");
        let note = event(&author, Kind::TextNote, 10, "persisted", []);
        save_one(&store, &note, relay);
        let before = query(&store, &[Filter::new()], None);
        let held_event = before[0].event_arc();
        let held_sources = before[0].sources().clone();
        drop(store);

        harness.reopen();
        let after = query(&harness.store(), &[Filter::new()], None);
        assert_eq!(record_values(&after), record_values(&before));
        assert_eq!(held_event.as_ref(), before[0].event());
        assert_eq!(held_sources, *before[0].sources());
    }

    fn crash_event(index: u64) -> Arc<Event> {
        let author = Keys::new(
            SecretKey::from_hex("0000000000000000000000000000000000000000000000000000000000000001")
                .unwrap(),
        );
        event(&author, Kind::TextNote, index, format!("crash {index}"), [])
    }

    pub(super) fn file_store_recovers_after_abort<F: StoreFixture>(test_name: &str) {
        if !F::FILE_BACKED {
            return;
        }
        if let Some(path) = std::env::var_os("FAVA_CRASH_CHILD") {
            let fixture = F::create(
                ManualClock::new(Timestamp::from_secs(2_000)),
                Path::new(&path),
            );
            let store = fixture.store();
            for index in 0..1_000 {
                let event = crash_event(index);
                save_one(&store, &event, Source::Local);
            }
            std::process::abort();
        }

        let path = unique_path();
        cleanup(&path);
        let cleanup_path = CleanupPath(path.clone());
        let status = Command::new(std::env::current_exe().unwrap())
            .arg(test_name)
            .arg("--exact")
            .arg("--nocapture")
            .env("FAVA_CRASH_CHILD", &path)
            .status()
            .unwrap();
        assert!(!status.success(), "crash child unexpectedly exited cleanly");

        let fixture = F::open(ManualClock::new(Timestamp::from_secs(2_000)), &path);
        let expected: BTreeSet<_> = (0..1_000).map(|index| crash_event(index).id).collect();
        for record in query(&fixture.store(), &[Filter::new()], None) {
            assert!(expected.contains(&record.event().id));
        }
        drop(fixture);
        drop(cleanup_path);
    }
}

/// Generates the complete conformance suite for one store fixture.
macro_rules! conformance {
    ($name:ident, $fixture:ty) => {
        mod $name {
            use super::*;

            #[test]
            fn has_event_id_finds_saved_note_after_reopen() {
                cases::has_event_id_finds_saved_note_after_reopen::<$fixture>();
            }

            #[test]
            fn has_event_id_drops_replaced_note() {
                cases::has_event_id_drops_replaced_note::<$fixture>();
            }

            #[test]
            fn has_event_id_rejects_expired_note() {
                cases::has_event_id_rejects_expired_note::<$fixture>();
            }

            #[test]
            fn has_event_id_drops_deleted_note() {
                cases::has_event_id_drops_deleted_note::<$fixture>();
            }

            #[test]
            fn has_event_id_rejects_unknown_note() {
                cases::has_event_id_rejects_unknown_note::<$fixture>();
            }

            #[test]
            fn sources_and_duplicates() {
                cases::sources_and_duplicates::<$fixture>();
            }

            #[test]
            fn replacement_addressing_and_deletion_are_arrival_order_independent() {
                cases::replacement_addressing_and_deletion_are_arrival_order_independent::<$fixture>();
            }

            #[test]
            fn indexed_queries_equal_match_event_scan() {
                cases::indexed_queries_equal_match_event_scan::<$fixture>();
            }

            #[test]
            fn expiry_is_enforced() {
                cases::expiry_is_enforced::<$fixture>();
            }

            #[test]
            fn overlapping_reads_observe_committed_batches() {
                cases::overlapping_reads_observe_committed_batches::<$fixture>();
            }

            #[test]
            fn empty_store() {
                cases::empty_store::<$fixture>();
            }

            #[test]
            fn rule_same_timestamp_uses_lowest_id() {
                cases::rule_same_timestamp_uses_lowest_id::<$fixture>();
            }

            #[test]
            fn rule_deletion_before_target_is_permanent() {
                cases::rule_deletion_before_target_is_permanent::<$fixture>();
            }

            #[test]
            fn rule_address_deletion_allows_later_version() {
                cases::rule_address_deletion_allows_later_version::<$fixture>();
            }

            #[test]
            fn rule_foreign_deletion_does_not_apply() {
                cases::rule_foreign_deletion_does_not_apply::<$fixture>();
            }

            #[test]
            fn rule_expired_newer_version_hides_older() {
                cases::rule_expired_newer_version_hides_older::<$fixture>();
            }

            #[test]
            fn rule_ephemeral_is_not_stored() {
                cases::rule_ephemeral_is_not_stored::<$fixture>();
            }

            #[test]
            fn nostr_expiration_uses_first_tag_and_strict_time() {
                cases::nostr_expiration_uses_first_tag_and_strict_time::<$fixture>();
            }

            #[test]
            fn expiry_without_save_and_old_coordinate_stays_hidden() {
                cases::expiry_without_save_and_old_coordinate_stays_hidden::<$fixture>();
            }

            #[test]
            fn filters_match_every_field_and_combination() {
                cases::filters_match_every_field_and_combination::<$fixture>();
            }

            #[test]
            fn filters_match_two_tag_letters_case_and_empty_sets() {
                cases::filters_match_two_tag_letters_case_and_empty_sets::<$fixture>();
            }

            #[test]
            fn filters_time_limits_distinct_ties_and_search() {
                cases::filters_time_limits_distinct_ties_and_search::<$fixture>();
            }

            #[test]
            fn source_restrictions_and_count() {
                cases::source_restrictions_and_count::<$fixture>();
            }

            #[test]
            fn count_equals_query_without_limit() {
                cases::count_equals_query_without_limit::<$fixture>();
            }

            #[test]
            fn batch_note_then_deletion_leaves_no_note() {
                cases::batch_note_then_deletion_leaves_no_note::<$fixture>();
            }

            #[test]
            fn batch_replacement_reports_final_ordered_retention() {
                cases::batch_replacement_reports_final_ordered_retention::<$fixture>();
            }

            #[test]
            fn concurrent_reads_are_saved_prefixes() {
                cases::concurrent_reads_are_saved_prefixes::<$fixture>();
            }

            #[test]
            fn clones_save_concurrently() {
                cases::clones_save_concurrently::<$fixture>();
            }

            #[test]
            fn file_store_reopens_identically() {
                cases::file_store_reopens_identically::<$fixture>();
            }

            #[test]
            fn file_store_recovers_after_abort() {
                cases::file_store_recovers_after_abort::<$fixture>(concat!(
                    stringify!($name),
                    "::file_store_recovers_after_abort"
                ));
            }
        }
    };
}

struct SqliteFixture {
    store: Option<fava_event_store_sqlite::SqliteEventStore<ManualClock>>,
    clock: ManualClock,
    path: PathBuf,
}

impl StoreFixture for SqliteFixture {
    type Store = fava_event_store_sqlite::SqliteEventStore<ManualClock>;

    const FILE_BACKED: bool = true;

    fn create(clock: ManualClock, path: &Path) -> Self {
        let store = fava_event_store_sqlite::SqliteEventStore::create(path, clock.clone()).unwrap();
        Self {
            store: Some(store),
            clock,
            path: path.to_path_buf(),
        }
    }

    fn open(clock: ManualClock, path: &Path) -> Self {
        let store = fava_event_store_sqlite::SqliteEventStore::open(path, clock.clone()).unwrap();
        Self {
            store: Some(store),
            clock,
            path: path.to_path_buf(),
        }
    }

    fn store(&self) -> Self::Store {
        self.store.as_ref().unwrap().clone()
    }

    fn reopen(&mut self) {
        drop(self.store.take());
        self.store = Some(
            fava_event_store_sqlite::SqliteEventStore::open(&self.path, self.clock.clone())
                .unwrap(),
        );
    }
}

conformance!(sqlite, SqliteFixture);
