//! What `Fava::new` is assembled from, and how its routers are installed: the constructors of
//! `fava_event_store_memory`, `fava_event_store_sqlite`, `fava_event_store`,
//! `fava_transport_websocket`, `e2e_support` and `fava_routing` (`docs/specs/e2e-apps.md`, A98). A
//! script builds `$fava` from them; the REPL builds nothing for it.
//!
//! Each of their types is an [`AppObject`], so no fava crate and no `Native` variant knows it.
//! They derive `Clone`, so they are cloned where a call takes them (A69).

use std::any::Any;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use e2e_support::MemoryPublicationStore;
use fava_event_store::{EventCache, EventStore};
use fava_event_store_memory::MemoryStoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_relay::Transport;
use fava_routing::Routers;
use fava_transport_websocket::WebSocketTransport;

use super::params;
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, Native, ReplFava, Value};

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

/// `Routers` and the type name of each router added, in order: the record
/// [`ReplFava::install`] keeps.
pub(super) struct RoutersObject {
    routers: Routers,
    names: Vec<&'static str>,
}

named_object!(RoutersObject, "Routers");

/// `Fava::routing()`: the install handle of one `Fava`.
struct RoutingObject(ReplFava);
named_object!(RoutingObject, "FavaRouting");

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
            ("transport", "Arc<dyn Transport>")
        ],
        "pub fn new(publication_store: impl PublicationStore, event_cache: Arc<dyn EventCache>, transport: Arc<dyn Transport>) -> Result<Fava, StoreFailure>",
        "Assembles a Fava. Nobody is logged in and no router is installed: `$fava.routing().install($routers)` installs them, once. It consumes the publication store; the event cache and the transport can serve another Fava.",
        |call| {
            let store = call
                .app_arg::<PublicationStoreObject>(0, "MemoryPublicationStore")?
                .0
                .clone();
            let cache = Arc::clone(&call.app_arg::<EventCacheObject>(1, "EventStore")?.0);
            let transport =
                Arc::clone(&call.app_arg::<TransportObject>(2, "WebSocketTransport")?.0);
            fava::Fava::new(store, cache, transport)
                .map(|fava| Value::Native(Native::Fava(ReplFava::new(fava))))
                .map_err(|error| Failure::call(&error))
        },
    )
}

/// `Fava::builder`'s arguments and the setup choices made on it so far.
#[derive(Clone)]
struct FavaBuilderObject {
    publication_store: MemoryPublicationStore,
    event_cache: Arc<dyn EventCache>,
    transport: Arc<dyn Transport>,
    req_debounce: Duration,
}
named_object!(FavaBuilderObject, "FavaBuilder");

/// `Fava::builder`, a function of the `fava` module's `Fava`.
pub(super) fn fava_builder() -> Function {
    Function::sync(
        "builder",
        None,
        params![
            ("publication_store", "impl PublicationStore"),
            ("event_cache", "Arc<dyn EventCache>"),
            ("transport", "Arc<dyn Transport>")
        ],
        "pub fn builder<S: PublicationStore>(publication_store: S, event_cache: Arc<dyn EventCache>, transport: Arc<dyn Transport>) -> FavaBuilder<S>",
        "Begins assembling a Fava with `new`'s arguments and the setup choices on the builder: `.req_debounce(seconds).build()`. Nothing is assembled until `build`.",
        |call| {
            Ok(app(FavaBuilderObject {
                publication_store: call
                    .app_arg::<PublicationStoreObject>(0, "MemoryPublicationStore")?
                    .0
                    .clone(),
                event_cache: Arc::clone(&call.app_arg::<EventCacheObject>(1, "EventStore")?.0),
                transport: Arc::clone(&call.app_arg::<TransportObject>(2, "WebSocketTransport")?.0),
                req_debounce: fava_relay::DEFAULT_REQ_DEBOUNCE,
            }))
        },
    )
}

