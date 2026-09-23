//! redb implementation of the Publications storage contract.

use std::path::Path;
use std::sync::Arc;

use fava_publications::{
    PublicationStore, PublicationStoreState, StoreCommit, StoreFailure, decode_store_state,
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

impl PublicationStore for RedbPublicationStore {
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
    fn commit(&self, next: PublicationStoreState) -> StoreCommit {
        let bytes = match encode_store_state(&next) {
            Ok(bytes) => bytes,
            Err(error) => return StoreCommit::Indeterminate(error),
        };
        let mut write = match self.database.begin_write() {
            Ok(write) => write,
            Err(cause) => return StoreCommit::Indeterminate(error(cause)),
        };
        if let Err(cause) = write.set_durability(Durability::Immediate) {
            return StoreCommit::Indeterminate(error(cause));
        }
        let result = (|| -> Result<(), StoreFailure> {
            let mut table = write.open_table(STATE).map_err(error)?;
            table.insert(KEY, bytes.as_slice()).map_err(error)?;
            drop(table);
            write.commit().map_err(error)
        })();
        match result {
            Ok(()) => StoreCommit::Committed,
            // redb does not promise rollback plus continued transaction usability
            // for a failed commit, so this must never be reported as Aborted.
            Err(error) => StoreCommit::Indeterminate(error),
        }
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
    use fava_publications::{Publications, PublishOptions};
    use fava_relay::{
        InboundFrame, OutboundFrame, Relay, Sent, channel_transport::ChannelTransport,
    };
    use fava_relay_pools::RelayPool;
    use fava_routing::{Destination, RouteRequest, Router, RouterWork, Routers, Routing};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Signature, Timestamp};

    use redb::{Database, ReadableDatabase};

    use super::{KEY, RedbPublicationStore, STATE};

    static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

    fn pre_one_event_level_state() -> Vec<u8> {
        let encoded: Vec<_> = include_bytes!("../tests/fixtures/pre_one_event_level_state.hex")
            .iter()
            .copied()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        assert_eq!(
            encoded.len() % 2,
            0,
            "legacy fixture must contain byte pairs"
        );
        encoded
            .chunks_exact(2)
            .map(|pair| {
                let pair = std::str::from_utf8(pair).unwrap();
                u8::from_str_radix(pair, 16).unwrap()
            })
            .collect()
    }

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
    }

    fn routing(destinations: impl IntoIterator<Item = RelayUrl>) -> Routing {
        let routing = Routing::new();
        routing
            .install(Routers::new().with(TestRouter {
                destinations: destinations.into_iter().collect::<Vec<_>>().into(),
            }))
            .unwrap();
        routing
    }

    fn raw_state(store: &RedbPublicationStore) -> Vec<u8> {
        let read = store.database.begin_read().unwrap();
        let table = read.open_table(STATE).unwrap();
        table.get(KEY).unwrap().unwrap().value().to_vec()
    }

    fn replace_raw_state(store: &RedbPublicationStore, bytes: &[u8]) {
        let write = store.database.begin_write().unwrap();
        {
            let mut table = write.open_table(STATE).unwrap();
            table.insert(KEY, bytes).unwrap();
        }
        write.commit().unwrap();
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

    #[test]
    fn committed_acceptance_reopens_with_the_same_publication_and_signed_bytes() {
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
        let publications = Publications::new(store, Accounts::new(), events).unwrap();
        let publication = publications
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap();
        let id = publication.id();
        drop(publication);
        drop(publications);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        let events = event_owner();
        let recovered = Publications::new(reopened, Accounts::new(), events).unwrap();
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
        let (id, retained_before_restart) = std::thread::spawn(move || {
            let accounts = Accounts::new();
            accounts
                .add_signer(std::sync::Arc::new(LocalSigner::new(initial_keys.clone())))
                .unwrap();
            accounts.select_account(initial_keys.public_key()).unwrap();
            let owner = Publications::new(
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
        let owner = Publications::new(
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
            .replace_signer(std::sync::Arc::new(LocalSigner::new(keys.clone())))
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

        let final_owner = Publications::new(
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

    #[test]
    fn signed_input_restarts_after_events_acceptance_without_an_account() {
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
        let owner = Publications::new(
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

        let recovered = Publications::new(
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

    #[test]
    fn routed_destination_acquisition_reopens_without_router_metadata() {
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
        let owner = Publications::new(store.clone(), Accounts::new(), event_owner()).unwrap();
        owner.install_routing(routing([relay.clone()]));
        let publication = owner.publish(event, PublishOptions::default()).unwrap();
        let id = publication.id();
        owner.advance_event_acceptance();
        assert!(publication.current().unwrap().routing());
        assert!(!publication.current().unwrap().is_terminal());
        let raw = String::from_utf8(raw_state(&store)).unwrap();
        assert!(
            !raw.contains("\"reasons\""),
            "new records must not persist router-policy metadata"
        );
        drop(publication);
        drop(owner);
        drop(store);

        let recovered = Publications::new(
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

    #[test]
    fn previous_delivery_layout_is_refused_without_modification() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-previous-layout-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = RedbPublicationStore::create(&path).unwrap();
        let owner = Publications::new(store.clone(), Accounts::new(), event_owner()).unwrap();
        owner
            .publish(
                EventBuilder::new(Kind::TextNote, "previous layout")
                    .finalize(&Keys::generate())
                    .unwrap(),
                PublishOptions::default(),
            )
            .unwrap();
        drop(owner);
        let current = String::from_utf8(raw_state(&store)).unwrap();
        let previous = current.replacen("\"answers\":[]", "\"deliveries\":[]", 1);
        replace_raw_state(&store, previous.as_bytes());
        let before = raw_state(&store);
        drop(store);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        assert!(Publications::new(reopened.clone(), Accounts::new(), event_owner()).is_err());
        assert_eq!(raw_state(&reopened), before);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn reason_bearing_destination_layout_is_refused_without_modification() {
        // Old layout: a destination was `{"relay": "...", "reasons": [..]}`, not a URL string.
        let path = std::env::temp_dir().join(format!(
            "fava-publications-reason-bearing-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let relay = RelayUrl::parse("wss://reason-bearing.example").unwrap();
        let store = RedbPublicationStore::create(&path).unwrap();
        let owner = Publications::new(store.clone(), Accounts::new(), event_owner()).unwrap();
        owner.install_routing(routing([relay.clone()]));
        owner
            .publish(
                EventBuilder::new(Kind::TextNote, "reason-bearing layout")
                    .finalize(&Keys::generate())
                    .unwrap(),
                PublishOptions::default(),
            )
            .unwrap();
        owner.advance_event_acceptance();
        drop(owner);
        let current = String::from_utf8(raw_state(&store)).unwrap();
        let previous = current.replacen(
            &format!("\"destinations\":[\"{relay}\"]"),
            &format!("\"destinations\":[{{\"relay\":\"{relay}\",\"reasons\":[1]}}]"),
            1,
        );
        assert_ne!(
            previous, current,
            "fixture setup must actually contain the routed destination"
        );
        replace_raw_state(&store, previous.as_bytes());
        let before = raw_state(&store);
        drop(store);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        assert!(Publications::new(reopened.clone(), Accounts::new(), event_owner()).is_err());
        assert_eq!(raw_state(&reopened), before);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn pre_one_event_level_layout_is_refused_without_modification() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-pre-one-event-level-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = RedbPublicationStore::create(&path).unwrap();
        let legacy_state = pre_one_event_level_state();
        replace_raw_state(&store, &legacy_state);
        let before = raw_state(&store);
        assert_eq!(before, legacy_state);
        drop(store);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        assert!(Publications::new(reopened.clone(), Accounts::new(), event_owner()).is_err());
        assert_eq!(raw_state(&reopened), before);
        drop(reopened);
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
        let owner = Publications::new(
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

        let recovered = Publications::new(
            RedbPublicationStore::open(&path).unwrap(),
            Accounts::new(),
            event_owner(),
        )
        .unwrap();
        let snapshot = recovered.current();
        let state = snapshot.publication(id).unwrap();
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
        assert_eq!(state.event(), &event);
        assert_eq!(state.destinations().collect::<Vec<_>>(), vec![&relay]);
        assert!(state.answers().next().is_none());
        drop(snapshot);
        recovered.shutdown().await;
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn layout_without_stopped_fact_is_refused_without_modification() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-pre-stop-layout-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = RedbPublicationStore::create(&path).unwrap();
        let owner = Publications::new(store.clone(), Accounts::new(), event_owner()).unwrap();
        owner
            .publish(
                EventBuilder::new(Kind::TextNote, "pre-stop layout")
                    .finalize(&Keys::generate())
                    .unwrap(),
                PublishOptions::default(),
            )
            .unwrap();
        drop(owner);
        let current = String::from_utf8(raw_state(&store)).unwrap();
        let previous = current.replacen("\"stopped\":false,", "", 1);
        assert_ne!(previous, current);
        replace_raw_state(&store, previous.as_bytes());
        let before = raw_state(&store);
        drop(store);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        assert!(Publications::new(reopened.clone(), Accounts::new(), event_owner()).is_err());
        assert_eq!(raw_state(&reopened), before);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn previous_relay_selection_layout_is_refused_without_modification() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-previous-relay-selection-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = RedbPublicationStore::create(&path).unwrap();
        let owner = Publications::new(store.clone(), Accounts::new(), event_owner()).unwrap();
        let relay = RelayUrl::parse("wss://old-layout.example").unwrap();
        owner
            .publish(
                EventBuilder::new(Kind::TextNote, "previous relay selection")
                    .finalize(&Keys::generate())
                    .unwrap(),
                fixed([relay]),
            )
            .unwrap();
        drop(owner);
        let current = String::from_utf8(raw_state(&store)).unwrap();
        let old_field = "write_relays";
        let previous = current.replacen(
            "\"routing\":false",
            &format!("\"{old_field}\":{{\"To\":[]}}"),
            1,
        );
        replace_raw_state(&store, previous.as_bytes());
        let before = raw_state(&store);
        drop(store);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        assert!(Publications::new(reopened.clone(), Accounts::new(), event_owner()).is_err());
        assert_eq!(raw_state(&reopened), before);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn unrouted_empty_persisted_publication_is_refused_without_modification() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-pathless-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = RedbPublicationStore::create(&path).unwrap();
        let owner = Publications::new(store.clone(), Accounts::new(), event_owner()).unwrap();
        let relay = RelayUrl::parse("wss://path.example").unwrap();
        owner
            .publish(
                EventBuilder::new(Kind::TextNote, "path-less persisted state")
                    .finalize(&Keys::generate())
                    .unwrap(),
                fixed([relay.clone()]),
            )
            .unwrap();
        drop(owner);

        let current = String::from_utf8(raw_state(&store)).unwrap();
        let destination = format!("\"destinations\":[\"{relay}\"]");
        let pathless = current.replacen(&destination, "\"destinations\":[]", 1);
        assert_ne!(pathless, current);
        assert!(pathless.contains("\"routing\":false"));
        replace_raw_state(&store, pathless.as_bytes());
        let before = raw_state(&store);
        drop(store);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        let error = match Publications::new(reopened.clone(), Accounts::new(), event_owner()) {
            Ok(_) => panic!("path-less persisted publication was loaded"),
            Err(error) => error,
        };
        assert_eq!(
            error.to_string(),
            "persisted publication has no delivery path"
        );
        assert_eq!(raw_state(&reopened), before);
        drop(reopened);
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
        let owner = Publications::new(
            RedbPublicationStore::create(&path).unwrap(),
            Accounts::new(),
            event_owner(),
        )
        .unwrap();
        let (transport, mut control) = ChannelTransport::new();
        let events = event_owner();
        let relays = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        owner.install_relays(relays.clone());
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
        let delivery = |owner: &Publications<RedbPublicationStore>| {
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

        let recovered = Publications::new(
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
