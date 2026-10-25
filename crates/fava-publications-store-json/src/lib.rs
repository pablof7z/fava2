//! JSON persistence for durable fava-publications intents.
#![doc = include_str!("../README.md")]

use std::fs;
use std::path::PathBuf;

use fava_publications::{PublicationId, PublicationRecord, PublicationStore, StoreFailure};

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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use fava_event_model::EventCallback;
    use fava_primitives::{Event, EventBuilder};
    use fava_publications::FavaPublications;
    use fava_scope::{ResolvedScope, Scope, Sources};
    use fava_test_support::TestAccount;
    use nostr::prelude::{Kind, RelayUrl};

    use super::JsonPublicationStore;

    fn discarded() -> EventCallback {
        Arc::new(|_| {})
    }

    /// An event nobody has signed yet; these tests only store it.
    fn unsigned(content: &str) -> Event {
        EventBuilder::new(Kind::TextNote, content).finalize(TestAccount::new("alice").public_key())
    }

    #[tokio::test]
    async fn reloads_the_full_record_and_resolved_scope() {
        let directory =
            std::env::temp_dir().join(format!("fava-publications-json-{}", std::process::id()));
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        });
        let event = TestAccount::new("alice").note("offline", 7).await;
        let publications = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        publications.on_event(discarded());
        let id = publications
            .publish(Arc::new(event), scope.clone())
            .unwrap();
        drop(publications);

        let reopened = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        reopened.on_event(discarded());
        let publication = reopened.publication(id).unwrap().snapshot().record.clone();
        assert_eq!(publication.scope, scope);
        assert_eq!(publication.targets, BTreeSet::from([relay]));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn terminal_receipts_stay_in_memory_while_only_unfinished_intents_reopen() {
        use fava_publications::PublicationStore;

        let directory = std::env::temp_dir().join(format!(
            "fava-publications-json-terminal-{}",
            std::process::id()
        ));
        let store = JsonPublicationStore::new(&directory);
        let publications = FavaPublications::open(store.clone()).unwrap();
        let record = |content| Arc::new(unsigned(content));
        let unfinished = publications
            .publish(record("waiting"), Default::default())
            .unwrap();
        let stopped = publications
            .publish(record("stopped"), Default::default())
            .unwrap();
        assert!(store.path(stopped).exists());

        publications.stop(stopped).unwrap();
        let receipt = publications
            .publication(stopped)
            .unwrap()
            .snapshot()
            .record
            .clone();
        assert!(receipt.is_terminal());
        assert!(!store.path(stopped).exists());
        store.save(&receipt).unwrap();
        assert!(store.path(unfinished).exists());
        drop(publications);

        let reopened = FavaPublications::open(store).unwrap();
        assert!(reopened.publication(stopped).is_none());
        assert!(reopened.publication(unfinished).is_some());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn every_destination_answer_ends_retention_even_when_refused() {
        use fava_publications::{PublicationStore, RelayAnswer};
        use fava_scope::Update;

        let directory = std::env::temp_dir().join(format!(
            "fava-publications-json-answered-{}",
            std::process::id()
        ));
        let store = JsonPublicationStore::new(&directory);
        let publications = FavaPublications::open(store.clone()).unwrap();
        let relays: Vec<_> = ["wss://first.example", "wss://second.example"]
            .into_iter()
            .map(|url| RelayUrl::parse(url).unwrap())
            .collect();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.iter().cloned().collect())),
                ..Default::default()
            },
            ..Default::default()
        });
        let event = TestAccount::new("alice").note("delivery", 1).await;
        let id = publications.publish(Arc::new(event), scope).unwrap();

        for (index, relay) in relays.into_iter().enumerate() {
            publications
                .answer(
                    id,
                    relay,
                    RelayAnswer::Refused {
                        message: "no".into(),
                    },
                )
                .unwrap();
            let receipt = publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .clone();
            assert_eq!(receipt.is_terminal(), index == 1);
            assert_eq!(store.path(id).exists(), index == 0);
        }
        assert!(store.load().unwrap().is_empty());
        assert_eq!(
            publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .answers
                .len(),
            2
        );
        std::fs::remove_dir_all(directory).unwrap();
    }
}
