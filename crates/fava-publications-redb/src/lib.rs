//! redb implementation of the Publications storage contract.
#![doc = include_str!("../README.md")]

use std::path::Path;
use std::sync::Arc;

use fava_publications::{
    PublicationStoreState, StoreFailure, UnpublishedQueueStore, decode_store_state,
    encode_store_state,
};
use redb::{Database, Durability, ReadableDatabase, TableDefinition};

/// redb table containing the complete durable Publications level.
const STATE: TableDefinition<&str, &[u8]> = TableDefinition::new("publication-state");
/// Key of the current Publications level in [`STATE`].
const KEY: &str = "current";

/// Durable redb implementation of the Publications storage contract.
#[derive(Clone)]
pub struct RedbPublicationStore {
    database: Arc<Database>,
}

impl RedbPublicationStore {
    /// Creates an initialized durable Publications store at `path`.
    ///
    /// # Arguments
    ///
    /// * `path` - database file to create
    pub fn create(path: impl AsRef<Path>) -> Result<Self, StoreFailure> {
        let database = Database::create(path).map_err(error)?;
        let store = Self {
            database: Arc::new(database),
        };
        store.create_table()?;
        Ok(store)
    }

    /// Opens an existing initialized durable Publications store.
    ///
    /// # Arguments
    ///
    /// * `path` - database file previously created by [`Self::create`]
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreFailure> {
        let database = Database::open(path).map_err(error)?;
        let store = Self {
            database: Arc::new(database),
        };
        store.require_table()?;
        Ok(store)
    }

    fn create_table(&self) -> Result<(), StoreFailure> {
        let mut write = self.database.begin_write().map_err(error)?;
        write.set_durability(Durability::Immediate).map_err(error)?;
        {
            let _ = write.open_table(STATE).map_err(error)?;
        }
        write.commit().map_err(error)
    }

    fn require_table(&self) -> Result<(), StoreFailure> {
        let read = self.database.begin_read().map_err(error)?;
        let _ = read.open_table(STATE).map_err(error)?;
        Ok(())
    }
}

impl UnpublishedQueueStore for RedbPublicationStore {
    /// Reads the complete durable Publications level.
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        let read = self.database.begin_read().map_err(error)?;
        let table = read.open_table(STATE).map_err(error)?;
        match table.get(KEY).map_err(error)? {
            Some(value) => decode_store_state(value.value()),
            None => Ok(PublicationStoreState::default()),
        }
    }

    /// Commits one complete Publications level with immediate redb durability.
    ///
    /// # Arguments
    ///
    /// * `next` - complete replacement level chosen by Publications
    fn commit(&self, next: PublicationStoreState) -> Result<(), StoreFailure> {
        let bytes = encode_store_state(&next)?;
        let mut write = self.database.begin_write().map_err(error)?;
        write.set_durability(Durability::Immediate).map_err(error)?;
        let mut table = write.open_table(STATE).map_err(error)?;
        table.insert(KEY, bytes.as_slice()).map_err(error)?;
        drop(table);
        write.commit().map_err(error)
    }
}

