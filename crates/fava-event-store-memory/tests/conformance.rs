use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_store_memory::MemoryEventStore;
use fava_events::{
    AcceptanceError, ChangesSince, Clock, EventCoordinate, EventStore, EventStoreDecision, Events,
    EventsSnapshot, ManualClock, RelayUrl, Revision,
};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, SingleLetterTag, Tag,
    Timestamp,
};
use tokio::sync::watch;

fn signed(keys: &Keys, kind: Kind, at: u64, content: &str, tags: Vec<Tag>) -> Event {
    EventBuilder::new(kind, content)
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(keys)
        .unwrap()
}

#[derive(Clone)]
struct RecordingClock {
    sender: watch::Sender<Timestamp>,
    waits: Arc<Mutex<Vec<Timestamp>>>,
}

#[derive(Clone)]
struct TriggerClock {
    now: Arc<Mutex<Timestamp>>,
    trigger: watch::Sender<u64>,
    waits: Arc<Mutex<Vec<Timestamp>>>,
}

impl TriggerClock {
    fn new(now: Timestamp) -> Self {
        let (trigger, _) = watch::channel(0);
        Self {
            now: Arc::new(Mutex::new(now)),
            trigger,
            waits: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn set_now(&self, now: Timestamp) {
        *self.now.lock().unwrap() = now;
    }

    fn complete_current_wait(&self) {
        let next = *self.trigger.borrow() + 1;
        self.trigger.send_replace(next);
    }

    fn waits(&self) -> Vec<Timestamp> {
        self.waits.lock().unwrap().clone()
    }
}

impl Clock for TriggerClock {
    fn now(&self) -> Timestamp {
        *self.now.lock().unwrap()
    }

    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.waits.lock().unwrap().push(deadline);
        let mut trigger = self.trigger.subscribe();
        Box::pin(async move {
            let _ = trigger.changed().await;
        })
    }
}

impl RecordingClock {
    fn new(now: Timestamp) -> Self {
        let (sender, _) = watch::channel(now);
        Self {
            sender,
            waits: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn set(&self, now: Timestamp) {
        self.sender.send_replace(now);
    }

    fn waits(&self) -> Vec<Timestamp> {
        self.waits.lock().unwrap().clone()
    }
}

impl Clock for RecordingClock {
    fn now(&self) -> Timestamp {
        *self.sender.borrow()
    }

    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.waits.lock().unwrap().push(deadline);
        let mut receiver = self.sender.subscribe();
        Box::pin(async move {
            while *receiver.borrow_and_update() < deadline {
                if receiver.changed().await.is_err() {
                    return;
                }
            }
        })
    }
}

#[derive(Clone)]
struct RejectingStore;

impl EventStore for RejectingStore {
    type Error = &'static str;

    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        Ok(EventsSnapshot::default())
    }

