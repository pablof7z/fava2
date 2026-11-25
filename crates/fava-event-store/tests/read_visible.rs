mod support;

use fava_event_builder::{Draft, EventBuilder};
use fava_event_model::{DeletionTarget, EventChange, EventRank, EventWithRelays};
use fava_event_store::*;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{
    Event, FilterSnapshot, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl, Tag,
    Timestamp,
};
use fava_test_support::TestAccount;
use std::collections::BTreeSet;
use std::sync::Arc;
use support::gated;

async fn signed(account: &TestAccount, kind: u16, at: u64, tags: Vec<Tag>) -> EventWithRelays {
    let event = account
        .sign(
            EventBuilder::new()
                .kind(kind)
                .set_content("x")
                .add_tags(tags)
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
async fn intended_relays_admit_reads_without_changing_confirmed_or_persisted_associations() {
    let (backend, store, started, permit, done) = gated(4);
    let event = signed(&TestAccount::new("intent"), KIND_TEXT_NOTE, 1, vec![]).await;
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    let filters = [FilterSnapshot::new().id(event.id())];
    store.write(&change(&event));
    started.recv().unwrap();
    assert!(store.query(&filters, Some(&[a.clone()].into())).is_empty());
    store.set_intended_relays(event.id(), [a.clone()].into());
    assert_eq!(
        store.query(&filters, Some(&[a.clone()].into())),
        vec![event.clone()]
    );
    assert!(store.query(&filters, Some(&[b.clone()].into())).is_empty());
    store.set_intended_relays(event.id(), [a.clone(), b.clone()].into());
    assert_eq!(
        store.query(&filters, Some(&[b.clone()].into())),
        vec![event.clone()]
    );
    let mut confirmed = event.clone();
    confirmed.relays.insert(a.clone());
    store.write(&change(&confirmed));
    store.set_intended_relays(event.id(), BTreeSet::new());
    assert_eq!(
        store.query(&filters, Some(&[a.clone()].into())),
        vec![confirmed.clone()]
    );
    assert!(store.query(&filters, Some(&[b.clone()].into())).is_empty());
    permit.send(()).unwrap();
    done.recv().unwrap();
    permit.send(()).unwrap();
    done.recv().unwrap();
    store.set_intended_relays(event.id(), [b.clone()].into());
    let reopened = EventStore::new(backend);
    assert_eq!(reopened.query(&filters, Some(&[a].into())), vec![confirmed]);
    assert!(reopened.query(&filters, Some(&[b].into())).is_empty());
    assert!(reopened.intended_relays(&event.id()).is_empty());
}

#[tokio::test]
async fn unflushed_event_rank_and_deletion_are_readable_without_waiting_for_writer() {
    let (backend, store, started, permit, done) = gated(4);
    let author = TestAccount::new("author");
    let record = signed(&author, KIND_METADATA, 1, vec![]).await;
    let coordinate = record.event.coordinate().unwrap();
    let deleter = signed(
        &author,
        KIND_EVENT_DELETION,
        2,
        vec![Tag::event(record.id())],
    )
    .await;
    store.write(&change(&record));
    store.write(&EventChange {
        mark_deleted: vec![DeletionTarget::Id {
            id: record.id(),
            author: author.public_key(),
        }],
        ..change(&deleter)
    });
    started.recv().unwrap();
    assert!(
        backend
            .read(&[FilterSnapshot::new().id(record.id())])
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store.query(&[FilterSnapshot::new().id(record.id())], None),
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
            .read(&[FilterSnapshot::new().id(record.id())])
            .unwrap()
            .is_empty()
    );
    permit.send(()).unwrap();
    done.recv().unwrap();
}

#[tokio::test]
async fn count_is_the_backend_count_and_leaves_out_unapplied_and_ephemeral_writes() {
    let (_backend, store, started, permit, done) = gated(4);
    let author = TestAccount::new("author");
    assert_eq!(store.count(), Some(0));
    store.write(&change(&signed(&author, 20001, 1, vec![]).await));
    let record = signed(&author, KIND_TEXT_NOTE, 1, vec![]).await;
    store.write(&change(&record));
    started.recv().unwrap();
    // Queryable, but the backend has not applied it yet.
    assert_eq!(
        store
            .query(&[FilterSnapshot::new().id(record.id())], None)
            .len(),
        1
    );
    assert_eq!(store.count(), Some(0));
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(store.count(), Some(1));
}

#[tokio::test]
async fn ephemeral_records_are_never_flushed_even_after_a_later_write_is_applied() {
    let (backend, store, started, permit, done) = gated(1);

    let ephemeral = signed(&TestAccount::new("author"), 20001, 1, vec![]).await;
    store.write(&change(&ephemeral));
    assert!(
        store
            .query(&[FilterSnapshot::new().id(ephemeral.id())], None)
            .is_empty()
    );

    let ordinary = signed(&TestAccount::new("other"), KIND_TEXT_NOTE, 1, vec![]).await;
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
            .read(&[FilterSnapshot::new().id(ephemeral.id())])
            .unwrap()
            .is_empty()
    );
    assert!(
        !backend
            .read(&[FilterSnapshot::new().id(ordinary.id())])
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn relays_accumulate_and_a_signed_copy_wins_across_unflushed_writes() {
    let (_backend, store, _started, permit, done) = gated(4);
    let author = TestAccount::new("author");
    let full = signed(&author, KIND_TEXT_NOTE, 1, vec![]).await;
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
    let held = store.query(&[FilterSnapshot::new().id(full.id())], None);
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
    let first = signed(&author, KIND_METADATA, 1, vec![]).await;
    let second = signed(&author, KIND_METADATA, 2, vec![]).await;
    let deleter = signed(
        &author,
        KIND_EVENT_DELETION,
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
        mark_deleted: vec![DeletionTarget::Id {
            id: first.id(),
            author: author.public_key(),
        }],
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
        store.query(&[FilterSnapshot::new().kind(KIND_METADATA)], None),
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
    let build = async |kind: u16, at: u64| signed(&author, kind, at, vec![]).await;
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2) = (build(KIND_METADATA, 1).await, build(KIND_METADATA, 2).await);
    let (note1, note2) = (
        build(KIND_TEXT_NOTE, 3).await,
        build(KIND_TEXT_NOTE, 4).await,
    );
    for event in [&v1, &v2, &note1, &note2] {
        store.write(&change(event));
    }
    let profiles = FilterSnapshot::new().kind(KIND_METADATA);
    assert_eq!(
        store.query(std::slice::from_ref(&profiles), None),
        vec![v2.clone()]
    );
    assert_eq!(
        store.query(&[FilterSnapshot::new().id(v1.id())], None),
        vec![v1.clone()]
    );
    // Newest first, each filter's limit applied, filters unioned.
    assert_eq!(
        store.query(
            &[
                FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(1),
                profiles.clone()
            ],
            None
        ),
        vec![note2, v2.clone()]
    );
    // The current version is removed: nothing is current, the older version stays readable by ID.
    store.write(&EventChange {
        deletes: vec![v2.id()],
        ..Default::default()
    });
    assert!(store.query(&[profiles], None).is_empty());
    assert!(
        store
            .query(&[FilterSnapshot::new().id(v2.id())], None)
            .is_empty()
    );
    assert_eq!(
        store.query(&[FilterSnapshot::new().id(v1.id())], None),
        vec![v1]
    );
}

#[tokio::test]
async fn unflushed_versions_answer_id_filters_alone_and_beside_a_filter_that_names_no_id() {
    let (_backend, store, started, permit, done) = gated(4);
    let author = TestAccount::new("author");
    let (v1, v2) = (
        signed(&author, KIND_METADATA, 1, vec![]).await,
        signed(&author, KIND_METADATA, 2, vec![]).await,
    );
    let other = signed(&TestAccount::new("other"), KIND_TEXT_NOTE, 3, vec![]).await;
    store.write(&change(&v1));
    store.write(&change(&v2));
    store.write(&change(&other));
    started.recv().unwrap();
    // Ids alone: the exact versions, an unknown id adds nothing.
    let unknown = signed(&author, KIND_TEXT_NOTE, 9, vec![]).await;
    assert_eq!(
        store.query(
            &[
                FilterSnapshot::new().id(v1.id()),
                FilterSnapshot::new().id(unknown.id()).id(other.id())
            ],
            None
        ),
        vec![other.clone(), v1.clone()]
    );
    // An id filter beside a kind filter: the named old version and the coordinate's current one.
    assert_eq!(
        store.query(
            &[
                FilterSnapshot::new().id(v1.id()),
                FilterSnapshot::new().kind(KIND_METADATA)
            ],
            None
        ),
        vec![v2.clone(), v1.clone()]
    );
    // An unflushed removal hides the id.
    store.write(&EventChange {
        deletes: vec![v1.id()],
        ..Default::default()
    });
    assert!(
        store
            .query(&[FilterSnapshot::new().id(v1.id())], None)
            .is_empty()
    );
    for _ in 0..4 {
        permit.send(()).unwrap();
    }
    for _ in 0..4 {
        done.recv().unwrap();
    }
}

#[tokio::test]
async fn a_superseded_write_leaves_the_pointer_on_the_newer_version() {
    let author = TestAccount::new("author");
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let old = signed(&author, KIND_METADATA, 1, vec![]).await;
    let new = signed(&author, KIND_METADATA, 2, vec![]).await;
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
        store.query(&[FilterSnapshot::new().kind(KIND_METADATA)], None),
        vec![new]
    );
    assert_eq!(
        store.query(&[FilterSnapshot::new().id(old.id())], None),
        vec![old]
    );
}

#[tokio::test]
async fn broad_queries_hide_versions_at_or_before_the_deletion_cutoff_even_without_a_pointer() {
    let author = TestAccount::new("author");
    let build = async |at: u64| signed(&author, KIND_METADATA, at, vec![]).await;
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
                KIND_EVENT_DELETION,
                4,
                vec![Tag::coordinate(&coordinate, None)],
            )
            .await,
        ),
        deletes: vec![v2.id()],
        mark_deleted: vec![DeletionTarget::Coordinate {
            coordinate: coordinate.clone(),
            before: Timestamp::from_secs(4),
        }],
        ..Default::default()
    });
    // v3 is published and stopped unconfirmed: v1 is under the cutoff, so the pointer is cleared.
    store.write(&change(&v3));
    store.stop(&v3.event, None, &[]);
    let profiles = FilterSnapshot::new().kind(KIND_METADATA);
    assert!(store.query(&[profiles], None).is_empty());
    assert_eq!(
        store.query(&[FilterSnapshot::new().id(v1.id())], None),
        vec![v1]
    );
}

