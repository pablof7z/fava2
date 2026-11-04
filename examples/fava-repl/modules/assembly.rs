//! What `Fava::new` is assembled from: the constructors of
//! `fava_event_store_memory`, `fava_event_store_sqlite`, `fava_event_store`,
//! `fava_transport_websocket` and `e2e_support`, and the pool builder and prepared routers it
//! takes, which are moved (`docs/specs/e2e-apps.md`, A98). A
//! script builds `$fava` from them; the REPL builds nothing for it.
//!
//! Each of their types is an [`AppObject`], so no fava crate and no `Native` variant knows it.
//! The backends, cache, transport and publication store are cloned where a call takes them; the
//! pool builder and the prepared routers are not `Clone`, so they are moved (A69).

use std::any::Any;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use e2e_support::MemoryPublicationStore;
use fava::PreparedRouter;
use fava_event_store::{EventCache, EventStore};
use fava_event_store_memory::MemoryStoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_relay::Transport;
use fava_relay_pools::{FavaRelayPools, FavaRelayPoolsBuilder};
use fava_transport_websocket::WebSocketTransport;

use super::params;
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, Native, Value};

fn app(object: impl AppObject) -> Value {
    Value::Native(Native::App(Arc::new(object)))
}

/// Defines an [`AppObject`] that renders as its type's name.
macro_rules! named_object {
    ($object:ident, $name:literal) => {
        impl AppObject for $object {
            fn type_name(&self) -> &'static str {
                $name
            }

            fn render(&self) -> serde_json::Value {
                serde_json::json!($name)
            }

            fn as_any(&self) -> &dyn Any {
                self
            }
        }
    };
}

pub(super) struct MemoryBackend(MemoryStoreBackend);
named_object!(MemoryBackend, "MemoryStoreBackend");

pub(super) struct SqliteBackend(SqliteStoreBackend);
named_object!(SqliteBackend, "SqliteStoreBackend");

/// An `EventStore`, as the `Arc<dyn EventCache>` `Fava::new` takes.
pub(super) struct EventCacheObject(pub(super) Arc<dyn EventCache>);
named_object!(EventCacheObject, "EventStore");

pub(super) struct TransportObject(pub(super) Arc<dyn Transport>);
named_object!(TransportObject, "WebSocketTransport");

pub(super) struct PublicationStoreObject(pub(super) MemoryPublicationStore);
named_object!(PublicationStoreObject, "MemoryPublicationStore");

/// A Rust value that is not `Clone` and is moved into the call that takes it (A69): the REPL's
/// handle holds it until that call takes it out.
pub(super) struct Once<T>(Mutex<Option<T>>);

impl<T> Once<T> {
    pub(super) fn new(value: T) -> Self {
        Self(Mutex::new(Some(value)))
    }

    pub(super) fn take(&self) -> Option<T> {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }
}

/// Defines an [`AppObject`] that is moved, not cloned, and renders as its type's name.
macro_rules! moved_object {
    ($object:ident, $name:literal) => {
        impl AppObject for $object {
            fn type_name(&self) -> &'static str {
                $name
            }

            fn is_clone(&self) -> bool {
                false
            }

            fn render(&self) -> serde_json::Value {
                serde_json::json!($name)
            }

            fn as_any(&self) -> &dyn Any {
                self
            }
        }
    };
}

/// A `PreparedRouter`, which the routers' `build` return.
pub(super) struct PreparedRouterObject(Once<PreparedRouter>);
moved_object!(PreparedRouterObject, "PreparedRouter");

/// Wraps a `PreparedRouter` as a value.
pub(super) fn prepared_router(router: PreparedRouter) -> Value {
    app(PreparedRouterObject(Once::new(router)))
}

/// A `FavaRelayPoolsBuilder`: not `Clone`, so `Fava.new` and `req_debounce` move it.
pub(super) struct PoolBuilderObject(pub(super) Once<FavaRelayPoolsBuilder>);
moved_object!(PoolBuilderObject, "FavaRelayPoolsBuilder");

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

/// `Fava::new`, a function of the `fava` module's `Fava`.
pub(super) fn fava_new() -> Function {
    Function::sync(
        "new",
        None,
        params![
            ("publication_store", "impl PublicationStore"),
            ("event_cache", "Arc<dyn EventCache>"),
            ("pool", "FavaRelayPoolsBuilder"),
            ("routers", "impl IntoIterator<Item = PreparedRouter>")
        ],
        "pub fn new(publication_store: impl PublicationStore, event_cache: Arc<dyn EventCache>, pool: FavaRelayPoolsBuilder, routers: impl IntoIterator<Item = PreparedRouter>) -> Result<Fava, StoreFailure>",
        "Assembles a Fava: the relay pool, then the routers in the order listed (`[]` for none), then it starts delivering the restored publications. Nobody is logged in. It consumes the publication store, the pool builder and the routers; the event cache can serve another Fava.",
        |call| {
            let store = call
                .app_arg::<PublicationStoreObject>(0, "MemoryPublicationStore")?
                .0
                .clone();
            let cache = Arc::clone(&call.app_arg::<EventCacheObject>(1, "EventStore")?.0);
            let pool = call.app_arg::<PoolBuilderObject>(2, "FavaRelayPoolsBuilder")?;
            let routers = call.convert(3, |value| {
                convert::list(value, |router| {
                    convert::app_object::<PreparedRouterObject>(router, "PreparedRouter")
                })
            })?;
            // Every argument converted: the call runs, and moves what it takes.
            let pool = take(pool.0.take())?;
            let routers = routers
                .into_iter()
                .map(|router| take(router.0.take()))
                .collect::<Result<Vec<_>, _>>()?;
            fava::Fava::new(store, cache, pool, routers)
                .map(|fava| Value::Native(Native::Fava(fava)))
                .map_err(|error| Failure::call(&error))
        },
    )
}

