//! Shared fixtures for integration tests and examples.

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

    fn save(&self, publication: PublicationRecord) -> Result<(), StoreFailure> {
        let mut records = self
            .records
            .lock()
            .expect("memory publication store poisoned");
        if publication.is_terminal() {
            records.remove(&publication.id);
        } else {
            records.insert(publication.id, publication);
        }
        Ok(())
    }
}