#[tokio::test]
async fn unflushed_stop_moves_the_pointer_back_and_unmarks_before_the_writer_runs() {
    let (backend, store, _started, permit, done) = gated(8);
    let author = TestAccount::new("author");
    let (v1, v2) = (
        signed(&author, KIND_METADATA, 1, vec![]).await,
        signed(&author, KIND_METADATA, 2, vec![]).await,
    );
    let coordinate = v1.event.coordinate().unwrap();
    let deleter = signed(
        &author,
        KIND_EVENT_DELETION,
        5,
        vec![Tag::event(v1.id()), Tag::coordinate(&coordinate, None)],
    )
    .await;
    for event in [&v1, &v2] {
        store.write(&change(event));
        permit.send(()).unwrap();
        done.recv().unwrap();
    }
    let markers = vec![
        DeletionTarget::Id {
            id: v1.id(),
            author: author.public_key(),
        },
        DeletionTarget::Coordinate {
            coordinate: coordinate.clone(),
            before: Timestamp::from_secs(5),
        },
    ];
    store.write(&EventChange {
        mark_deleted: markers.clone(),
        ..change(&deleter)
    });
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(store.is_deleted(&v1.id(), &author.public_key()), Some(true));
    // The stops are unflushed: the writer is blocked on them.
    store.stop(&deleter.event, None, &markers);
    store.stop(&v2.event, Some(&v1), &[]);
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
    store.stop(&v1.event, None, &[]);
    assert_eq!(store.latest(&coordinate).unwrap().latest, None);
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(backend.latest(&coordinate).unwrap().latest, None);
}

