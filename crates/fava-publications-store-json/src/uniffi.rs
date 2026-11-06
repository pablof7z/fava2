//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava_publications::AnyPublicationStore;

use crate::JsonPublicationStore;

impl AnyPublicationStore for JsonPublicationStore {}

/// A store that keeps each publication in a file of `directory`, which it creates when it first
/// saves: `JsonPublicationStore::new(directory)`.
#[fava_uniffi::export(name = "jsonPublicationStore")]
fn uniffi_json_publication_store(directory: String) -> Arc<dyn AnyPublicationStore> {
    Arc::new(JsonPublicationStore::new(directory))
}
