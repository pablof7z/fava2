//! `fava_relay`: `Relay`, drawn as a card when live (A85, A86). `relay_cards` also draws the
//! `RelayList` of `fava_relay_pools`: the two cards share their state words and their links.

use serde_json::json;

mod relay_cards;
mod requests;
mod traffic;

use super::{native, params, this};
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::{LiveView, Value, auth_state_json, connection_name, relay_subscription_json};
pub(crate) use relay_cards::PoolCard;
use relay_cards::RelayCard;
pub(crate) use relay_cards::open_line;

pub fn fava_relay() -> Module {
    Module::new("fava_relay")
        .with_type(requests::options_binding())
        .with_type(requests::request_binding())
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
                "check_connection",
                Some(Receiver::Ref),
                params![],
                "pub fn check_connection(&self)",
                "Checks this relay's connection immediately: probes a Connected socket, cancels backoff on a Retrying relay, leaves an in-flight dial running, and does nothing when Disconnected.",
                |call| {
                    this!(call, Relay).check_connection();
                    Ok(Value::Null)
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
                "authentication",
                Some(Receiver::Ref),
                params![],
                "pub fn authentication(&self) -> Live<RelayAuthState>",
                "The NIP-42 authentication state of this socket: Unauthenticated, Requested, { Authenticating: hex }, { Authenticated: hex } or { Rejected: reason }. Opens no connection.",
                |call| {
                    Ok(native!(
                        Live,
                        LiveView::new(this!(call, Relay).authentication(), |state| {
                            Value::from_json(auth_state_json(state))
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