#[tokio::test]
async fn marker_only_writes_and_unmarks_are_visible_in_order() {
    let (backend, store, started, permit, done) = gated(0);
    let author = TestAccount::new("author");
    let target = signed(&author, KIND_METADATA, 1, vec![]).await;
    let stopped = signed(&author, KIND_EVENT_DELETION, 2, vec![]).await;
    let coordinate = target.event.coordinate().unwrap();
    let exact = DeletionTarget::Id {
        id: target.id(),
        author: author.public_key(),
    };
    let cutoff = |at| DeletionTarget::Coordinate {
        coordinate: coordinate.clone(),
        before: Timestamp::from_secs(at),
    };
    let exact_in_cache = || store.is_deleted(&target.id(), &author.public_key());
    let exact_in_backend = || {
        backend
            .is_deleted(&target.id(), &author.public_key())
            .unwrap()
    };
    let cutoff_in_cache = || store.latest(&coordinate).unwrap().deleted_before;
    let cutoff_in_backend = || backend.latest(&coordinate).unwrap().deleted_before;

    store.write(&EventChange {
        mark_deleted: vec![exact.clone(), cutoff(2)],
        ..Default::default()
    });
    started
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(exact_in_cache(), Some(true));
    assert_eq!(cutoff_in_cache(), Some(Timestamp::from_secs(2)));
    assert!(!exact_in_backend());
    assert_eq!(cutoff_in_backend(), None);
    permit.send(()).unwrap();
    done.recv().unwrap();

    store.stop(&stopped.event, None, &[exact.clone(), cutoff(2)]);
    started.recv().unwrap();
    assert_eq!(exact_in_cache(), Some(false));
    assert_eq!(cutoff_in_cache(), None);
    assert!(exact_in_backend());
    assert_eq!(cutoff_in_backend(), Some(Timestamp::from_secs(2)));

    store.write(&EventChange {
        mark_deleted: vec![exact, cutoff(3)],
        ..Default::default()
    });
    permit.send(()).unwrap();
    done.recv().unwrap();
    // Entering the next write proves the earlier stop's pending operation was retired.
    started.recv().unwrap();
    assert_eq!(exact_in_cache(), Some(true));
    assert_eq!(cutoff_in_cache(), Some(Timestamp::from_secs(3)));
    assert!(!exact_in_backend());
    assert_eq!(cutoff_in_backend(), None);
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert!(exact_in_backend());
    assert_eq!(cutoff_in_backend(), Some(Timestamp::from_secs(3)));
}

