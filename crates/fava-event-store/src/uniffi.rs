//! The Swift projection of this crate, compiled with the `uniffi` feature.

use crate::{EventCache, EventStore, StoreBackend};

/// An event cache Swift can hold: a Rust cache that its crate hands out as an
/// `Arc<dyn AnyEventCache>`.
///
/// A cache crate implements it with an empty `impl AnyEventCache for MyCache {}`; the cache behind
/// it is the one `EventCache` implementation, and Swift calls nothing on it.
#[uniffi::export]
pub trait AnyEventCache: EventCache {}

// `EventStore<B>` is the cache of every backend, so a backend crate hands out
// `Arc::new(EventStore::new(backend))` and implements nothing.
impl<B: StoreBackend + Clone + Send + Sync + 'static> AnyEventCache for EventStore<B> {}
