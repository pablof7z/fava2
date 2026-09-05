use std::collections::BTreeSet;
use std::time::Duration;

use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock, RelayUrl};
use fava_publications::{MemoryPublicationStore, PublicationInput, Publications, WriteRelays};
use fava_subscriptions::{
    BoundMatch, ClosedQuery, EventSelectionTemplate, LocalFirstSubscriptions, Query, ScalarKind,
    Subscriptions, ValueField, ValueSet,
};
use nostr::prelude::{Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp};

fn signed(keys: &Keys, kind: Kind, at: u64, content: &str) -> Event {
    EventBuilder::new(kind, content)
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(keys)
        .unwrap()
}

fn ids(
    handle: &fava_subscriptions::Subscription<MemoryEventStore, ManualClock>,
) -> BTreeSet<String> {
    handle
        .current()
        .events()
        .iter()
        .map(|record| record.event().id.to_hex())
        .collect()
}

#[tokio::test]
async fn explicit_source_modes_and_empty_sets_remain_distinct() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let subscriptions = Subscriptions::new(events.clone());
    let r1 = RelayUrl::parse("wss://r1.example").unwrap();
    let r2 = RelayUrl::parse("wss://r2.example").unwrap();
    let keys = Keys::generate();
    let local = signed(&keys, Kind::TextNote, 10, "local");
    events.accept(local.clone(), None).unwrap();

    let from_empty = subscriptions
        .subscribe(Query::from([Filter::new()], []).unwrap())
        .unwrap();
    let routed = subscriptions
        .subscribe(Query::routed([Filter::new()]).unwrap())
        .unwrap();
    let only_empty = subscriptions
        .subscribe(Query::only_from([Filter::new()], []).unwrap())
        .unwrap();
    let from_r1 = subscriptions
        .subscribe(Query::from([Filter::new()], [r1.clone()]).unwrap())
        .unwrap();
    let only_r1 = subscriptions
        .subscribe(Query::only_from([Filter::new()], [r1.clone()]).unwrap())
        .unwrap();
    assert_eq!(ids(&from_empty), BTreeSet::from([local.id.to_hex()]));
    assert_eq!(ids(&routed), BTreeSet::from([local.id.to_hex()]));
    assert!(ids(&only_empty).is_empty());
    assert_eq!(ids(&from_r1), BTreeSet::from([local.id.to_hex()]));
    assert!(ids(&only_r1).is_empty());
    assert_eq!(
        from_r1.query().selections()[0].acquisition_key(),
        only_r1.query().selections()[0].acquisition_key()
    );
    assert_ne!(from_r1.query(), only_r1.query());
    assert_ne!(routed.query(), from_empty.query());

    events.accept(local.clone(), Some(r2)).unwrap();
    tokio::task::yield_now().await;
    assert!(ids(&only_r1).is_empty());
    events.accept(local.clone(), Some(r1)).unwrap();
    assert!(only_r1.changed().await);
    assert_eq!(ids(&only_r1), BTreeSet::from([local.id.to_hex()]));
}

#[tokio::test]
async fn local_first_overlap_prefers_the_events_owned_match_without_a_gap_or_duplicate() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let publications = Publications::with_clock(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let local_first = LocalFirstSubscriptions::new(
        Subscriptions::with_accounts(events.clone(), accounts),
        publications.clone(),
    );
    let query = Query::routed([Filter::new().kind(Kind::TextNote)]).unwrap();
    let handle = local_first.subscribe(query.clone()).unwrap();
    let only_from = local_first
        .subscribe(
            Query::only_from(
                [Filter::new().kind(Kind::TextNote)],
                [RelayUrl::parse("wss://one.example").unwrap()],
            )
            .unwrap(),
        )
        .unwrap();
    let event = signed(&Keys::generate(), Kind::TextNote, 10, "local first");
    let publication = publications
        .publish(PublicationInput::signed(event.clone(), WriteRelays::to([])))
        .unwrap();
    assert!(handle.changed().await);
    assert!(handle.current().events().is_empty());
    assert_eq!(handle.current().pending().len(), 1);
    assert!(only_from.current().pending().is_empty());

    // This is the intentional cross-owner overlap: Events has committed while
    // Publications has not yet retired its pending projection.
    events.accept(event.clone(), None).unwrap();
    assert!(handle.changed().await);
    assert_eq!(handle.current().events().len(), 1);
    assert!(handle.current().pending().is_empty());
    assert!(publication.current().unwrap().pending_projection());

    publications.advance_event_acceptance();
    assert!(handle.changed().await);
    assert_eq!(handle.current().events().len(), 1);
    assert!(handle.current().pending().is_empty());
}

