mod support;

use fava_event_builder::EventBuilder;
use fava_event_model::{EventChange, EventRank, EventWithRelays};
use fava_event_store::*;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{Event, Filter, Kind, Tag, Timestamp};
use fava_test_support::TestAccount;
use std::sync::Arc;
use support::gated;

async fn signed(account: &TestAccount, kind: Kind, at: u64, tags: Vec<Tag>) -> EventWithRelays {
    let event = account
        .sign(
            EventBuilder::new()
                .kind(kind)
                .content("x")
                .tags(tags)
                .created_at(Timestamp::from_secs(at))
                .finalize(account.public_key())
                .unwrap(),
        )
        .await;
    EventWithRelays {
        event: Arc::new(event),
        relays: Default::default(),
    }
}

fn change(event: &EventWithRelays) -> EventChange {
    EventChange {
        event: Some(event.clone()),
        ..Default::default()
    }
}

#[tokio::test]
async fn unflushed_event_rank_and_deletion_are_readable_without_waiting_for_writer() {
    let (backend, store, started, permit, done) = gated(4);
    let author = TestAccount::new("author");
    let record = signed(&author, Kind::METADATA, 1, vec![]).await;
    let coordinate = record.event.coordinate().unwrap();
    let deleter = signed(
        &author,
        Kind::EVENT_DELETION,
        2,
        vec![Tag::event(record.id())],
    )
    .await;
    store.write(&change(&record));
    store.write(&change(&deleter));
    started.recv().unwrap();
    assert!(
        backend
            .read(&[Filter::new().id(record.id())])
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store.query(&[Filter::new().id(record.id())]),
        vec![record.clone()]
    );
    assert_eq!(
        store.latest(&coordinate).unwrap().latest.unwrap().id,
        record.id()
    );
    assert_eq!(
        store.is_deleted(&record.id(), &record.event.pubkey),
        Some(true)
    );
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert!(
        !backend
            .read(&[Filter::new().id(record.id())])
            .unwrap()
            .is_empty()
    );
    permit.send(()).unwrap();
    done.recv().unwrap();
}

#[tokio::test]
async fn ephemeral_records_are_never_flushed_even_after_a_later_write_is_applied() {
    let (backend, store, started, permit, done) = gated(1);

    let ephemeral = signed(&TestAccount::new("author"), Kind::from(20001), 1, vec![]).await;
    store.write(&change(&ephemeral));
    assert!(store.query(&[Filter::new().id(ephemeral.id())]).is_empty());

    let ordinary = signed(&TestAccount::new("other"), Kind::TEXT_NOTE, 1, vec![]).await;
    store.write(&change(&ordinary));

    // The gate only fires for a write that actually reaches the backend, so this is the
    // ordinary write. The single writer thread drains its channel in order, so by the time
    // this later write has been applied, an earlier ephemeral write (if it had reached the
    // channel at all) would already have been handled too.
    started.recv().unwrap();
    permit.send(()).unwrap();
    done.recv().unwrap();

    assert!(
        backend
            .read(&[Filter::new().id(ephemeral.id())])
            .unwrap()
            .is_empty()
    );
    assert!(
        !backend
            .read(&[Filter::new().id(ordinary.id())])
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn relays_accumulate_and_a_signed_copy_wins_across_unflushed_writes() {
    let (_backend, store, _started, permit, done) = gated(4);
    let author = TestAccount::new("author");
    let full = signed(&author, Kind::TEXT_NOTE, 1, vec![]).await;
    let unsigned = EventWithRelays {
        event: Arc::new(Event {
            sig: None,
            ..(*full.event).clone()
        }),
        relays: ["wss://one.example".parse().unwrap()].into(),
    };
    let shown = EventWithRelays {
        relays: ["wss://two.example".parse().unwrap()].into(),
        ..full.clone()
    };
    store.write(&change(&unsigned));
    store.write(&change(&shown));
    let held = store.query(&[Filter::new().id(full.id())]);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].event.sig, full.event.sig);
    assert_eq!(held[0].relays.len(), 2);
    permit.send(()).unwrap();
    done.recv().unwrap();
    permit.send(()).unwrap();
    done.recv().unwrap();
}

#[tokio::test]
async fn older_write_completion_keeps_newer_pending_event_rank_and_deletion() {
    let (backend, store, started, permit, done) = gated(4);
    let author = TestAccount::new("author");
    let first = signed(&author, Kind::METADATA, 1, vec![]).await;
    let second = signed(&author, Kind::METADATA, 2, vec![]).await;
    let deleter = signed(
        &author,
        Kind::EVENT_DELETION,
        3,
        vec![Tag::event(first.id())],
    )
    .await;
    let coordinate = first.event.coordinate().unwrap();
    store.write(&change(&first));
    started.recv().unwrap();
    store.write(&change(&second));
    store.write(&EventChange {
        event: Some(deleter),
        deletes: vec![first.id()],
        ..Default::default()
    });
    permit.send(()).unwrap();
    done.recv().unwrap();
    // Entering the second physical write proves completion of the first logical overlay.
    started.recv().unwrap();
    assert_eq!(
        backend.latest(&coordinate).unwrap().latest.unwrap().id,
        first.id()
    );
    assert_eq!(
        store.latest(&coordinate).unwrap().latest.unwrap().id,
        second.id()
    );
    assert_eq!(
        store.query(&[Filter::new().kind(Kind::METADATA)]),
        vec![second]
    );
    assert_eq!(
        store.is_deleted(&first.id(), &author.public_key()),
        Some(true)
    );
    for _ in 0..2 {
        permit.send(()).unwrap();
        done.recv().unwrap();
    }
}

