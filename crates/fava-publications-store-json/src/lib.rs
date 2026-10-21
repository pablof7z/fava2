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
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    use fava_event_model::EventRecordCallback;
    use fava_event_model::{Event, EventRecord};
    use fava_publications::FavaPublications;
    use fava_scope::{ResolvedScope, Scope, Sources};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

    use super::JsonPublicationStore;

    fn discarded() -> EventRecordCallback {
        Arc::new(|_| {})
    }

    #[test]
    fn reloads_the_full_record_and_resolved_scope() {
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
        let event: Event = EventBuilder::new(Kind::TextNote, "offline")
            .custom_created_at(Timestamp::from_secs(7))
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let publications = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        publications.on_event(discarded());
        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();
        drop(publications);

        let reopened = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        reopened.on_event(discarded());
        let publication = reopened.publication(id).unwrap();
        assert_eq!(publication.scope, scope);
        assert_eq!(publication.event_record.relays().get(&relay), Some(&None));

        std::fs::remove_dir_all(directory).unwrap();
    }
}
