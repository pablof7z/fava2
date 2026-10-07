//! Typed publication persistence. Adapters own encoding and retention.

use std::fmt;

use crate::PublicationRecord;

/// An opaque diagnostic reported by a publication store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFailure(String);

impl StoreFailure {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for StoreFailure {}

/// Stores one publication's domain facts. Encoding and retention are adapter concerns.
///
/// Calls are synchronous and serialized with Publications' transitions. A store
/// must not synchronously reenter that owner or invoke its observers here.
pub trait PublicationStore: Send + Sync + 'static {
    /// Loads records to resume at startup.
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;

    /// Saves the changed publication, including its terminal state. The adapter
    /// decides whether to retain or delete it. Admission reports a failure;
    /// later transitions carry on from memory if a write fails.
    fn save(&self, publication: PublicationRecord) -> Result<(), StoreFailure>;
}