    fn transact<T>(
        &self,
        _decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, fava_events::EventStoreTransactionError<Self::Error>> {
        Err(fava_events::EventStoreTransactionError::NotCommitted(
            "controlled refusal",
        ))
    }
}

#[tokio::test]
async fn acceptance_verification_idempotency_occurrence_and_wake_order() {
    let store = MemoryEventStore::new();
    let events = Events::with_clock(store, ManualClock::new(Timestamp::from_secs(100))).unwrap();
    let keys = Keys::generate();
    let event = signed(&keys, Kind::TextNote, 10, "raw", vec![]);
    let relay = RelayUrl::parse("wss://one.example").unwrap();
    let mut changes = events.subscribe_changes();

    let accepted = events.accept(event.clone(), None).unwrap();
    assert_eq!(accepted.event(), &event);
    changes.changed().await.unwrap();
    assert_eq!(events.current().unwrap().revision().get(), 1);
    assert_eq!(changes.borrow_and_update().get(), 1);

    events.accept(event.clone(), None).unwrap();
    assert!(!changes.has_changed().unwrap());
    assert_eq!(events.current().unwrap().revision().get(), 1);

    events.accept(event.clone(), Some(relay.clone())).unwrap();
    changes.changed().await.unwrap();
    let snapshot = events.current().unwrap();
    assert_eq!(snapshot.revision().get(), 2);
    assert!(
        snapshot
            .record(&event.id)
            .unwrap()
            .occurrences()
            .contains(&relay)
    );

    events.accept(event.clone(), Some(relay)).unwrap();
    assert_eq!(events.current().unwrap().revision().get(), 2);
    assert!(!changes.has_changed().unwrap());

    let mut bad_id = signed(&keys, Kind::TextNote, 11, "original", vec![]);
    bad_id.content = "changed after signing".into();
    assert!(matches!(
        events.accept(bad_id, None),
        Err(AcceptanceError::BadId)
    ));

    let mut bad_signature = signed(&keys, Kind::TextNote, 12, "bad sig", vec![]);
    bad_signature.sig = signed(&Keys::generate(), Kind::TextNote, 12, "other", vec![]).sig;
    assert!(matches!(
        events.accept(bad_signature, None),
        Err(AcceptanceError::BadSignature)
    ));
    assert_eq!(events.current().unwrap().revision().get(), 2);
    assert!(!changes.has_changed().unwrap());
}

#[tokio::test]
async fn replacement_addressing_and_same_author_deletion_are_arrival_order_independent() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let alice = Keys::generate();
    let replaceable = Kind::Custom(10_001);
    let oldest = signed(&alice, replaceable, 10, "old", vec![]);
    let newest = signed(&alice, replaceable, 30, "new", vec![]);
    let middle = signed(&alice, replaceable, 20, "middle", vec![]);
    events.accept(newest.clone(), None).unwrap();
    events.accept(oldest, None).unwrap();
    events.accept(middle, None).unwrap();
    let coordinate = EventCoordinate {
        author: alice.public_key(),
        kind: replaceable,
        identifier: String::new(),
    };
    assert_eq!(
        events.current().unwrap().winner(&coordinate),
        Some(newest.id)
    );

    let addressable = Kind::Custom(30_001);
    let first = signed(
        &alice,
        addressable,
        40,
        "first",
        vec![Tag::parse(["d", "first"]).unwrap()],
    );
    let second = signed(
        &alice,
        addressable,
        40,
        "second",
        vec![Tag::parse(["d", "second"]).unwrap()],
    );
    events.accept(first.clone(), None).unwrap();
    events.accept(second.clone(), None).unwrap();
    assert_eq!(
        events
            .current()
            .unwrap()
            .query(&[Filter::new().kind(addressable)], None)
            .len(),
        2
    );

    let deleted_coordinate_target = signed(
        &alice,
        addressable,
        42,
        "deleted coordinate target",
        vec![Tag::parse(["d", "deleted-before-arrival"]).unwrap()],
    );
    let coordinate_value = format!(
        "{}:{}:{}",
        addressable,
        alice.public_key(),
        "deleted-before-arrival"
    );
    let coordinate_delete = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::parse(["a", coordinate_value.as_str()]).unwrap())
        .custom_created_at(Timestamp::from_secs(43))
        .finalize(&alice)
        .unwrap();
    events.accept(coordinate_delete, None).unwrap();
    events
        .accept(deleted_coordinate_target.clone(), None)
        .unwrap();
    assert!(
        events
            .current()
            .unwrap()
            .query(&[Filter::new().id(deleted_coordinate_target.id)], None)
            .is_empty()
    );