#[tokio::test]
async fn stopping_a_version_the_pointer_does_not_name_leaves_the_pointer() {
    let author = TestAccount::new("author");
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2) = (
        signed(&author, KIND_METADATA, 1, vec![]).await,
        signed(&author, KIND_METADATA, 2, vec![]).await,
    );
    let coordinate = v1.event.coordinate().unwrap();
    store.write(&change(&v1));
    store.write(&change(&v2));
    store.stop(&v1.event, None, &[]);
    assert_eq!(
        store.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(&v2.event))
    );
    assert!(
        store
            .query(&[FilterSnapshot::new().id(v1.id())], None)
            .is_empty()
    );
}

fn at_relay(mut record: EventWithRelays, relay: &str) -> EventWithRelays {
    record.relays = [RelayUrl::parse(relay).unwrap()].into();
    record
}

#[tokio::test]
async fn filters_without_a_limit_get_the_default_and_an_explicit_limit_wins() {
    let author = TestAccount::new("author");
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let total = DEFAULT_QUERY_LIMIT as u64 + 5;
    for at in 1..=total {
        store.write(&change(&signed(&author, KIND_TEXT_NOTE, at, vec![]).await));
    }
    let newest = store.query(&[FilterSnapshot::new()], None);
    assert_eq!(newest.len(), DEFAULT_QUERY_LIMIT);
    assert_eq!(newest[0].event.created_at, Timestamp::from_secs(total));
    assert_eq!(
        store
            .query(
                &[FilterSnapshot::new().limit(DEFAULT_QUERY_LIMIT + 5)],
                None
            )
            .len(),
        DEFAULT_QUERY_LIMIT + 5
    );
    assert_eq!(
        store.query(&[FilterSnapshot::new().limit(3)], None).len(),
        3
    );
}