#[tokio::test]
async fn correlated_values_keep_one_bound_match_per_complete_pair() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let subscriptions = Subscriptions::with_accounts(events.clone(), accounts.clone());
    let alice = Keys::generate();
    accounts.add_account(alice.public_key()).unwrap();
    accounts.select_account(alice.public_key()).unwrap();
    let relay = "wss://groups.example";
    for (at, group) in [(10, "photos"), (11, "notes")] {
        events
            .accept(
                EventBuilder::new(Kind::TextNote, "source")
                    .tag(Tag::parse(["g", group, relay]).unwrap())
                    .custom_created_at(Timestamp::from_secs(at))
                    .finalize(&alice)
                    .unwrap(),
                None,
            )
            .unwrap();
    }
    let state = EventBuilder::new(Kind::TextNote, "state")
        .tag(Tag::parse(["d", "photos"]).unwrap())
        .tag(Tag::parse(["d", "notes"]).unwrap())
        .custom_created_at(Timestamp::from_secs(12))
        .finalize(&Keys::generate())
        .unwrap();
    events
        .accept(
            state.clone(),
            Some(fava_events::RelayUrl::parse(relay).unwrap()),
        )
        .unwrap();

    let source = ValueSet::current_account()
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                .unwrap()
                .author(ValueField::scalar(ScalarKind::PublicKey)),
        )
        .unwrap();
    let groups = source
        .tag_row(
            "g",
            [
                (ValueField::new("id", ScalarKind::Text), 1),
                (ValueField::new("relay", ScalarKind::Relay), 2),
            ],
        )
        .unwrap();
    let states = groups
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                .unwrap()
                .tag_value('d', ValueField::new("id", ScalarKind::Text))
                .only_from(ValueField::new("relay", ScalarKind::Relay)),
        )
        .unwrap();
    let handle = subscriptions
        .subscribe_closed::<String, _>(
            ClosedQuery::new([], [states]).unwrap(),
            |bounds: &[BoundMatch]| {
                bounds
                    .iter()
                    .map(|bound| bound.record().event().id.to_hex())
                    .collect()
            },
        )
        .unwrap();
    assert_eq!(handle.current().matches().len(), 3);
    assert_eq!(handle.current().bound_matches().len(), 2);
    assert_eq!(
        handle.current().result(),
        &[state.id.to_hex(), state.id.to_hex()]
    );
}

#[tokio::test]
async fn equivalent_handles_share_a_node_and_last_drop_cleans_it_up() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let subscriptions = Subscriptions::new(events);
    let query = Query::from([Filter::new()], []).unwrap();
    let first = subscriptions.subscribe(query.clone()).unwrap();
    let second = subscriptions.subscribe(query).unwrap();
    assert_eq!(subscriptions.active_nodes(), 1);
    drop(first);
    assert_eq!(subscriptions.active_nodes(), 1);
    drop(second);
    assert_eq!(subscriptions.active_nodes(), 0);
}