    let future_target = signed(&alice, Kind::TextNote, 50, "future target", vec![]);
    let delete_first = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(future_target.id))
        .custom_created_at(Timestamp::from_secs(51))
        .finalize(&alice)
        .unwrap();
    events.accept(delete_first, None).unwrap();
    events.accept(future_target.clone(), None).unwrap();
    assert!(
        events
            .current()
            .unwrap()
            .query(&[Filter::new().id(future_target.id)], None)
            .is_empty()
    );

    let protected = signed(&alice, Kind::TextNote, 52, "protected", vec![]);
    events.accept(protected.clone(), None).unwrap();
    let mallory = Keys::generate();
    let foreign_delete = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(protected.id))
        .custom_created_at(Timestamp::from_secs(53))
        .finalize(&mallory)
        .unwrap();
    events.accept(foreign_delete, None).unwrap();
    assert_eq!(
        events
            .current()
            .unwrap()
            .query(&[Filter::new().id(protected.id)], None)
            .len(),
        1
    );
}

#[tokio::test]
async fn change_descriptions_cover_ids_and_coordinates_in_revision_order() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let keys = Keys::generate();
    let kind = Kind::Custom(10_001);
    let old = signed(&keys, kind, 10, "old", vec![]);
    let new = signed(&keys, kind, 20, "new", vec![]);
    let relay = RelayUrl::parse("wss://change.example").unwrap();
    events.accept(old.clone(), None).unwrap();
    events.accept(old.clone(), Some(relay)).unwrap();
    events.accept(new.clone(), None).unwrap();

    let coordinate = EventCoordinate {
        author: keys.public_key(),
        kind,
        identifier: String::new(),
    };
    let ChangesSince::Changes(changes) = events.changes_since(Revision::INITIAL).unwrap() else {
        panic!("fresh changes must be retained");
    };
    assert_eq!(
        changes
            .iter()
            .map(|change| change.revision.get())
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert!(changes[0].affected_ids.contains(&old.id));
    assert!(changes[0].affected_coordinates.contains(&coordinate));
    assert!(changes[1].affected_ids.contains(&old.id));
    assert!(changes[1].affected_coordinates.contains(&coordinate));
    assert!(changes[2].affected_ids.contains(&old.id));
    assert!(changes[2].affected_ids.contains(&new.id));
    assert!(changes[2].affected_coordinates.contains(&coordinate));
}

#[tokio::test]
async fn filters_limits_raw_tags_and_indexes_agree_with_full_scan() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let keys = Keys::generate();
    let repeated = vec![
        Tag::parse(["t", "Exact"]).unwrap(),
        Tag::parse(["t", "Exact"]).unwrap(),
        Tag::parse(["t"]).unwrap(),
        Tag::parse(["unrelated", "kept"]).unwrap(),
    ];
    let first = signed(&keys, Kind::TextNote, 10, "one", repeated);
    let second = signed(
        &keys,
        Kind::TextNote,
        20,
        "two",
        vec![Tag::parse(["t", "Exact"]).unwrap()],
    );
    let third = signed(&Keys::generate(), Kind::Metadata, 30, "three", vec![]);
    for event in [&first, &second, &third] {
        events.accept(event.clone(), None).unwrap();
    }
    let relay = RelayUrl::parse("wss://filter.example").unwrap();
    events.accept(first.clone(), Some(relay.clone())).unwrap();
    let filter = Filter::new()
        .author(keys.public_key())
        .kind(Kind::TextNote)
        .since(Timestamp::from_secs(10))
        .until(Timestamp::from_secs(20))
        .custom_tag(SingleLetterTag::LOWERCASE_T, "Exact")
        .limit(1);
    let snapshot = events.current().unwrap();
    let indexed = snapshot.query(std::slice::from_ref(&filter), None);
    assert_eq!(indexed.len(), 1);
    assert_eq!(indexed[0].event().id, second.id);
    assert_eq!(indexed, snapshot.query_full_scan(&[filter], None));
    assert_eq!(snapshot.record(&first.id).unwrap().event(), &first);

    let axis_filters = [
        Filter::new().id(first.id).kind(Kind::TextNote),
        Filter::new().author(keys.public_key()),
        Filter::new().kind(Kind::Metadata),
        Filter::new().since(Timestamp::from_secs(10)),
        Filter::new().until(Timestamp::from_secs(10)),
        Filter::new().custom_tag(SingleLetterTag::LOWERCASE_T, "Exact"),
        Filter::new().custom_tag(SingleLetterTag::LOWERCASE_T, "exact"),
        Filter::new().limit(2),
    ];
    for filter in axis_filters {
        assert_eq!(
            snapshot.query(std::slice::from_ref(&filter), None),
            snapshot.query_full_scan(std::slice::from_ref(&filter), None)
        );
        assert_eq!(
            snapshot.query(
                std::slice::from_ref(&filter),
                Some(&BTreeSet::from([relay.clone()]))
            ),
            snapshot.query_full_scan(
                std::slice::from_ref(&filter),
                Some(&BTreeSet::from([relay.clone()]))
            )
        );
    }
}