fn error(error: impl std::fmt::Display) -> StoreFailure {
    StoreFailure::new(format!("redb publication store: {error}"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use fava_accounts::Accounts;
    use fava_event_model::SystemClock;
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events::{Events, Source};
    use fava_publications::{Publications, PublishOptions, StoreFailure};
    use fava_relay::{
        InboundFrame, OutboundFrame, Relay, Sent, channel_transport::ChannelTransport,
    };
    use fava_relay_pools::RelayPool;
    use fava_routing::{Destination, RouteRequest, Router, RouterWork, Routers, Routing};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Signature, Timestamp};

    use redb::Database;

    use super::RedbPublicationStore;

    static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

    fn fixed(relays: impl IntoIterator<Item = RelayUrl>) -> PublishOptions {
        PublishOptions {
            on_relays: relays.into_iter().collect(),
            routing: false,
            ..PublishOptions::default()
        }
    }

    fn event_owner() -> Events {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-redb-events-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap())
    }

    fn pool(transport: Arc<ChannelTransport>, events: Events) -> RelayPool {
        RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()))
    }

    fn open_routed(
        store: RedbPublicationStore,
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
        store: RedbPublicationStore,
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
        fn routes(&self, _: &[Destination]) -> Vec<Destination> {
            self.destinations
                .iter()
                .map(|relay| Destination {
                    relay: relay.clone(),
                    filters: Vec::new(),
                    covers: Default::default(),
                })
                .collect()
        }

        /// Still looking, so the destination set stays open.
        fn finished(&self) -> bool {
            false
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
    fn opening_an_uninitialized_database_never_creates_a_table() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-uninitialized-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        drop(Database::create(&path).unwrap());

        assert!(RedbPublicationStore::open(&path).is_err());
        assert!(RedbPublicationStore::open(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn committed_acceptance_reopens_with_the_same_publication_and_signed_bytes() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = RedbPublicationStore::create(&path).unwrap();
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

        let reopened = RedbPublicationStore::open(&path).unwrap();
        let events = event_owner();
        let recovered = open(reopened, Accounts::new(), events).unwrap();
        let snapshot = recovered.current();
        let state = snapshot.publication(id).unwrap();
        assert_eq!(state.author(), event.pubkey);
        assert_eq!(state.event(), &event);
        assert!(!state.routing());
        assert_eq!(state.destinations().next(), Some(&relay));
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn reopen_preserves_placeholder_event_and_later_signed_identity() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-matrix-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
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
                RedbPublicationStore::create(&initial_path).unwrap(),
                accounts,
                event_owner(),
            )
            .unwrap();
            let publication = owner
                .publish(
                    EventBuilder::new(Kind::TextNote, "restart")
                        .tag(nostr::prelude::Tag::parse(["t", "durable"]).unwrap())
                        .custom_created_at(Timestamp::from_secs(7)),
                    PublishOptions::default(),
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
            RedbPublicationStore::open(&path).unwrap(),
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
            RedbPublicationStore::open(&path).unwrap(),
            Accounts::new(),
            event_owner(),
        )
        .unwrap();
        let recovered = final_owner.current().publication(id).unwrap().clone();
        assert_eq!(recovered.event().id, event_id);
        assert_eq!(recovered.event(), &signed_event);
        drop(final_owner);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn signed_input_restarts_after_events_acceptance_without_an_account() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-signed-overlap-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "signed overlap")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        let events = event_owner();
        let owner = open(
            RedbPublicationStore::create(&path).unwrap(),
            Accounts::new(),
            events.clone(),
        )
        .unwrap();
        let publication = owner
            .publish(event.clone(), PublishOptions::default())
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

        let recovered = open(
            RedbPublicationStore::open(&path).unwrap(),
            Accounts::new(),
            events,
        )
        .unwrap();
        recovered.advance_signing();
        recovered.advance_event_acceptance();
        let snapshot = recovered.current();
        let state = snapshot.publication(id).unwrap();
        assert_eq!(state.author(), event.pubkey);
        assert_eq!(state.event(), &event);
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn routed_destination_acquisition_reopens_without_router_metadata() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-routed-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let event = EventBuilder::new(Kind::TextNote, "routed")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap();
        let relay = RelayUrl::parse("wss://later.example").unwrap();
        let store = RedbPublicationStore::create(&path).unwrap();
        let owner = open_routed(
            store.clone(),
            Accounts::new(),
            event_owner(),
            routing([relay.clone()]),
        )
        .unwrap();
        let publication = owner.publish(event, PublishOptions::default()).unwrap();
        let id = publication.id();
        owner.advance_event_acceptance();
        assert!(publication.current().unwrap().routing());
        assert!(!publication.current().unwrap().is_terminal());
        drop(publication);
        drop(owner);
        drop(store);

        let recovered = open(
            RedbPublicationStore::open(&path).unwrap(),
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
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn stopped_publication_reopens_terminal_with_its_event_and_destinations() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-stopped-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let relay = RelayUrl::parse("wss://stopped.example").unwrap();
        let event = EventBuilder::new(Kind::TextNote, "stopped and retained")
            .finalize(&Keys::generate())
            .unwrap();
        let owner = open(
            RedbPublicationStore::create(&path).unwrap(),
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
        drop(publication);
        owner.shutdown().await;
        drop(owner);

        let recovered = open(
            RedbPublicationStore::open(&path).unwrap(),
            Accounts::new(),
            event_owner(),
        )
        .unwrap();
        let snapshot = recovered.current();
        let state = snapshot.publication(id).unwrap();
        assert!(state.is_terminal());
        assert!(!state.published());
        assert_eq!(state.event(), &event);
        assert_eq!(state.destinations().collect::<Vec<_>>(), vec![&relay]);
        assert!(state.answers().next().is_none());
        drop(snapshot);
        recovered.shutdown().await;
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn a_relay_refusal_and_its_message_survive_a_reopen() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-refusal-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let event = EventBuilder::new(Kind::TextNote, "spam")
            .finalize(&Keys::generate())
            .unwrap();
        let relay = RelayUrl::parse("wss://strict.example").unwrap();
        let (transport, mut control) = ChannelTransport::new();
        let events = event_owner();
        let relays = pool(transport, events.clone());
        let store = RedbPublicationStore::create(&path).unwrap();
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
        drop(publication);
        owner.shutdown().await;
        relays.shutdown().await;
        drop(owner);

        let recovered = open(
            RedbPublicationStore::open(&path).unwrap(),
            Accounts::new(),
            event_owner(),
        )
        .unwrap();
        assert_eq!(delivery(&recovered), Some(refused));
        let snapshot = recovered.current();
        let state = snapshot.publication(id).unwrap();
        assert!(!state.routing());
        assert_eq!(state.destinations().collect::<Vec<_>>(), vec![&relay]);
        assert!(state.is_terminal());
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }
}