#[tokio::test]
async fn queries_serve_current_versions_to_broad_filters_and_exact_versions_to_ids() {
    let author = TestAccount::new("author");
    let build = async |kind: Kind, at: u64| signed(&author, kind, at, vec![]).await;
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2) = (
        build(Kind::METADATA, 1).await,
        build(Kind::METADATA, 2).await,
    );
    let (note1, note2) = (
        build(Kind::TEXT_NOTE, 3).await,
        build(Kind::TEXT_NOTE, 4).await,
    );
    for event in [&v1, &v2, &note1, &note2] {
        store.write(&change(event));
    }
    let profiles = Filter::new().kind(Kind::METADATA);
    assert_eq!(
        store.query(std::slice::from_ref(&profiles)),
        vec![v2.clone()]
    );
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1.clone()]);
    // Newest first, each filter's limit applied, filters unioned.
    assert_eq!(
        store.query(&[
            Filter::new().kind(Kind::TEXT_NOTE).limit(1),
            profiles.clone()
        ]),
        vec![note2, v2.clone()]
    );
    // The current version is removed: nothing is current, the older version stays readable by ID.
    store.write(&EventChange {
        deletes: vec![v2.id()],
        ..Default::default()
    });
    assert!(store.query(&[profiles]).is_empty());
    assert!(store.query(&[Filter::new().id(v2.id())]).is_empty());
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1]);
}

#[tokio::test]
async fn a_superseded_write_leaves_the_pointer_on_the_newer_version() {
    let author = TestAccount::new("author");
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let old = signed(&author, Kind::METADATA, 1, vec![]).await;
    let new = signed(&author, Kind::METADATA, 2, vec![]).await;
    let coordinate = new.event.coordinate().unwrap();
    store.write(&change(&new));
    store.write(&EventChange {
        event: Some(old.clone()),
        superseded: true,
        ..Default::default()
    });
    assert_eq!(
        store.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(&new.event))
    );
    assert_eq!(
        store.query(&[Filter::new().kind(Kind::METADATA)]),
        vec![new]
    );
    assert_eq!(store.query(&[Filter::new().id(old.id())]), vec![old]);
}

#[tokio::test]
async fn broad_queries_hide_versions_at_or_before_the_deletion_cutoff_even_without_a_pointer() {
    let author = TestAccount::new("author");
    let build = async |at: u64| signed(&author, Kind::METADATA, at, vec![]).await;
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2, v3) = (build(1).await, build(3).await, build(5).await);
    let coordinate = v1.event.coordinate().unwrap();
    // v1, v2 stored; a coordinate deletion at 4 removes v2 and leaves v1's row.
    store.write(&change(&v1));
    store.write(&change(&v2));
    store.write(&EventChange {
        event: Some(
            signed(
                &author,
                Kind::EVENT_DELETION,
                4,
                vec![Tag::coordinate(&coordinate, None)],
            )
            .await,
        ),
        deletes: vec![v2.id()],
        ..Default::default()
    });
    // v3 is published and stopped unconfirmed: v1 is under the cutoff, so the pointer is cleared.
    store.write(&change(&v3));
    store.stop(&v3.event, None);
    let profiles = Filter::new().kind(Kind::METADATA);
    assert!(store.query(&[profiles]).is_empty());
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1]);
}

#[tokio::test]
async fn unflushed_stop_moves_the_pointer_back_and_unmarks_before_the_writer_runs() {
    let (backend, store, _started, permit, done) = gated(8);
    let author = TestAccount::new("author");
    let (v1, v2) = (
        signed(&author, Kind::METADATA, 1, vec![]).await,
        signed(&author, Kind::METADATA, 2, vec![]).await,
    );
    let coordinate = v1.event.coordinate().unwrap();
    let deleter = signed(
        &author,
        Kind::EVENT_DELETION,
        5,
        vec![Tag::event(v1.id()), Tag::coordinate(&coordinate, None)],
    )
    .await;
    for event in [&v1, &v2, &deleter] {
        store.write(&change(event));
        permit.send(()).unwrap();
        done.recv().unwrap();
    }
    assert_eq!(store.is_deleted(&v1.id(), &author.public_key()), Some(true));
    // The stops are unflushed: the writer is blocked on them.
    store.stop(&deleter.event, None);
    store.stop(&v2.event, Some(&v1));
    let state = store.latest(&coordinate).unwrap();
    assert_eq!(state.latest, Some(EventRank::of(&v1.event)));
    assert_eq!(state.deleted_before, None);
    assert_eq!(
        store.is_deleted(&v1.id(), &author.public_key()),
        Some(false)
    );
    assert_eq!(store.versions(&coordinate).unwrap(), vec![v1.clone()]);
    for _ in 0..2 {
        permit.send(()).unwrap();
        done.recv().unwrap();
    }
    assert_eq!(
        backend.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(&v1.event))
    );
    assert_eq!(backend.latest(&coordinate).unwrap().deleted_before, None);
    assert!(!backend.is_deleted(&v1.id(), &author.public_key()).unwrap());
    // Stopping the version the pointer names, with nothing to restore, leaves nothing current.
    store.stop(&v1.event, None);
    assert_eq!(store.latest(&coordinate).unwrap().latest, None);
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(backend.latest(&coordinate).unwrap().latest, None);
}

#[tokio::test]
async fn stopping_a_version_the_pointer_does_not_name_leaves_the_pointer() {
    let author = TestAccount::new("author");
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2) = (
        signed(&author, Kind::METADATA, 1, vec![]).await,
        signed(&author, Kind::METADATA, 2, vec![]).await,
    );
    let coordinate = v1.event.coordinate().unwrap();
    store.write(&change(&v1));
    store.write(&change(&v2));
    store.stop(&v1.event, None);
    assert_eq!(
        store.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(&v2.event))
    );
    assert!(store.query(&[Filter::new().id(v1.id())]).is_empty());
}
