//! `fava_relay_pools`: `FavaRelayPools` and its `RelayList`, and the builder `Fava::builder`
//! takes. A live `RelayList` is drawn as a card (A85, A86).

use std::sync::Arc;

use fava_live::Live;
use fava_relay::Relay;
use fava_relay_pools::{FavaRelayPools, FavaRelayPoolsBuilder};

use super::fava_relay::PoolCard;
use super::fava_transport_websocket::TransportObject;
use super::network::NetworkObject;
use super::objects::{Once, app, moved_object, take};
use super::{native, params, this};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, LiveView, Native, Value, relay_changes};

pub fn fava_relay_pools() -> Module {
    Module::new("fava_relay_pools")
        .with_type(TypeBinding::new("RelayList", Vec::new()).with_widget(PoolCard))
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
                "pub fn relays(&self) -> Live<Arc<[Relay]>>",
                "Every relay the pool holds, ordered by URL and creation order, each with its connection state, why its last connection attempt failed, its authentication state, and the REQs on its wire. Creates and connects nothing.",
                |call| {
                    Ok(native!(
                        Live,
                        pool_view(&this!(call, RelayPools).relays())
                    ))
                },
            ),
            Function::sync(
                "check_connections",
                Some(Receiver::Ref),
                params![],
                "pub fn check_connections(&self)",
                "Checks every pooled relay connection: probes Connected sockets immediately, cancels backoff on Retrying relays, and does nothing on Disconnected relays.",
                |call| {
                    this!(call, RelayPools).check_connections();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "relay",
                Some(Receiver::Ref),
                params![("url", "RelayUrl"), ("account", "Option<PublicKey>")],
                "pub fn relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay",
                "Selects or creates a single-socket relay for this URL and optional acting account (defaults to null).",
                |call| {
                    if call.args.len() > 2 {
                        return Err(Failure::repl(format!(
                            "`relay` takes 1 or 2 arguments, got {}",
                            call.args.len()
                        )));
                    }
                    let url = call.relay_url(0)?;
                    let account = if call.args.len() == 2 {
                        call.convert(1, |value| convert::optional(value, convert::public_key))?
                    } else {
                        None
                    };
                    Ok(native!(Relay, this!(call, RelayPools).relay(url, account)))
                },
            )
            .variadic(),
        ],
    ))
}

/// The pool's relays, which print as a list ordered as the pool orders them. A relay's own
/// `Live` fields (including authentication) wake `wait!` and the pool's card too.
fn pool_view(live: &Live<Arc<[Relay]>>) -> LiveView {
    let watched = live.clone();
    LiveView::new(live.clone(), |relays| {
        Value::Native(Native::RelayList(Arc::clone(relays)))
    })
    .also_watching(move || watched.snapshot().iter().flat_map(relay_changes).collect())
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
