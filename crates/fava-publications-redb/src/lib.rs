//! redb implementation of the Publications storage contract.

use std::path::Path;
use std::sync::Arc;

use fava_publications::{
    PublicationStore, PublicationStoreState, StoreCommit, StoreFailure, decode_store_state,
    encode_store_state,
};
use redb::{Database, Durability, ReadableDatabase, TableDefinition};

const STATE: TableDefinition<&str, &[u8]> = TableDefinition::new("publication-state");
const KEY: &str = "current";

#[derive(Clone)]
pub struct RedbPublicationStore {
    database: Arc<Database>,
}

impl RedbPublicationStore {
    pub fn create(path: impl AsRef<Path>) -> Result<Self, StoreFailure> {
        let database = Database::create(path).map_err(error)?;
        let store = Self {
            database: Arc::new(database),
        };
        store.ensure_table()?;
        Ok(store)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreFailure> {
        let database = Database::open(path).map_err(error)?;
        let store = Self {
            database: Arc::new(database),
        };
        store.ensure_table()?;
        Ok(store)
    }

    fn ensure_table(&self) -> Result<(), StoreFailure> {
        let mut write = self.database.begin_write().map_err(error)?;
        write.set_durability(Durability::Immediate).map_err(error)?;
        {
            let _ = write.open_table(STATE).map_err(error)?;
        }
        write.commit().map_err(error)
    }
}

impl PublicationStore for RedbPublicationStore {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        let read = self.database.begin_read().map_err(error)?;
        let table = read.open_table(STATE).map_err(error)?;
        match table.get(KEY).map_err(error)? {
            Some(value) => decode_store_state(value.value()),
            None => Ok(PublicationStoreState::default()),
        }
    }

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
    use std::time::{SystemTime, UNIX_EPOCH};

    use fava_accounts::Accounts;
    use fava_event_store_memory::MemoryEventStore;
    use fava_events::{Events, RelayUrl};
    use fava_publications::{DestinationReason, PublicationInput, Publications, WriteRelays};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};

    use super::RedbPublicationStore;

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
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "durable")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        let publications = Publications::new(store, Accounts::new(), events).unwrap();
        let publication = publications
            .publish(PublicationInput::signed(event.clone(), WriteRelays::to([])))
            .unwrap();
        let id = publication.id();
        drop(publication);
        drop(publications);

        let reopened = RedbPublicationStore::open(&path).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let recovered = Publications::new(reopened, Accounts::new(), events).unwrap();
        let snapshot = recovered.current();
        let state = snapshot.publication(id).unwrap();
        assert_eq!(state.author(), event.pubkey);
        assert_eq!(state.materialization().event_id(), Some(event.id));
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn reopen_matrix_preserves_unsigned_progress_and_signed_identity_at_each_boundary() {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-matrix-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let keys = Keys::generate();
        let accounts = Accounts::new();
        accounts
            .add_signer(std::sync::Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let owner = Publications::new(
            RedbPublicationStore::create(&path).unwrap(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let publication = owner
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "restart"),
                WriteRelays::to([]),
            ))
            .unwrap();
        let id = publication.id();
        drop(publication);
        drop(owner);

        let owner = Publications::new(
            RedbPublicationStore::open(&path).unwrap(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        assert!(matches!(
            owner.current().publication(id).unwrap().materialization(),
            fava_publications::MaterializationState::WaitingForSigner
        ));
        owner.advance_signing();
        owner.advance_signing();
        let event_id = owner
            .current()
            .publication(id)
            .unwrap()
            .materialization()
            .event_id()
            .unwrap();
        let candidate = match owner.current().publication(id).unwrap().materialization() {
            fava_publications::MaterializationState::AwaitingEventAcceptance { event } => {
                event.clone()
            }
            _ => panic!("signed candidate must await Events acceptance"),
        };

        // Fourth crash point: Events commits, but Publications has not yet
        // retired its pending projection.  Recovery replays acceptance only
        // from the durable AwaitingEventAcceptance state.
        events.accept(candidate, None).unwrap();
        assert!(
            owner
                .current()
                .publication(id)
                .unwrap()
                .pending_projection()
        );
        drop(owner);

        let owner = Publications::new(RedbPublicationStore::open(&path).unwrap(), accounts, events)
            .unwrap();
        assert_eq!(
            owner
                .current()
                .publication(id)
                .unwrap()
                .materialization()
                .event_id(),
            Some(event_id)
        );
        owner.advance_event_acceptance();
        assert!(
            !owner
                .current()
                .publication(id)
                .unwrap()
                .pending_projection()
        );
        assert_eq!(
            owner
                .current()
                .publication(id)
                .unwrap()
                .materialization()
                .event_id(),
            Some(event_id)
        );
        drop(owner);

        let final_owner = Publications::new(
            RedbPublicationStore::open(&path).unwrap(),
            Accounts::new(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        assert!(
            matches!(final_owner.current().publication(id).unwrap().materialization(), fava_publications::MaterializationState::Accepted { event_id: accepted } if *accepted == event_id)
        );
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
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let owner = Publications::new(
            RedbPublicationStore::create(&path).unwrap(),
            Accounts::new(),
            events.clone(),
        )
        .unwrap();
        let publication = owner
            .publish(PublicationInput::signed(event.clone(), WriteRelays::to([])))
            .unwrap();
        let id = publication.id();

        events.accept(event.clone(), None).unwrap();
        assert!(publication.current().unwrap().pending_projection());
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
        assert_eq!(state.materialization().event_id(), Some(event.id));
        assert!(!state.pending_projection());
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn routed_destination_acquisition_reopens_with_its_routed_reason() {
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
        let owner = Publications::new(
            RedbPublicationStore::create(&path).unwrap(),
            Accounts::new(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let publication = owner
            .publish(PublicationInput::signed(event, WriteRelays::Routed))
            .unwrap();
        let id = publication.id();
        owner.advance_event_acceptance();
        owner.acquire_routed_destination(id, relay.clone()).unwrap();
        assert!(!publication.current().unwrap().is_terminal());
        drop(publication);
        drop(owner);

        let recovered = Publications::new(
            RedbPublicationStore::open(&path).unwrap(),
            Accounts::new(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let snapshot = recovered.current();
        let delivery = snapshot
            .publication(id)
            .unwrap()
            .deliveries()
            .next()
            .unwrap();
        assert_eq!(delivery.relay(), &relay);
        assert_eq!(delivery.reason(), DestinationReason::Routed);
        assert!(!snapshot.publication(id).unwrap().is_terminal());
        drop(recovered);
        std::fs::remove_file(path).unwrap();
    }
}
