//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava_event_store::{AnyEventCache, EventStore};

use crate::{SqliteStoreBackend, SqliteStoreError};

/// Opens (creating when absent) the database at `path` as the event cache:
/// `EventStore::new(SqliteStoreBackend::open(path)?)`.
#[fava_uniffi::export(name = "sqliteEventStore")]
fn uniffi_sqlite_event_store(path: String) -> Result<Arc<dyn AnyEventCache>, SqliteStoreError> {
    let backend = SqliteStoreBackend::open(path)?;
    Ok(Arc::new(EventStore::new(backend)))
}
