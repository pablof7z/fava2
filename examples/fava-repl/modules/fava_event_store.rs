//! `fava_event_store`: `EventStore`, over a backend of `fava_event_store_memory` or
//! `fava_event_store_sqlite`.

use std::sync::Arc;

use fava_event_store::{EventCache, EventStore};

use super::fava_event_store_memory::MemoryBackend;
use super::fava_event_store_sqlite::SqliteBackend;
use super::objects::{app, named_object};
use super::params;
use crate::convert;
use crate::module::{Function, Module, TypeBinding};
use crate::value::{AppObject, Value};

/// An `EventStore`, as the `Arc<dyn EventCache>` `Fava::builder` takes.
pub(super) struct EventCacheObject(pub(super) Arc<dyn EventCache>);
named_object!(EventCacheObject, "EventStore");

/// Which backend an argument is, and the cache `EventStore::new` builds over it.
fn event_store(value: &Value) -> Result<Arc<dyn EventCache>, String> {
    if let Ok(backend) = convert::app_object::<MemoryBackend>(value, "MemoryStoreBackend") {
        return Ok(Arc::new(EventStore::new(backend.0.clone())));
    }
    convert::app_object::<SqliteBackend>(value, "SqliteStoreBackend")
        .map(|backend| Arc::new(EventStore::new(backend.0.clone())) as Arc<dyn EventCache>)
        .map_err(|_| {
            format!(
                "expected MemoryStoreBackend or SqliteStoreBackend, got {}",
                value.type_name()
            )
        })
}

pub fn fava_event_store() -> Module {
    Module::new("fava_event_store").with_type(TypeBinding::new(
        "EventStore",
        vec![Function::sync(
            "new",
            None,
            params![("backend", "B")],
            "pub fn new(backend: B) -> EventStore<B>",
            "The event cache over a backend (MemoryStoreBackend or SqliteStoreBackend), which it consumes. It is what `Fava::builder` takes as `event_cache`.",
            |call| {
                let cache = call.convert(0, event_store)?;
                Ok(app(EventCacheObject(cache)))
            },
        )],
    ))
}
