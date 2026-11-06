//! JSON persistence for durable fava-publications intents.
#![doc = include_str!("../README.md")]

use std::fs;
use std::path::PathBuf;

use fava_publications::{PublicationId, PublicationRecord, PublicationStore, StoreFailure};

#[cfg(feature = "uniffi")]
mod uniffi;

/// Stores each publication at `<directory>/<publication-id>.json`.
#[derive(Clone, Debug)]
pub struct JsonPublicationStore {
    directory: PathBuf,
}

impl JsonPublicationStore {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    fn path(&self, id: PublicationId) -> PathBuf {
        self.directory.join(format!("{id}.json"))
    }
}

impl PublicationStore for JsonPublicationStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(StoreFailure::new(error.to_string())),
        };
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .map(|path| {
                let bytes = fs::read(path).map_err(|error| StoreFailure::new(error.to_string()))?;
                serde_json::from_slice(&bytes).map_err(|error| StoreFailure::new(error.to_string()))
            })
            .collect()
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        if publication.is_terminal() {
            return match fs::remove_file(self.path(publication.id)) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(StoreFailure::new(error.to_string())),
            };
        }
        fs::create_dir_all(&self.directory)
            .map_err(|error| StoreFailure::new(error.to_string()))?;
        let bytes = serde_json::to_vec(publication)
            .map_err(|error| StoreFailure::new(error.to_string()))?;
        fs::write(self.path(publication.id), bytes)
            .map_err(|error| StoreFailure::new(error.to_string()))
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use fava_event_builder::{Draft, EventBuilder};
    use fava_event_model::EventCallback;
    use fava_primitives::{Event, KIND_TEXT_NOTE, RelayUrl};
    use fava_publications::FavaPublications;
    use fava_scope::Scope;
    use fava_test_support::TestAccount;

    use super::JsonPublicationStore;

    fn discarded() -> EventCallback {
        Arc::new(|_| {})
    }

    /// Alice's scope, which signs the unsigned events these tests only store.
    fn alices_scope() -> Scope {
        Scope::default().with_session(TestAccount::new("alice").signer())
    }

    /// An event nobody has signed yet; these tests only store it.
    fn unsigned(content: &str) -> Event {
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content(content)
            .finalize(TestAccount::new("alice").public_key())
            .unwrap()
    }

    #[tokio::test]
    async fn reloads_the_full_record_and_connection_session() {
        let directory =
            std::env::temp_dir().join(format!("fava-publications-json-{}", std::process::id()));
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let alice = TestAccount::new("alice");
        let scope = Scope::default()
            .with_session(alice.signer())
            .with_on_relays([relay.clone()]);
        let event = alice.note("offline", 7).await;
        let publications = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        publications.on_event(discarded());
        let id = publications.publish(Arc::new(event), scope).unwrap();
        drop(publications);

        let reopened = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        reopened.on_event(discarded());
        let publication = reopened.publication(id).unwrap().snapshot().record.clone();
        assert_eq!(publication.session, Some(alice.public_key()));
        assert_eq!(publication.targets, BTreeSet::from([relay]));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_terminal_record_removes_its_file_and_an_unfinished_one_reloads() {
        use fava_publications::PublicationStore;

        let directory = std::env::temp_dir().join(format!(
            "fava-publications-json-terminal-{}",
            std::process::id()
        ));
        let store = JsonPublicationStore::new(&directory);
        // Input only: records built by `fava-publications`; the store is what is asserted.
        let input_directory = directory.with_extension("input");
        let publications =
            FavaPublications::open(JsonPublicationStore::new(&input_directory)).unwrap();
        let record_of = |id| {
            publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .clone()
        };
        let unfinished = publications
            .publish(Arc::new(unsigned("waiting")), alices_scope())
            .unwrap();
        let stopped = publications
            .publish(Arc::new(unsigned("stopped")), alices_scope())
            .unwrap();
        publications.stop(stopped).unwrap();
        let (unfinished, terminal) = (record_of(unfinished), record_of(stopped));

        store.save(&unfinished).unwrap();
        assert!(store.path(unfinished.id).exists());
        assert_eq!(store.load().unwrap(), vec![unfinished.clone()]);

        let mut was_unfinished = terminal.clone();
        was_unfinished.stopped = false;
        store.save(&was_unfinished).unwrap();
        assert!(store.path(terminal.id).exists());
        store.save(&terminal).unwrap();
        assert!(!store.path(terminal.id).exists());
        assert_eq!(store.load().unwrap(), vec![unfinished]);

        std::fs::remove_dir_all(directory).unwrap();
        std::fs::remove_dir_all(input_directory).unwrap();
    }
}