/// `FavaBuilder::req_debounce`.
pub(super) fn req_debounce_method() -> Function {
    Function::sync(
        "req_debounce",
        Some(Receiver::Value),
        params![("req_debounce", "Duration")],
        "pub fn req_debounce(self, req_debounce: Duration) -> Self",
        "How long, in seconds (fractions allowed: `0.005` is 5 ms, the default), each relay holds new subscriptions for others to join before it writes their REQ. The first waiting subscription sets the deadline. `0` writes at once; `60` delays every new REQ a minute.",
        |call| {
            let mut builder = call.app::<FavaBuilderObject>()?.clone();
            builder.req_debounce = call.convert(0, convert::seconds)?;
            Ok(app(builder))
        },
    )
}

/// `FavaBuilder::build`.
pub(super) fn build_method() -> Function {
    Function::sync(
        "build",
        Some(Receiver::Value),
        params![],
        "pub fn build(self) -> Result<Fava, StoreFailure>",
        "Assembles the Fava as `Fava.new` does, with the choices made on the builder.",
        |call| {
            let builder = call.app::<FavaBuilderObject>()?;
            fava::Fava::builder(
                builder.publication_store.clone(),
                Arc::clone(&builder.event_cache),
                Arc::clone(&builder.transport),
            )
            .req_debounce(builder.req_debounce)
            .build()
            .map(|fava| Value::Native(Native::Fava(ReplFava::new(fava))))
            .map_err(|error| Failure::call(&error))
        },
    )
}

/// `Fava::routing`, a method of the `fava` module's `Fava`.
pub(super) fn routing_method() -> Function {
    Function::sync(
        "routing",
        Some(Receiver::Ref),
        params![],
        "pub fn routing(&self) -> FavaRouting",
        "The routing owner of this Fava: `install` takes its routers, once.",
        |call| {
            let Some(Value::Native(Native::Fava(fava))) = &call.this else {
                return Err(Failure::repl(
                    "internal: the receiver is not the bound type",
                ));
            };
            Ok(app(RoutingObject(fava.clone())))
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

pub fn fava_routing() -> Module {
    Module::new("fava_routing")
        .with_type(TypeBinding::new(
            "Routers",
            vec![
                Function::sync(
                    "new",
                    None,
                    params![],
                    "pub fn new() -> Routers",
                    "An empty router list.",
                    |_| {
                        Ok(app(RoutersObject {
                            routers: Routers::new(),
                            names: Vec::new(),
                        }))
                    },
                ),
                Function::sync(
                    "with",
                    Some(Receiver::Value),
                    params![("router", "impl Router")],
                    "pub fn with(self, router: impl Router) -> Routers",
                    "Appends a router (AppRouter, OutboxRouter or FallbackRouter), to run after every router already added. The routers run in the order they are added.",
                    |call| {
                        let list = call.app::<RoutersObject>()?;
                        let (routers, name) = match call.arg(0) {
                            Value::Native(Native::AppRouter(router)) => {
                                (list.routers.clone().with(router.clone()), "AppRouter")
                            }
                            Value::Native(Native::OutboxRouter(router)) => {
                                (list.routers.clone().with(router.clone()), "OutboxRouter")
                            }
                            Value::Native(Native::FallbackRouter(router)) => {
                                (list.routers.clone().with(router.clone()), "FallbackRouter")
                            }
                            other => {
                                return Err(Failure::repl(format!(
                                    "argument `router: impl Router`: expected AppRouter, OutboxRouter or FallbackRouter, got {}",
                                    other.type_name()
                                )));
                            }
                        };
                        let mut names = list.names.clone();
                        names.push(name);
                        Ok(app(RoutersObject { routers, names }))
                    },
                ),
            ],
        ))
        .with_type(TypeBinding::new(
            "FavaRouting",
            vec![Function::sync(
                "install",
                Some(Receiver::Ref),
                params![("routers", "Routers")],
                "pub fn install(&self, routers: Routers)",
                "Installs the app's routers, once per Fava; a second install is an error. `$fava.router(\"AppRouter\")` reads an installed router.",
                |call| {
                    let routing = call.app::<RoutingObject>()?;
                    let routers = call.app_arg::<RoutersObject>(0, "Routers")?;
                    routing
                        .0
                        .install(routers.routers.clone(), routers.names.clone())
                        .map(|()| Value::Null)
                        .map_err(Failure::repl)
                },
            )],
        ))
}