#[tokio::test]
async fn expiry_is_tolerant_atomic_and_occurs_without_later_traffic() {
    let clock = ManualClock::new(Timestamp::from_secs(100));
    let events = Events::with_clock(MemoryEventStore::new(), clock.clone()).unwrap();
    let keys = Keys::generate();
    let already_due = signed(
        &keys,
        Kind::TextNote,
        90,
        "due",
        vec![
            Tag::parse(["expiration", "bad"]).unwrap(),
            Tag::parse(["expiration", "100"]).unwrap(),
        ],
    );
    events.accept(already_due.clone(), None).unwrap();
    let snapshot = events.current().unwrap();
    assert!(snapshot.record(&already_due.id).is_some());
    assert!(
        snapshot
            .query(&[Filter::new().id(already_due.id)], None)
            .is_empty()
    );

    let future = signed(
        &keys,
        Kind::TextNote,
        101,
        "future",
        vec![
            Tag::parse(["expiration", "120"]).unwrap(),
            Tag::parse(["expiration", "110"]).unwrap(),
            Tag::parse(["expiration", "nope"]).unwrap(),
        ],
    );
    events.accept(future.clone(), None).unwrap();
    assert_eq!(
        events.current().unwrap().earliest_expiration(),
        Some(Timestamp::from_secs(110))
    );
    let mut changed = events.subscribe_changes();
    clock.set(Timestamp::from_secs(110));
    tokio::time::timeout(Duration::from_secs(1), changed.changed())
        .await
        .expect("expiry wake")
        .unwrap();
    let expired = events.current().unwrap();
    assert!(
        expired
            .query(&[Filter::new().id(future.id)], None)
            .is_empty()
    );
    assert_eq!(expired.accepted_len(), 2);
}

#[tokio::test]
async fn bounded_change_fallback_retains_every_canonical_fact() {
    let store = MemoryEventStore::with_change_limit(2);
    let events =
        Events::with_clock(store.clone(), ManualClock::new(Timestamp::from_secs(100))).unwrap();
    let keys = Keys::generate();
    let mut ids = BTreeSet::<EventId>::new();
    for index in 0..5 {
        let event = signed(
            &keys,
            Kind::TextNote,
            10 + index,
            &format!("{index}"),
            vec![],
        );
        ids.insert(event.id);
        events.accept(event, None).unwrap();
    }
    let snapshot = store.read().unwrap();
    assert_eq!(snapshot.accepted_len(), 5);
    assert_eq!(snapshot.revision().get(), 5);
    assert_eq!(
        snapshot.changes_since(Revision::INITIAL),
        ChangesSince::SnapshotRequired
    );
    assert_eq!(
        snapshot
            .query(&[Filter::new().ids(ids.iter().copied())], None)
            .len(),
        5
    );
}