#[tokio::test]
async fn irrelevant_changes_do_not_advance_or_wake() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let subscriptions = Subscriptions::new(events.clone());
    let keys = Keys::generate();
    let handle = subscriptions
        .subscribe(
            Query::from(
                [Filter::new().author(keys.public_key()).kind(Kind::TextNote)],
                [],
            )
            .unwrap(),
        )
        .unwrap();
    let processing_barrier = subscriptions
        .subscribe(
            Query::from(
                [Filter::new().author(keys.public_key()).kind(Kind::Metadata)],
                [],
            )
            .unwrap(),
        )
        .unwrap();
    let before = handle.current();
    events
        .accept(signed(&keys, Kind::Metadata, 10, "unrelated"), None)
        .unwrap();
    assert!(processing_barrier.changed().await);

    assert_eq!(handle.current(), before);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), handle.changed())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn coalesced_wake_and_snapshot_fallback_rebuild_latest_complete_level() {
    let events = Events::with_clock(
        MemoryEventStore::with_change_limit(1),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let subscriptions = Subscriptions::new(events.clone());
    let handle = subscriptions
        .subscribe(Query::from([Filter::new().kind(Kind::TextNote)], []).unwrap())
        .unwrap();
    let keys = Keys::generate();
    let mut expected = BTreeSet::new();
    for index in 0..4 {
        let event = signed(&keys, Kind::TextNote, 10 + index, &format!("{index}"));
        expected.insert(event.id.to_hex());
        events.accept(event, None).unwrap();
    }
    assert!(handle.changed().await);
    let current = handle.current();
    assert_eq!(current.events_revision().get(), 4);
    assert_eq!(current.revision().get(), 1);
    assert_eq!(ids(&handle), expected);
    let rebuilt_owner = Subscriptions::new(events);
    let rebuilt = rebuilt_owner
        .subscribe(Query::from([Filter::new().kind(Kind::TextNote)], []).unwrap())
        .unwrap();
    assert_eq!(ids(&handle), ids(&rebuilt));
}

#[tokio::test]
async fn attach_before_snapshot_prevents_a_concurrent_opening_miss() {
    for round in 0..64 {
        let events = Events::with_clock(
            MemoryEventStore::new(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(events.clone());
        let event = signed(&Keys::generate(), Kind::TextNote, 10 + round, "race");
        let expected = event.id.to_hex();
        let writer = std::thread::spawn(move || events.accept(event, None).unwrap());
        let handle = subscriptions
            .subscribe(Query::from([Filter::new().kind(Kind::TextNote)], []).unwrap())
            .unwrap();
        writer.join().unwrap();
        if !ids(&handle).contains(&expected) {
            assert!(handle.changed().await);
        }
        assert!(ids(&handle).contains(&expected));
    }
}

#[tokio::test]
async fn current_account_follow_winner_reacts_through_one_closed_handle() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let subscriptions = Subscriptions::with_accounts(events.clone(), accounts.clone());
    let alice = Keys::generate();
    let bob = Keys::generate();
    let carol = Keys::generate();
    for key in [&alice, &bob, &carol] {
        accounts.add_account(key.public_key()).unwrap();
    }

    let alice_follows_bob = EventBuilder::new(Kind::ContactList, "")
        .tag(Tag::parse(["p", &bob.public_key().to_hex()]).unwrap())
        .custom_created_at(Timestamp::from_secs(10))
        .finalize(&alice)
        .unwrap();
    let carol_follows_alice = EventBuilder::new(Kind::ContactList, "")
        .tag(Tag::parse(["p", &alice.public_key().to_hex()]).unwrap())
        .custom_created_at(Timestamp::from_secs(11))
        .finalize(&carol)
        .unwrap();
    let bob_note = signed(&bob, Kind::TextNote, 12, "bob");
    let alice_note = signed(&alice, Kind::TextNote, 13, "alice");
    for event in [
        alice_follows_bob,
        carol_follows_alice,
        bob_note.clone(),
        alice_note.clone(),
    ] {
        events.accept(event, None).unwrap();
    }
    accounts.select_account(alice.public_key()).unwrap();

    let current = ValueSet::current_account();
    let follows = current
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::ContactList)])
                .unwrap()
                .author(ValueField::scalar(ScalarKind::PublicKey)),
        )
        .unwrap()
        .tag_scalar("p", 1, ScalarKind::PublicKey);
    let notes = follows
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                .unwrap()
                .author(ValueField::scalar(ScalarKind::PublicKey)),
        )
        .unwrap();
    let handle = subscriptions
        .subscribe_closed::<String, _>(
            ClosedQuery::new([], [notes]).unwrap(),
            |bounds: &[BoundMatch]| {
                bounds
                    .iter()
                    .map(|bound| bound.record().event().id.to_hex())
                    .collect()
            },
        )
        .unwrap();
    assert_eq!(handle.current().result(), &[bob_note.id.to_hex()]);

    accounts.select_account(carol.public_key()).unwrap();
    assert!(handle.changed().await);
    let current = handle.current();
    assert_eq!(current.result(), &[alice_note.id.to_hex()]);
    assert!(current.accounts_revision().get() > 0);

    events
        .accept(signed(&bob, Kind::Metadata, 14, "unrelated"), None)
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(20), handle.changed())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn no_current_account_materializes_no_selection_until_an_account_is_selected() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let subscriptions = Subscriptions::with_accounts(events.clone(), accounts.clone());
    let alice = Keys::generate();
    accounts.add_account(alice.public_key()).unwrap();
    let note = signed(&alice, Kind::TextNote, 10, "alice");
    events.accept(note.clone(), None).unwrap();

    let notes = ValueSet::current_account()
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                .unwrap()
                .author(ValueField::scalar(ScalarKind::PublicKey)),
        )
        .unwrap();
    let handle = subscriptions
        .subscribe_closed::<String, _>(
            ClosedQuery::new([], [notes]).unwrap(),
            |bounds: &[BoundMatch]| {
                bounds
                    .iter()
                    .map(|bound| bound.record().event().id.to_hex())
                    .collect()
            },
        )
        .unwrap();

    // Unlike the three concrete empty ReadRelays modes, an empty reactive
    // input materializes neither a selection nor a corresponding raw match.
    let current = handle.current();
    assert!(current.matches().is_empty());
    assert!(current.bound_matches().is_empty());
    assert!(current.result().is_empty());

    accounts.select_account(alice.public_key()).unwrap();
    assert!(handle.changed().await);
    let current = handle.current();
    assert_eq!(current.matches().len(), 1);
    assert_eq!(current.bound_matches().len(), 1);
    assert_eq!(current.result(), &[note.id.to_hex()]);
}

