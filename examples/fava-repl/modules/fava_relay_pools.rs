//! `fava_relay_pools`: `FavaRelayPools` and its `RelayMap`, and the builder `Fava::builder` takes. A
//! live `RelayMap` is drawn as a card (A85, A86).

use std::sync::Arc;

use fava_live::Live;
use fava_relay_pools::{FavaRelayPools, FavaRelayPoolsBuilder, RelayMap};

use super::fava_relay::PoolCard;
use super::fava_transport_websocket::TransportObject;
use super::network::NetworkObject;
use super::objects::{Once, app, moved_object, take};
use super::{native, params, this};
use crate::convert;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, LiveView, Native, Value, relay_changes};

pub fn fava_relay_pools() -> Module {
    Module::new("fava_relay_pools")
        .with_type(TypeBinding::new("RelayMap", Vec::new()).with_widget(PoolCard))
        .with_type(TypeBinding::new(
            "FavaRelayPoolsBuilder",
            vec![req_debounce_method()],
        ))
        .with_type(TypeBinding::new(
        "FavaRelayPools",
        vec![
            pool_builder(),
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<Arc<RelayMap>>",
                "Every relay the pool holds, by URL, each with its connection state, why its last connection attempt failed, and the REQs on its wire. Creates and connects nothing.",
                |call| {
                    Ok(native!(
                        Live,
                        pool_view(&this!(call, RelayPools).relays())
                    ))
                },
            ),
            Function::sync(
                "relay",
                Some(Receiver::Ref),
                params![("url", "RelayUrl")],
                "pub fn relay(&self, url: RelayUrl) -> Relay",
                "The relay for this URL, created on first use.",
                |call| {
                    let url = call.relay_url(0)?;
                    Ok(native!(Relay, this!(call, RelayPools).relay(url)))
                },
            ),
        ],
    ))
}

/// The pool's relays, which print as a list ordered as the pool orders them. A relay's own
/// `Live` fields wake `wait!` and the pool's card too.
fn pool_view(live: &Live<Arc<RelayMap>>) -> LiveView {
    let watched = live.clone();
    LiveView::new(live.clone(), |relays| {
        Value::Native(Native::RelayMap(Arc::clone(relays)))
    })
    .also_watching(move || {
        watched
            .snapshot()
            .values()
            .flat_map(relay_changes)
            .collect()
    })
}

/// A `FavaRelayPoolsBuilder`: not `Clone`, so `Fava::builder` and `req_debounce` move it.
pub(super) struct PoolBuilderObject(pub(super) Once<FavaRelayPoolsBuilder>);
moved_object!(PoolBuilderObject, "FavaRelayPoolsBuilder");

/// `FavaRelayPools::builder`, a function of the `fava_relay_pools` module's `FavaRelayPools`.
pub(super) fn pool_builder() -> Function {
    Function::sync(
        "builder",
        None,
        params![("transport", "Arc<dyn Transport>")],
        "pub fn builder(transport: Arc<dyn Transport>) -> FavaRelayPoolsBuilder",
        "The configuration of a relay pool over this transport, which `FavaBuilder::build` completes.",
        |call| {
            let transport = call.convert(0, |value| {
                convert::app_object::<NetworkObject>(value, "WebSocketTransport or Network")
                    .map(NetworkObject::transport)
                    .or_else(|_| {
                        convert::app_object::<TransportObject>(
                            value,
                            "WebSocketTransport or Network",
                        )
                        .map(|object| Arc::clone(&object.0))
                    })
            })?;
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
