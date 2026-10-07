use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fava_accounts::Accounts;
use fava_event_model::SystemClock;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Events, Source};
use fava_publications::{
    PublicationId, PublicationProgress, PublicationRecord, PublicationStore, Publications,
    StoreFailure,
};
use fava_publications_store_json::JsonPublicationStore;
use fava_relay::{InboundFrame, OutboundFrame, Relay, Sent, channel_transport::ChannelTransport};
use fava_relay_pools::RelayPool;
use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing,
};
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Signature, Timestamp};

static NEXT_PATH: AtomicUsize = AtomicUsize::new(0);

/// A unique path under the system temp dir for one test.
fn temp_path(name: &str, extension: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "fava-publications-{name}-{}-{}.{extension}",
        std::process::id(),
        NEXT_PATH.fetch_add(1, Ordering::Relaxed)
    ))
}

fn fixed(relays: impl IntoIterator<Item = RelayUrl>) -> ResolvedScope {
    ResolvedScope::from(Scope {
        sources: Sources {
            exclusive_relays: Update::set(Some(relays.into_iter().collect())),
            ..Sources::default()
        },
        ..Scope::default()
    })
}

fn event_owner() -> Events {
    let path = temp_path("events", "db");
    Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap())
}

fn pool(transport: Arc<ChannelTransport>, events: Events) -> RelayPool {
    RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()))
}

fn open_routed(
    store: JsonPublicationStore,
    accounts: Accounts,
    events: Events,
    routing: Routing,
) -> Result<Publications, StoreFailure> {
    // The control end stays alive so connects wait instead of failing.
    let (transport, control) = ChannelTransport::new();
    Box::leak(Box::new(control));
    let relays = pool(transport, events.clone());
    Publications::new(
        store,
        accounts,
        events,
        relays,
        routing,
        fava_publications::default_done_when,
    )
}

/// Opens Publications with a Routing that has no routers installed.
fn open(
    store: JsonPublicationStore,
    accounts: Accounts,
    events: Events,
) -> Result<Publications, StoreFailure> {
    open_routed(store, accounts, events, Routing::new())
}

#[derive(Clone)]
struct TestRouter {
    destinations: Arc<[RelayUrl]>,
}

impl Router for TestRouter {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(self.clone())
    }
}

impl RouterWork for TestRouter {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let destinations = self
            .destinations
            .iter()
            .map(|relay| Destination {
                relay: relay.clone(),
                filters: Vec::new(),
                covers: Default::default(),
            })
            .collect();
        RouterObservation {
            destinations,
            finished: false,
        }
    }
}

fn routing(destinations: impl IntoIterator<Item = RelayUrl>) -> Routing {
    let routing = Routing::new();
    routing.install(Routers::new().with(TestRouter {
        destinations: destinations.into_iter().collect::<Vec<_>>().into(),
    }));
    routing
}

#[test]
fn updating_one_record_does_not_rewrite_another_and_terminal_removes_only_its_file() {
    let directory = temp_path("per-record", "dir");
    let store = JsonPublicationStore::new(&directory);
    let event = EventBuilder::new(Kind::TextNote, "independent")
        .finalize(&Keys::generate())
        .unwrap();
    let record = |id| PublicationRecord {
        id,
        routing: true,
        stopped: false,
        event: event.clone(),
        progress: PublicationProgress::Accepting,
        destinations: BTreeSet::new(),
        answers: BTreeMap::new(),
    };
    let first = PublicationId::new();
    let second = PublicationId::new();
    store.save(record(first)).unwrap();
    store.save(record(second)).unwrap();
    let second_path = directory.join(format!("{second}.json"));
    let second_bytes = std::fs::read(&second_path).unwrap();

    let mut changed = record(first);
    changed.progress = PublicationProgress::Accepted;
    store.save(changed.clone()).unwrap();
    assert_eq!(std::fs::read(&second_path).unwrap(), second_bytes);
    assert_eq!(store.load().unwrap().len(), 2);

    changed.stopped = true;
    store.save(changed).unwrap();
    assert!(!directory.join(format!("{first}.json")).exists());
    assert_eq!(std::fs::read(&second_path).unwrap(), second_bytes);
    assert_eq!(store.load().unwrap(), vec![record(second)]);
    std::fs::remove_dir_all(directory).unwrap();
}