#[tokio::test]
async fn a_filter_without_a_limit_naming_ids_gets_its_id_count() {
    let author = TestAccount::new("author");
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let total = DEFAULT_QUERY_LIMIT as u64 + 100;
    let mut ids = Vec::new();
    for at in 1..=total {
        let record = signed(&author, KIND_TEXT_NOTE, at, vec![]).await;
        ids.push(record.id());
        store.write(&change(&record));
    }
    assert_eq!(
        store
            .query(&[FilterSnapshot::new().ids(ids.clone())], None)
            .len(),
        ids.len()
    );
    assert_eq!(
        store
            .query(&[FilterSnapshot::new().ids(ids).limit(3)], None)
            .len(),
        3
    );
}

#[tokio::test]
async fn a_limited_read_that_loses_versions_afterward_returns_fewer_without_reading_again() {
    let author = TestAccount::new("author");
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let store = EventStore::new(backend.clone());
    let (old, current) = (
        signed(&author, KIND_METADATA, 1, vec![]).await,
        signed(&author, KIND_METADATA, 2, vec![]).await,
    );
    let note = signed(&author, KIND_TEXT_NOTE, 0, vec![]).await;
    // Written to the backend directly, so nothing is unflushed and the limited read decides.
    for event in [&old, &current, &note] {
        backend.write(&change(event)).unwrap();
    }
    // The 2 newest stored events are both versions of one profile; the older is dropped and
    // the note is not read in its place.
    assert_eq!(
        store.query(&[FilterSnapshot::new().limit(2)], None),
        vec![current]
    );
}

#[tokio::test]
async fn only_events_seen_on_an_admitted_relay_are_returned() {
    let author = TestAccount::new("author");
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let first = at_relay(
        signed(&author, KIND_TEXT_NOTE, 1, vec![]).await,
        "wss://one.example",
    );
    let second = at_relay(
        signed(&author, KIND_TEXT_NOTE, 2, vec![]).await,
        "wss://two.example",
    );
    let bare = signed(&author, KIND_TEXT_NOTE, 3, vec![]).await;
    for event in [&first, &second, &bare] {
        store.write(&change(event));
    }
    let admitted: BTreeSet<_> = [RelayUrl::parse("wss://one.example").unwrap()].into();
    assert_eq!(
        store.query(&[FilterSnapshot::new()], Some(&admitted)),
        vec![first]
    );
    assert!(
        store
            .query(&[FilterSnapshot::new()], Some(&BTreeSet::new()))
            .is_empty()
    );
    assert_eq!(store.query(&[FilterSnapshot::new()], None).len(), 3);
}

#[tokio::test]
async fn expired_events_are_never_returned_and_are_deleted() {
    let author = TestAccount::new("author");
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let store = EventStore::new(backend.clone());
    let lapsed = signed(
        &author,
        KIND_TEXT_NOTE,
        1,
        vec![Tag::expiration(Timestamp::from_secs(2))],
    )
    .await;
    let live = signed(&author, KIND_TEXT_NOTE, 2, vec![]).await;
    backend.write(&change(&lapsed)).unwrap();
    backend.write(&change(&live)).unwrap();
    assert_eq!(
        store.query(&[FilterSnapshot::new()], None),
        vec![live.clone()]
    );
    for _ in 0..100 {
        if backend
            .read(&[FilterSnapshot::new().id(lapsed.id())])
            .unwrap()
            .is_empty()
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the expired event stayed in storage");
}