#[tokio::test]
async fn expiry_wait_replacement_is_state_derived_and_stale_completion_is_ignored() {
    let clock = RecordingClock::new(Timestamp::from_secs(100));
    let events = Events::with_clock(MemoryEventStore::new(), clock.clone()).unwrap();
    let keys = Keys::generate();
    let later = signed(
        &keys,
        Kind::TextNote,
        101,
        "later",
        vec![Tag::parse(["expiration", "120"]).unwrap()],
    );
    events.accept(later, None).unwrap();
    assert_eq!(clock.waits(), vec![Timestamp::from_secs(120)]);

    events
        .accept(
            signed(&keys, Kind::TextNote, 102, "no deadline", vec![]),
            None,
        )
        .unwrap();
    assert_eq!(clock.waits(), vec![Timestamp::from_secs(120)]);

    let earlier = signed(
        &keys,
        Kind::TextNote,
        103,
        "earlier",
        vec![Tag::parse(["expiration", "110"]).unwrap()],
    );
    events.accept(earlier, None).unwrap();
    assert_eq!(
        clock.waits(),
        vec![Timestamp::from_secs(120), Timestamp::from_secs(110)]
    );

    let mut signal = events.subscribe_changes();
    clock.set(Timestamp::from_secs(120));
    tokio::time::timeout(Duration::from_secs(1), signal.changed())
        .await
        .expect("current expiry completed")
        .unwrap();
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
    assert_eq!(events.current().unwrap().revision().get(), 4);
    assert_eq!(events.current().unwrap().visible_len(), 1);
}

#[tokio::test]
async fn failed_store_transition_exposes_no_revision_or_wake() {
    let events =
        Events::with_clock(RejectingStore, ManualClock::new(Timestamp::from_secs(100))).unwrap();
    let signal = events.subscribe_changes();
    let event = signed(&Keys::generate(), Kind::TextNote, 10, "valid", vec![]);
    assert_eq!(
        events.accept(event, None),
        Err(AcceptanceError::Store("controlled refusal"))
    );
    assert_eq!(events.current().unwrap().revision(), Revision::INITIAL);
    assert!(!signal.has_changed().unwrap());
}

#[tokio::test]
async fn consumed_wait_with_nothing_due_installs_a_fresh_same_deadline_wait() {
    let clock = TriggerClock::new(Timestamp::from_secs(100));
    let events = Events::with_clock(MemoryEventStore::new(), clock.clone()).unwrap();
    let future = signed(
        &Keys::generate(),
        Kind::TextNote,
        101,
        "future",
        vec![Tag::parse(["expiration", "110"]).unwrap()],
    );
    events.accept(future.clone(), None).unwrap();
    assert_eq!(clock.waits(), vec![Timestamp::from_secs(110)]);
    let revision = events.current().unwrap().revision();

    clock.complete_current_wait();
    for _ in 0..8 {
        tokio::task::yield_now().await;
        if clock.waits().len() == 2 {
            break;
        }
    }
    assert_eq!(events.current().unwrap().revision(), revision);
    assert_eq!(
        clock.waits(),
        vec![Timestamp::from_secs(110), Timestamp::from_secs(110)]
    );

    let mut signal = events.subscribe_changes();
    clock.set_now(Timestamp::from_secs(110));
    clock.complete_current_wait();
    tokio::time::timeout(Duration::from_secs(1), signal.changed())
        .await
        .expect("fresh wait completed")
        .unwrap();
    assert!(
        events
            .current()
            .unwrap()
            .query(&[Filter::new().id(future.id)], None)
            .is_empty()
    );
}

#[tokio::test]
async fn overlapping_reads_observe_whole_revisions() {
    let store = MemoryEventStore::new();
    let events =
        Events::with_clock(store.clone(), ManualClock::new(Timestamp::from_secs(100))).unwrap();
    let keys = Keys::generate();
    let writer = std::thread::spawn(move || {
        for index in 0..32 {
            events
                .accept(
                    signed(
                        &keys,
                        Kind::TextNote,
                        10 + index,
                        &format!("{index}"),
                        vec![],
                    ),
                    None,
                )
                .unwrap();
        }
    });
    for _ in 0..2_000 {
        let snapshot = store.read().unwrap();
        assert_eq!(snapshot.accepted_len() as u64, snapshot.revision().get());
    }
    writer.join().unwrap();
    let snapshot = store.read().unwrap();
    assert_eq!(snapshot.accepted_len(), 32);
    assert_eq!(snapshot.revision().get(), 32);
}
