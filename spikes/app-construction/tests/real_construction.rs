use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_app_construction_spike::{App, PublicationInput, Query, WriteRelays};
use fava_event_store_memory::MemoryEventStore;
use fava_event_store_redb::RedbEventStore;
use fava_events::{EventStore, ManualClock};
use fava_publications::{MemoryPublicationStore, PublicationStore};
use fava_publications_redb::RedbPublicationStore;
use fava_queries::QueryResult;
use fava_routing::{RouteContribution, RouteRequest, Router, Routers, SupportingWork};
use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Timestamp};

fn database_directory(label: &str) -> std::path::PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "fava-app-construction-{label}-{}-{nonce}",
        std::process::id()
    ))
}

fn clock() -> ManualClock {
    ManualClock::new(Timestamp::from_secs(10))
}

struct CountingNoDestinationRouter(Arc<AtomicUsize>);

impl Router for CountingNoDestinationRouter {
    type Input = String;

    fn choose(
        &self,
        request: &RouteRequest,
        results: &[QueryResult<Self::Input>],
    ) -> RouteContribution {
        assert!(request.as_publication().is_some());
        assert!(results.is_empty());
        self.0.fetch_add(1, Ordering::SeqCst);
        RouteContribution::ordinary([])
    }
}

async fn prove_event_round_trip<S, P>(label: &str, event_store: S, publication_store: P)
where
    S: EventStore,
    P: PublicationStore,
{
    let calculations = Arc::new(AtomicUsize::new(0));
    let app = App::new(
        event_store,
        publication_store,
        clock(),
        Routers::new().with(CountingNoDestinationRouter(Arc::clone(&calculations))),
    )
    .expect("construct erased app assembly");

    let event = EventBuilder::new(
        Kind::TextNote,
        format!("real retained publication: {label}"),
    )
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&Keys::generate())
    .expect("sign event");
    let event_id = event.id;
    let subscription = app
        .subscribe(
            Query::from([Filter::new().id(event_id)], []).filter_map(|accepted| Some(accepted.id)),
        )
        .expect("event-derived Query<EventId> returns a typed Subscription<EventId>");
    let mut subscription_changes = subscription.live();
    let initial_subscription_revision = subscription.snapshot().revision();
    assert!(subscription.snapshot().accepted().values().is_empty());

    let publication = app
        .publish(PublicationInput::signed(event.clone(), WriteRelays::Routed))
        .expect("retain a real Publication through the erased assembly");
    let mut publication_changes = publication.subscribe_changes();
    let cloned_publication = publication.clone();
    let publication_id = publication.id();
    let state = publication.current().expect("publication remains retained");
    assert_eq!(state.author(), event.pubkey);
    assert_eq!(state.materialization().event_id(), Some(event_id));
    assert!(matches!(state.write_relays(), WriteRelays::Routed));
    assert_eq!(state.destinations().count(), 0);
    assert_eq!(state.deliveries().count(), 0);

    let route = publication
        .route()
        .expect("caller-selected routing is installed for routed publication");
    let route = route.snapshot();
    assert_eq!(calculations.load(Ordering::SeqCst), 1);
    assert_eq!(route.routers().len(), 1);
    assert_eq!(route.destinations().len(), 0);
    assert_eq!(route.supporting_work(), SupportingWork::Observed);
    assert!(route.failure().is_none());
    assert_eq!(cloned_publication.id(), publication_id);

    let mut observed_publication_change = false;
    loop {
        let state = publication.current().expect("publication remains retained");
        if !state.pending_projection() {
            assert_eq!(state.materialization().event_id(), Some(event_id));
            assert!(observed_publication_change);
            break;
        }
        publication_changes
            .changed()
            .await
            .expect("Publications remains open until exact event acceptance");
        observed_publication_change = true;
    }

    subscription_changes
        .changed()
        .await
        .expect("Subscription publishes a change for publication progress");
    loop {
        let snapshot = subscription.snapshot();
        let ids: Vec<EventId> = snapshot
            .accepted()
            .values()
            .iter()
            .map(|value| *value.value())
            .collect();
        if !ids.is_empty() {
            assert_eq!(ids, [event_id]);
            assert!(snapshot.revision() > initial_subscription_revision);
            let associations = snapshot.accepted().values()[0].associations();
            assert_eq!(associations.len(), 1);
            assert_eq!(
                associations[0]
                    .accepted_record()
                    .expect("typed value retains its Events-owned association")
                    .event()
                    .id,
                event_id
            );
            break;
        }
        subscription_changes
            .changed()
            .await
            .expect("Subscription remains open until exact event-derived result");
    }

    let reattached = app
        .publication(publication_id)
        .expect("real Publication identity reattaches through App");
    assert_eq!(reattached.id(), publication_id);
    assert_eq!(
        reattached
            .current()
            .expect("reattached publication has complete state")
            .materialization()
            .event_id(),
        Some(event_id)
    );

    app.shutdown();
}

#[tokio::test(flavor = "current_thread")]
async fn all_store_pairings_write_and_read_the_exact_event_through_one_app_type() {
    let all_redb = database_directory("all-redb");
    let redb_events = database_directory("redb-events");
    let redb_publications = database_directory("redb-publications");
    for directory in [&all_redb, &redb_events, &redb_publications] {
        std::fs::create_dir_all(directory).expect("create isolated redb test directory");
    }

    prove_event_round_trip(
        "memory-memory",
        MemoryEventStore::new(),
        MemoryPublicationStore::new(),
    )
    .await;
    prove_event_round_trip(
        "redb-redb",
        RedbEventStore::create(all_redb.join("events.redb")).expect("create Events redb"),
        RedbPublicationStore::create(all_redb.join("publications.redb"))
            .expect("create Publications redb"),
    )
    .await;
    prove_event_round_trip(
        "redb-events-memory-publications",
        RedbEventStore::create(redb_events.join("events.redb")).expect("create Events redb"),
        MemoryPublicationStore::new(),
    )
    .await;
    prove_event_round_trip(
        "memory-events-redb-publications",
        MemoryEventStore::new(),
        RedbPublicationStore::create(redb_publications.join("publications.redb"))
            .expect("create Publications redb"),
    )
    .await;
}