#[tokio::test]
async fn a_missing_directory_reads_as_empty_and_a_corrupt_record_fails() {
    let path = temp_path("corrupt", "dir");
    let store = JsonPublicationStore::new(&path);
    assert!(store.load().unwrap().is_empty());
    drop(open(store.clone(), Accounts::new(), event_owner()).unwrap());

    std::fs::create_dir(&path).unwrap();
    std::fs::write(
        path.join(format!("{}.json", fava_publications::PublicationId::new())),
        b"not json",
    )
    .unwrap();
    assert!(store.load().is_err());
    assert!(open(store, Accounts::new(), event_owner()).is_err());
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn committed_acceptance_reopens_with_the_same_publication_and_signed_bytes() {
    let path = temp_path("durable", "dir");
    let store = JsonPublicationStore::new(&path);
    let events = event_owner();
    let keys = Keys::generate();
    let event = EventBuilder::new(Kind::TextNote, "durable")
        .custom_created_at(Timestamp::from_secs(1))
        .finalize(&keys)
        .unwrap();
    let relay = RelayUrl::parse("wss://durable.example").unwrap();
    let publications = open(store, Accounts::new(), events).unwrap();
    let publication = publications
        .publish(event.clone(), fixed([relay.clone()]))
        .unwrap();
    let id = publication.id();
    drop(publication);
    drop(publications);

    let reopened = JsonPublicationStore::new(&path);
    let events = event_owner();
    let recovered = open(reopened, Accounts::new(), events).unwrap();
    let snapshot = recovered.current();
    let state = snapshot.publication(id).unwrap();
    assert_eq!(state.author(), event.pubkey);
    assert_eq!(state.event(), &event);
    assert!(!state.routing());
    assert_eq!(state.destinations().next(), Some(&relay));
    drop(recovered);
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn reopen_preserves_placeholder_event_and_later_signed_identity() {
    let path = temp_path("matrix", "dir");
    let keys = Keys::generate();
    let initial_path = path.clone();
    let initial_keys = keys.clone();
    let runtime = tokio::runtime::Handle::current();
    let (id, retained_before_restart) = std::thread::spawn(move || {
        let _entered = runtime.enter();
        let accounts = Accounts::new();
        accounts
            .add_signer(std::sync::Arc::new(LocalSigner::new(initial_keys.clone())))
            .unwrap();
        accounts.select_account(initial_keys.public_key()).unwrap();
        let owner = open(
            JsonPublicationStore::new(&initial_path),
            accounts,
            event_owner(),
        )
        .unwrap();
        let publication = owner
            .publish(
                EventBuilder::new(Kind::TextNote, "restart")
                    .tag(nostr::prelude::Tag::parse(["t", "durable"]).unwrap())
                    .custom_created_at(Timestamp::from_secs(7)),
                ResolvedScope::default(),
            )
            .unwrap();
        (
            publication.id(),
            publication.current().unwrap().event().clone(),
        )
    })
    .join()
    .unwrap();

    let accounts = Accounts::new();
    accounts.add_account(keys.public_key()).unwrap();
    accounts.select_account(keys.public_key()).unwrap();
    let events = event_owner();
    let owner = open(
        JsonPublicationStore::new(&path),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let waiting = owner.current().publication(id).unwrap().clone();
    assert_eq!(waiting.event(), &retained_before_restart);
    assert_eq!(waiting.event().sig, Signature::from_byte_array([0; 64]));
    assert!(
        waiting.error().is_none(),
        "the reopened publication waits for its signer"
    );
    let waiting_event = waiting.event().clone();
    let mut changes = owner.subscribe_changes();
    owner.advance_signing();
    accounts
        .add_signer(std::sync::Arc::new(LocalSigner::new(keys.clone())))
        .unwrap();
    let event_id = loop {
        let state = owner.current().publication(id).unwrap().clone();
        if state.event().sig != Signature::from_byte_array([0; 64]) {
            break state.event().id;
        }
        tokio::time::timeout(std::time::Duration::from_secs(2), changes.changed())
            .await
            .expect("Accounts signing did not reach Publications")
            .unwrap();
    };
    let signed_event = owner.current().publication(id).unwrap().event().clone();
    assert_eq!(signed_event.id, waiting_event.id);
    assert_eq!(signed_event.pubkey, waiting_event.pubkey);
    assert_eq!(signed_event.created_at, waiting_event.created_at);
    assert_eq!(signed_event.kind, waiting_event.kind);
    assert_eq!(signed_event.tags, waiting_event.tags);
    assert_eq!(signed_event.content, waiting_event.content);
    drop(owner);

    let final_owner = open(
        JsonPublicationStore::new(&path),
        Accounts::new(),
        event_owner(),
    )
    .unwrap();
    let recovered = final_owner.current().publication(id).unwrap().clone();
    assert_eq!(recovered.event().id, event_id);
    assert_eq!(recovered.event(), &signed_event);
    drop(final_owner);
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn signed_input_restarts_after_events_acceptance_without_an_account() {
    let path = temp_path("signed-overlap", "dir");
    let keys = Keys::generate();
    let event = EventBuilder::new(Kind::TextNote, "signed overlap")
        .custom_created_at(Timestamp::from_secs(1))
        .finalize(&keys)
        .unwrap();
    let events = event_owner();
    let owner = open(
        JsonPublicationStore::new(&path),
        Accounts::new(),
        events.clone(),
    )
    .unwrap();
    let publication = owner
        .publish(event.clone(), ResolvedScope::default())
        .unwrap();
    let id = publication.id();

    events
        .accept([event.clone()], Source::Local)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(publication.current().unwrap().event(), &event);
    drop(publication);
    drop(owner);

    let recovered = open(JsonPublicationStore::new(&path), Accounts::new(), events).unwrap();
    recovered.advance_signing();
    recovered.advance_event_acceptance();
    let snapshot = recovered.current();
    let state = snapshot.publication(id).unwrap();
    assert_eq!(state.author(), event.pubkey);
    assert_eq!(state.event(), &event);
    drop(recovered);
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn routed_destination_acquisition_reopens_without_router_metadata() {
    let path = temp_path("routed", "dir");
    let event = EventBuilder::new(Kind::TextNote, "routed")
        .custom_created_at(Timestamp::from_secs(1))
        .finalize(&Keys::generate())
        .unwrap();
    let relay = RelayUrl::parse("wss://later.example").unwrap();
    let store = JsonPublicationStore::new(&path);
    let owner = open_routed(
        store.clone(),
        Accounts::new(),
        event_owner(),
        routing([relay.clone()]),
    )
    .unwrap();
    let publication = owner.publish(event, ResolvedScope::default()).unwrap();
    let id = publication.id();
    owner.advance_event_acceptance();
    assert!(publication.current().unwrap().routing());
    assert!(!publication.current().unwrap().is_terminal());
    drop(publication);
    drop(owner);
    drop(store);

    let recovered = open(
        JsonPublicationStore::new(&path),
        Accounts::new(),
        event_owner(),
    )
    .unwrap();
    let snapshot = recovered.current();
    let state = snapshot.publication(id).unwrap();
    assert!(state.routing());
    let destination = state.destinations().next().unwrap();
    assert_eq!(destination, &relay);
    assert!(state.answers().next().is_none());
    assert!(!state.is_terminal());
    drop(recovered);
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn stopped_publication_is_removed_from_disk_immediately() {
    let path = temp_path("stopped", "dir");
    let relay = RelayUrl::parse("wss://stopped.example").unwrap();
    let event = EventBuilder::new(Kind::TextNote, "stopped")
        .finalize(&Keys::generate())
        .unwrap();
    let owner = open(
        JsonPublicationStore::new(&path),
        Accounts::new(),
        event_owner(),
    )
    .unwrap();
    let publication = owner
        .publish(event.clone(), fixed([relay.clone()]))
        .unwrap();
    let id = publication.id();
    owner.advance_event_acceptance();
    publication.stop().unwrap();
    assert!(publication.current().unwrap().is_terminal());
    assert!(!path.join(format!("{id}.json")).exists());
    drop(publication);
    owner.shutdown().await;
    drop(owner);

    let recovered = open(
        JsonPublicationStore::new(&path),
        Accounts::new(),
        event_owner(),
    )
    .unwrap();
    assert!(recovered.current().publication(id).is_none());
    recovered.shutdown().await;
    drop(recovered);
    std::fs::remove_dir_all(path).unwrap();
}

#[tokio::test]
async fn a_relay_refusal_is_observable_then_removed_from_disk() {
    let path = temp_path("refusal", "dir");
    let event = EventBuilder::new(Kind::TextNote, "spam")
        .finalize(&Keys::generate())
        .unwrap();
    let relay = RelayUrl::parse("wss://strict.example").unwrap();
    let (transport, mut control) = ChannelTransport::new();
    let events = event_owner();
    let relays = pool(transport, events.clone());
    let store = JsonPublicationStore::new(&path);
    let owner = Publications::new(
        store,
        Accounts::new(),
        events,
        relays.clone(),
        Routing::new(),
        fava_publications::default_done_when,
    )
    .unwrap();
    let publication = owner
        .publish(event.clone(), fixed([relay.clone()]))
        .unwrap();
    let id = publication.id();
    owner.advance_event_acceptance();

    let bound = std::time::Duration::from_secs(2);
    let mut connection = tokio::time::timeout(bound, control.connects.recv())
        .await
        .unwrap()
        .unwrap()
        .succeed();
    let write = tokio::time::timeout(bound, connection.writes.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        write.frame,
        OutboundFrame::Event {
            event: event.clone()
        }
    );
    write.complete();
    connection
        .incoming
        .send(Ok(InboundFrame::Ok {
            event_id: event.id,
            accepted: false,
            message: Some("blocked: spam".into()),
        }))
        .await
        .unwrap();
    let refused = Sent::Refused {
        message: "blocked: spam".into(),
    };
    let delivery = |owner: &Publications| {
        owner
            .current()
            .publication(id)
            .and_then(|publication| publication.answers().next())
            .map(|(_, answer)| answer.clone())
    };
    tokio::time::timeout(bound, async {
        while delivery(&owner).as_ref() != Some(&refused) {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the relay's refusal was not recorded");
    assert!(!path.join(format!("{id}.json")).exists());
    drop(publication);
    owner.shutdown().await;
    relays.shutdown().await;
    drop(owner);

    let recovered = open(
        JsonPublicationStore::new(&path),
        Accounts::new(),
        event_owner(),
    )
    .unwrap();
    assert!(recovered.current().publication(id).is_none());
    drop(recovered);
    std::fs::remove_dir_all(path).unwrap();
}