#[tokio::test]
async fn equivalent_closed_queries_share_one_node_and_last_drop_stops_it() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let subscriptions = Subscriptions::with_accounts(events.clone(), accounts.clone());
    let alice = Keys::generate();
    accounts.add_account(alice.public_key()).unwrap();
    events
        .accept(signed(&alice, Kind::TextNote, 10, "alice"), None)
        .unwrap();

    let notes = ValueSet::current_account()
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                .unwrap()
                .author(ValueField::scalar(ScalarKind::PublicKey)),
        )
        .unwrap();
    let query = ClosedQuery::new([], [notes]).unwrap();
    let first = subscriptions
        .subscribe_closed::<usize, _>(query.clone(), |bounds: &[BoundMatch]| vec![bounds.len()])
        .unwrap();
    let second = subscriptions
        .subscribe_closed::<usize, _>(query, |bounds: &[BoundMatch]| vec![bounds.len() * 2])
        .unwrap();
    assert_eq!(subscriptions.active_closed_nodes(), 1);

    accounts.select_account(alice.public_key()).unwrap();
    assert!(first.changed().await);
    assert!(second.changed().await);
    assert_eq!(first.current().result(), &[1]);
    assert_eq!(second.current().result(), &[2]);

    drop(first);
    assert_eq!(subscriptions.active_closed_nodes(), 1);
    drop(second);
    assert_eq!(subscriptions.active_closed_nodes(), 0);
}

#[tokio::test]
async fn correlated_rows_preserve_multiplicity_and_retract_after_last_contributor() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let subscriptions = Subscriptions::with_accounts(events.clone(), accounts.clone());
    let alice = Keys::generate();
    accounts.add_account(alice.public_key()).unwrap();
    accounts.select_account(alice.public_key()).unwrap();
    let relay = "wss://groups.example";
    let source_one = EventBuilder::new(Kind::TextNote, "source one")
        .tag(Tag::parse(["g", "photos", relay]).unwrap())
        .custom_created_at(Timestamp::from_secs(10))
        .finalize(&alice)
        .unwrap();
    let source_two = EventBuilder::new(Kind::TextNote, "source two")
        .tag(Tag::parse(["g", "photos", relay]).unwrap())
        .custom_created_at(Timestamp::from_secs(11))
        .finalize(&alice)
        .unwrap();
    let target = EventBuilder::new(Kind::TextNote, "state")
        .tag(Tag::parse(["d", "photos"]).unwrap())
        .tag(Tag::parse(["d", "other"]).unwrap())
        .custom_created_at(Timestamp::from_secs(12))
        .finalize(&Keys::generate())
        .unwrap();
    events.accept(source_one.clone(), None).unwrap();
    events.accept(source_two.clone(), None).unwrap();
    events
        .accept(
            target.clone(),
            Some(fava_events::RelayUrl::parse(relay).unwrap()),
        )
        .unwrap();

    let current = ValueSet::current_account();
    let source = current
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                .unwrap()
                .author(ValueField::scalar(ScalarKind::PublicKey)),
        )
        .unwrap();
    let group = source
        .tag_row(
            "g",
            [
                (ValueField::new("id", ScalarKind::Text), 1),
                (ValueField::new("relay", ScalarKind::Relay), 2),
            ],
        )
        .unwrap();
    let states = group
        .select(
            EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                .unwrap()
                .tag_value('d', ValueField::new("id", ScalarKind::Text))
                .only_from(ValueField::new("relay", ScalarKind::Relay)),
        )
        .unwrap();
    let handle = subscriptions
        .subscribe_closed::<usize, _>(
            ClosedQuery::new([], [states]).unwrap(),
            |bounds: &[BoundMatch]| vec![bounds.len()],
        )
        .unwrap();
    assert_eq!(handle.current().bound_matches().len(), 1);
    assert_eq!(handle.current().result(), &[1]);

    let delete_one = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(source_one.id))
        .custom_created_at(Timestamp::from_secs(20))
        .finalize(&alice)
        .unwrap();
    events.accept(delete_one, None).unwrap();
    assert!(handle.changed().await);
    assert_eq!(handle.current().result(), &[1]);
    assert_eq!(handle.current().bound_matches().len(), 1);

    let delete_two = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(source_two.id))
        .custom_created_at(Timestamp::from_secs(21))
        .finalize(&alice)
        .unwrap();
    events.accept(delete_two, None).unwrap();
    assert!(handle.changed().await);
    assert!(handle.current().matches().is_empty());
    assert!(handle.current().bound_matches().is_empty());
}

