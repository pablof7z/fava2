//! Shared fixtures for integration tests and examples.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_publications::{PublicationId, PublicationRecord, PublicationStore, StoreFailure};

/// Volatile publication-store fixture for tests and examples.
#[derive(Clone, Default)]
pub struct MemoryPublicationStore {
    records: Arc<Mutex<BTreeMap<PublicationId, PublicationRecord>>>,
}

impl MemoryPublicationStore {
    /// Creates an empty test store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl PublicationStore for MemoryPublicationStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self
            .records
            .lock()
            .expect("memory publication store poisoned")
            .values()
            .cloned()
            .collect())
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        let mut records = self
            .records
            .lock()
            .expect("memory publication store poisoned");
        records.insert(publication.id, publication.clone());
        Ok(())
    }
}
