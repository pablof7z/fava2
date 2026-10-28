//! `fava_relay_pools`: `FavaRelayPools` and its `RelayMap`, and `fava_relay`: `Relay`. A live
//! `RelayMap` and a `Relay` are drawn as cards (A85, A86).

use std::sync::Arc;

use fava_live::Live;
use fava_relay_pools::RelayMap;
use serde_json::json;

use super::relay_cards::{PoolCard, RelayCard};
use super::{native, params, this};
use crate::convert;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::{LiveView, Native, Value, relay_subscription_json};

pub fn fava_relay_pools() -> Module {
    Module::new("fava_relay_pools")
        .with_type(TypeBinding::new("RelayMap", Vec::new()).with_widget(PoolCard))
        .with_type(TypeBinding::new(
        "FavaRelayPools",
        vec![
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<Arc<RelayMap>>",
                "Every relay the pool holds, by URL then required account, each with whether it is connected, why its last connection attempt failed, and the REQs on its wire. Creates and connects nothing.",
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
                params![
                    ("url", "RelayUrl"),
                    ("required_account", "Option<PublicKey>")
                ],
                "pub fn relay(&self, url: RelayUrl, required_account: Option<PublicKey>) -> Relay",
                "The relay for this URL and account, created on first use.",
                |call| {
                    let url = call.relay_url(0)?;
                    let account = call.convert(1, |value| convert::optional(value, convert::public_key))?;
                    Ok(native!(Relay, this!(call, RelayPools).relay(url, account)))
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
            .flat_map(|relay| {
                [
                    relay.connected().changes(),
                    relay.connect_error().changes(),
                    relay.subscriptions().changes(),
                ]
            })
            .collect()
    })
}

pub fn fava_relay() -> Module {
    Module::new("fava_relay").with_type(TypeBinding::new(
        "Relay",
        vec![
            Function::sync(
                "connected",
                Some(Receiver::Ref),
                params![],
                "pub fn connected(&self) -> Live<bool>",
                "Whether a transport session is open now. Opens no connection.",
                |call| {
                    Ok(native!(
                        Live,
                        LiveView::new(this!(call, Relay).connected(), |connected| Value::Bool(
                            *connected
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