#[tokio::test]
async fn tolerant_scalar_extraction_and_set_algebra_are_closed_plan_operations() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let subscriptions = Subscriptions::with_accounts(events.clone(), accounts.clone());
    let alice = Keys::generate();
    let bob = Keys::generate();
    let carol = Keys::generate();
    accounts.add_account(alice.public_key()).unwrap();
    accounts.select_account(alice.public_key()).unwrap();

    let text_source = EventBuilder::new(Kind::TextNote, "source")
        .tag(Tag::parse(["p", "not-a-public-key"]).unwrap())
        .tag(Tag::parse(["p", &bob.public_key().to_hex()]).unwrap())
        .tag(Tag::parse(["p", &carol.public_key().to_hex()]).unwrap())
        .custom_created_at(Timestamp::from_secs(10))
        .finalize(&alice)
        .unwrap();
    let metadata_source = EventBuilder::new(Kind::Metadata, "source")
        .tag(Tag::parse(["p", &bob.public_key().to_hex()]).unwrap())
        .custom_created_at(Timestamp::from_secs(11))
        .finalize(&alice)
        .unwrap();
    let bob_note = signed(&bob, Kind::TextNote, 12, "bob");
    let carol_note = signed(&carol, Kind::TextNote, 13, "carol");
    for event in [
        text_source.clone(),
        metadata_source,
        bob_note.clone(),
        carol_note.clone(),
    ] {
        events.accept(event, None).unwrap();
    }

    let root = ValueSet::current_account();
    let by_current = |kind| {
        root.select(
            EventSelectionTemplate::new([Filter::new().kind(kind)])
                .unwrap()
                .author(ValueField::scalar(ScalarKind::PublicKey)),
        )
        .unwrap()
        .tag_scalar("p", 1, ScalarKind::PublicKey)
    };
    let text = by_current(Kind::TextNote);
    let metadata = by_current(Kind::Metadata);
    let author_selection = |values: ValueSet| {
        values
            .select(
                EventSelectionTemplate::new([Filter::new().kind(Kind::TextNote)])
                    .unwrap()
                    .author(ValueField::scalar(ScalarKind::PublicKey)),
            )
            .unwrap()
    };
    let ids = |query| {
        subscriptions
            .subscribe_closed::<String, _>(query, |bounds: &[BoundMatch]| {
                bounds
                    .iter()
                    .map(|bound| bound.record().event().id.to_hex())
                    .collect()
            })
            .unwrap()
    };
    let union = ids(ClosedQuery::new(
        [],
        [author_selection(
            text.clone().union(metadata.clone()).unwrap(),
        )],
    )
    .unwrap());
    let intersection = ids(ClosedQuery::new(
        [],
        [author_selection(
            text.clone().intersection(metadata.clone()).unwrap(),
        )],
    )
    .unwrap());
    let difference =
        ids(ClosedQuery::new([], [author_selection(text.difference(metadata).unwrap())]).unwrap());
    assert_eq!(
        union
            .current()
            .result()
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([carol_note.id.to_hex(), bob_note.id.to_hex()])
    );
    assert_eq!(intersection.current().result(), &[bob_note.id.to_hex()]);
    assert_eq!(difference.current().result(), &[carol_note.id.to_hex()]);
    assert!(
        union
            .current()
            .matches()
            .iter()
            .any(|record| record.event().id == text_source.id)
    );
}
