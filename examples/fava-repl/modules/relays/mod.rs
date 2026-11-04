//! `fava_relay_pools`: `FavaRelayPools` and its `RelayMap`, and `fava_relay`: `Relay`. A live
//! `RelayMap` and a `Relay` are drawn as cards (A85, A86).

use std::sync::Arc;

use fava_live::Live;
use fava_relay_pools::RelayMap;
use serde_json::json;

mod relay_cards;
mod requests;
mod traffic;

use super::{native, params, this};
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::{
    LiveView, Native, Value, connection_name, relay_changes, relay_subscription_json,
};
pub(crate) use relay_cards::open_line;
use relay_cards::{PoolCard, RelayCard};

pub fn fava_relay_pools() -> Module {
    Module::new("fava_relay_pools")
        .with_type(TypeBinding::new("RelayMap", Vec::new()).with_widget(PoolCard))
        .with_type(TypeBinding::new(
            "FavaRelayPoolsBuilder",
            vec![super::assembly::req_debounce_method()],
        ))
        .with_type(TypeBinding::new(
        "FavaRelayPools",
        vec![
            super::assembly::pool_builder(),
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

pub fn fava_relay() -> Module {
    Module::new("fava_relay")
        .with_type(requests::options_binding())
        .with_type(requests::request_binding())
    .with_type(traffic::connection_binding())
    .with_type(traffic::monitor_binding())
    .with_type(TypeBinding::new(
        "Relay",
        vec![
                Function::sync(
                    "request",
                    Some(Receiver::Ref),
                    params![("filters", "Vec<FilterSnapshot>"), ("hooks", "ReqOptions")],
                    "pub fn request(&self, filters: Vec<FilterSnapshot>, hooks: ReqOptions) -> Req",
                    "Retains a request on this relay; its filters can be changed with set_filters. Dropping the last holder closes its wire subscriptions.",
                    |call| {
                        let filters = call.convert(0, crate::convert::filter_list)?;
                        let hooks = call.app_arg::<requests::Options>(1, "ReqOptions")?.0.clone();
                        Ok(requests::request_value(this!(call, Relay).request(
                            filters.iter().map(fava::snapshot).collect(), hooks,
                        )))
                    },
                ),
            Function::sync(
                "transport",
                Some(Receiver::Ref),
                params![],
                "pub fn transport(&self) -> Option<Arc<dyn TransportConnection>>",
                "This relay's active connection, or null when disconnected. Opens no connection.",
                |call| {
                    let relay = this!(call, Relay);
                    Ok(relay.transport().map_or(Value::Null, |connection| {
                        Value::Native(Native::App(Arc::new(traffic::ConnectionObject {
                            connection,
                            relay: relay.url().clone(),
                        })))
                    }))
                },
            ),
            Function::sync(
                "connection",
                Some(Receiver::Ref),
                params![],
                "pub fn connection(&self) -> Live<Connection>",
                "The connection state: Disconnected, Connecting, Connected or Retrying. Opens no connection.",
                |call| {
                    Ok(native!(
                        Live,
                        LiveView::new(this!(call, Relay).connection(), |connection| Value::Text(
                            connection_name(*connection).to_owned()
                        ))
                    ))
                },
            ),
            Function::sync(
                "connect_error",
                Some(Receiver::Ref),
                params![],
                "pub fn connect_error(&self) -> Live<Option<TransportError>>",
                "Why the last connection attempt failed, null when it succeeded or none was made. Opens no connection.",
                |call| {
                    Ok(native!(
                        Live,
                        LiveView::new(this!(call, Relay).connect_error(), |error| {
                            error
                                .as_ref()
                                .as_ref()
                                .map_or(Value::Null, |error| Value::Text(error.to_string()))
                        })
                    ))
                },
            ),
            Function::sync(
                "subscriptions",
                Some(Receiver::Ref),
                params![],
                "pub fn subscriptions(&self) -> Live<Arc<[RelaySubscription]>>",
                "This relay's REQs: each with its id, filters, holders and progress.",
                |call| {
                    Ok(native!(
                        Live,
                        LiveView::new(this!(call, Relay).subscriptions(), |subscriptions| {
                            Value::List(
                                subscriptions
                                    .iter()
                                    .map(|subscription| {
                                        Value::from_json(relay_subscription_json(subscription))
                                    })
                                    .collect(),
                            )
                        })
                    ))
                },
            ),
            Function::sync(
                "nip11",
                Some(Receiver::Ref),
                params![],
                "pub fn nip11(&self) -> Live<Option<Result<RelayDocument, String>>>",
                "The NIP-11 document: null until fetched, then { \"Ok\": document } or { \"Err\": reason }. Starts the fetch on the first call.",
                |call| {
                    Ok(native!(
                        Live,
                        LiveView::new(this!(call, Relay).nip11(), |state| match state {
                            None => Value::Null,
                            Some(Ok(document)) => {
                                Value::from_json(json!({ "Ok": document.fields }))
                            }
                            Some(Err(reason)) => Value::from_json(json!({ "Err": reason })),
                        })
                    ))
                },
            ),
        ],
    )
    .with_widget(RelayCard))
}