/// What a moved value's handle held; a handle already taken is not reachable from a line, since
/// the line that took it moved its variable.
fn take<T>(value: Option<T>) -> Result<T, Failure> {
    value.ok_or_else(|| Failure::repl("internal: the value was already moved"))
}

/// `FavaRelayPools::builder`, a function of the `fava_relay_pools` module's `FavaRelayPools`.
pub(super) fn pool_builder() -> Function {
    Function::sync(
        "builder",
        None,
        params![("transport", "Arc<dyn Transport>")],
        "pub fn builder(transport: Arc<dyn Transport>) -> FavaRelayPoolsBuilder",
        "The configuration of a relay pool over this transport, which `Fava.new` completes.",
        |call| {
            let transport =
                Arc::clone(&call.app_arg::<TransportObject>(0, "WebSocketTransport")?.0);
            Ok(app(PoolBuilderObject(Once::new(FavaRelayPools::builder(
                transport,
            )))))
        },
    )
}

/// `FavaRelayPoolsBuilder::req_debounce`.
pub(super) fn req_debounce_method() -> Function {
    Function::sync(
        "req_debounce",
        Some(Receiver::Value),
        params![("req_debounce", "Duration")],
        "pub fn req_debounce(self, req_debounce: Duration) -> Self",
        "How long, in seconds (fractions allowed: `0.005` is 5 ms, the default), each relay holds new subscriptions for others to join before it writes their REQ. The first waiting subscription sets the deadline. `0` writes at once; `60` delays every new REQ a minute.",
        |call| {
            let req_debounce = call.convert(0, convert::seconds)?;
            let builder = take(call.app::<PoolBuilderObject>()?.0.take())?;
            Ok(app(PoolBuilderObject(Once::new(
                builder.req_debounce(req_debounce),
            ))))
        },
    )
}

pub fn fava_event_store_memory() -> Module {
    Module::new("fava_event_store_memory").with_type(TypeBinding::new(
        "MemoryStoreBackend",
        vec![Function::sync(
            "new",
            None,
            params![("capacity", "NonZeroUsize")],
            "pub fn new(capacity: NonZeroUsize) -> MemoryStoreBackend",
            "A backend that keeps this many events and their metadata, dropping the least recently used.",
            |call| {
                let capacity = call.convert(0, |value| match value {
                    Value::Number(number) => number
                        .as_u64()
                        .and_then(|number| usize::try_from(number).ok())
                        .and_then(NonZeroUsize::new)
                        .ok_or_else(|| format!("expected a number above 0, got {number}")),
                    other => Err(format!("expected a number, got {}", other.type_name())),
                })?;
                Ok(app(MemoryBackend(MemoryStoreBackend::new(capacity))))
            },
        )],
    ))
}

pub fn fava_event_store_sqlite() -> Module {
    Module::new("fava_event_store_sqlite").with_type(TypeBinding::new(
        "SqliteStoreBackend",
        vec![Function::sync(
            "open",
            None,
            params![("path", "impl AsRef<Path>")],
            "pub fn open(path: impl AsRef<Path>) -> Result<SqliteStoreBackend, SqliteStoreError>",
            "A backend that keeps events in this SQLite file, created if it is not there.",
            |call| {
                let path = call.convert(0, convert::text)?;
                SqliteStoreBackend::open(&path)
                    .map(|backend| app(SqliteBackend(backend)))
                    .map_err(|error| Failure::Call(format!("{path}: {error}")))
            },
        )],
    ))
}

pub fn fava_event_store() -> Module {
    Module::new("fava_event_store").with_type(TypeBinding::new(
        "EventStore",
        vec![Function::sync(
            "new",
            None,
            params![("backend", "B")],
            "pub fn new(backend: B) -> EventStore<B>",
            "The event cache over a backend (MemoryStoreBackend or SqliteStoreBackend), which it consumes. It is what `Fava::new` takes as `event_cache`.",
            |call| {
                let cache = call.convert(0, event_store)?;
                Ok(app(EventCacheObject(cache)))
            },
        )],
    ))
}

pub fn fava_transport_websocket() -> Module {
    Module::new("fava_transport_websocket").with_type(TypeBinding::new(
        "WebSocketTransport",
        vec![Function::sync(
            "new",
            None,
            params![],
            "pub fn new() -> WebSocketTransport",
            "The transport that connects to relays over WebSocket.",
            |_| Ok(app(TransportObject(Arc::new(WebSocketTransport::new())))),
        )],
    ))
}

pub fn e2e_support() -> Module {
    Module::new("e2e_support").with_type(TypeBinding::new(
        "MemoryPublicationStore",
        vec![Function::sync(
            "new",
            None,
            params![],
            "pub fn new() -> MemoryPublicationStore",
            "A publication store that forgets everything when the program ends.",
            |_| Ok(app(PublicationStoreObject(MemoryPublicationStore::new()))),
        )],
    ))
}
