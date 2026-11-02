//! `fava`: `Fava`, `Scoped` and `Scope`.

use std::sync::Arc;

use fava::{Scope, Setting};
use serde_json::json;

use super::{SubscriptionCard, native, params, this};
use crate::collect::collect_events;
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{Collected, LiveView, Value, request_json};

pub fn fava() -> Module {
    Module {
        name: "fava",
        types: vec![
            fava_type(),
            scoped_type(),
            scope_type(),
            subscription_type(),
        ],
        functions: Vec::new(),
    }
}

fn subscription_type() -> TypeBinding {
    TypeBinding {
        name: "Subscription",
        widget: Some(Arc::new(SubscriptionCard)),
        functions: vec![
            Function::sync(
                "requests",
                Some(Receiver::Ref),
                params![],
                "pub fn requests(&self) -> Live<Arc<[RelayRequest]>>",
                "The relay demand this subscription opened: each relay (URL, whether its connection is open, why its last connection attempt failed) and the filters sent to it, with the REQ's progress. Pending progress with connected false is a REQ waiting for the relay to come online. Keeping it keeps the subscription alive until it drops, even after close().",
                |call| {
                    let collected = this!(call, Subscription);
                    let requests = collected.subscription.requests();
                    let watched = requests.clone();
                    Ok(native!(
                        Live,
                        LiveView::new(requests, |requests| {
                            Value::List(
                                requests
                                    .iter()
                                    .map(|request| Value::from_json(request_json(request)))
                                    .collect(),
                            )
                        })
                        .also_watching(move || {
                            watched
                                .snapshot()
                                .iter()
                                .flat_map(|request| {
                                    [
                                        request.relay.connected().changes(),
                                        request.relay.connect_error().changes(),
                                    ]
                                })
                                .collect()
                        })
                    ))
                },
            ),
            Function::sync(
                "close",
                Some(Receiver::Ref),
                params![],
                "pub fn close(&self)",
                "Releases the relay REQs now, even while requests() is held; requests() reads empty. Events that reach the cache by other means still arrive.",
                |call| {
                    this!(call, Subscription).subscription.close();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "stop",
                Some(Receiver::Ref),
                params![],
                "pub fn stop(&self)",
                "Ends the subscription: releases the relay REQs like close() and stops delivering events.",
                |call| {
                    this!(call, Subscription).subscription.stop();
                    Ok(Value::Null)
                },
            ),
        ],
    }
}

fn fava_type() -> TypeBinding {
    TypeBinding {
        name: "Fava",
        widget: None,
        functions: vec![
            Function::sync(
                "apply",
                Some(Receiver::Ref),
                params![("scope", "Scope")],
                "pub fn apply(&self, scope: Scope)",
                "Changes the operation defaults every later default() and scoped() resolve against.",
                |call| {
                    this!(call, Fava).apply(call.convert(0, convert::scope)?.clone());
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "scoped",
                Some(Receiver::Ref),
                params![("scope", "Scope")],
                "pub fn scoped(&self, scope: Scope) -> Scoped",
                "A handle whose operations use scope applied over the current defaults.",
                |call| {
                    let scope = call.convert(0, convert::scope)?.clone();
                    Ok(native!(Scoped, this!(call, Fava).scoped(scope)))
                },
            ),
            Function::sync(
                "default",
                Some(Receiver::Ref),
                params![],
                "pub fn default(&self) -> Scoped",
                "A handle whose operations use the current defaults, with no override.",
                |call| Ok(native!(Scoped, this!(call, Fava).default())),
            ),
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> FavaRelayPools",
                "The relay pool: every relay fava holds. Reading it creates and connects nothing.",
                |call| Ok(native!(RelayPools, this!(call, Fava).relays())),
            ),
        ],
    }
}

fn scoped_type() -> TypeBinding {
    TypeBinding {
        name: "Scoped",
        widget: None,
        functions: vec![
            Function::sync(
                "account",
                Some(Receiver::Ref),
                params![],
                "pub fn account(&self) -> Option<PublicKey>",
                "This handle's account: its signer's public key, whose connections its operations use.",
                |call| {
                    Ok(this!(call, Scoped)
                        .account()
                        .map_or(Value::Null, |key| native!(PublicKey, key)))
                },
            ),
            Function::sync(
                "query",
                Some(Receiver::Ref),
                params![("filters", "&[Filter]")],
                "pub fn query(&self, filters: &[Filter]) -> Vec<Arc<Event>>",
                "The known events matching any of filters under this scope's relay admission. Requests no relay work.",
                |call| {
                    let filters = call.convert(0, convert::filters)?;
                    Ok(Value::List(
                        this!(call, Scoped)
                            .query(&filters)
                            .iter()
                            .map(|event| native!(Event, event.as_ref().clone()))
                            .collect(),
                    ))
                },
            ),
            Function::sync(
                "subscribe",
                Some(Receiver::Ref),
                params![("filter_input", "impl Into<FilterInput>")],
                "pub fn subscribe(&self, filter_input: impl Into<FilterInput>) -> SubscribeBuilder",
                "A started live subscription to the filters. The REPL has no closures, so `.start()` is implied and the callbacks are its collector: the Subscription holds the events collected (`events`, `event_count`) and what its relays said (`heard`: `eose` the relays that reached EOSE, `closed` relay to CLOSED message, `skipped` relays not asked, `events_seen` the EVENT frames seen, repeats included).",
                |call| {
                    let filters = call.convert(0, convert::filters)?;
                    let (subscription, events, conversation) =
                        collect_events(this!(call, Scoped), filters, None);
                    Ok(native!(
                        Subscription,
                        Arc::new(Collected::new(subscription, events, conversation))
                    ))
                },
            ),
            Function::sync(
                "subscribe_with_staleness",
                Some(Receiver::Ref),
                params![
                    ("filter_input", "impl Into<FilterInput>"),
                    ("accepted_staleness", "Duration")
                ],
                "pub fn subscribe(&self, filter_input: impl Into<FilterInput>) -> SubscribeBuilder, then pub fn accepted_staleness(self, accepted_staleness: Duration) -> Self",
                "Like subscribe with `.accepted_staleness(..)` set, in whole seconds: a relay is asked only for the authors of replaceable events not checked there within that long. A relay left with nothing to ask gets no REQ (requests() omits it) and appears in `heard.skipped`. requests() shows what was sent to which relay.",
                |call| {
                    let filters = call.convert(0, convert::filters)?;
                    let staleness = call.convert(1, convert::seconds)?;
                    let (subscription, events, conversation) =
                        collect_events(this!(call, Scoped), filters, Some(staleness));
                    Ok(native!(
                        Subscription,
                        Arc::new(Collected::new(subscription, events, conversation))
                    ))
                },
            ),
            Function::sync(
                "publish",
                Some(Receiver::Ref),
                params![("event", "Arc<Event>")],
                "pub fn publish(&self, event: Arc<Event>) -> Result<PublicationId, PublishError>",
                "Starts publishing the event to this scope's destinations; an unsigned event is signed by this scope's signer.",
                |call| {
                    let event = call.event(0)?.clone();
                    this!(call, Scoped)
                        .publish(Arc::new(event))
                        .map(|id| native!(PublicationId, id))
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "publication",
                Some(Receiver::Ref),
                params![("id", "PublicationId")],
                "pub fn publication(&self, id: PublicationId) -> Option<Live<PublicationState>>",
                "The current state of a publication started from any scope, or null for an unknown id.",
                |call| {
                    let id = call.convert(0, convert::publication_id)?;
                    Ok(this!(call, Scoped)
                        .publication(id)
                        .map_or(Value::Null, |live| {
                            native!(
                                Live,
                                LiveView::new(live, |state| native!(
                                    PublicationState,
                                    state.clone()
                                ))
                            )
                        }))
                },
            ),
            Function::sync(
                "stop_publication",
                Some(Receiver::Ref),
                params![("id", "PublicationId")],
                "pub fn stop_publication(&self, id: PublicationId) -> Result<(), StoreFailure>",
                "Stops this publication's remaining delivery work, keeping its readable progress.",
                |call| {
                    let id = call.convert(0, convert::publication_id)?;
                    this!(call, Scoped)
                        .stop_publication(id)
                        .map(|()| Value::Null)
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::asynchronous(
                "sign",
                Some(Receiver::Ref),
                params![("draft", "impl Into<EventBuilder>")],
                "pub fn sign(&self, draft: impl Into<EventBuilder>) -> impl Future<Output = Result<Event, SignError>>",
                "Finalizes the EventBuilder (its explicit fields are kept) or Event (becomes a fresh draft: author, creation time, id and signature replaced) as this scope's signer and returns it signed; NoSigner when the scope has none.",
                |call| async move {
                    let draft = call.convert(0, convert::draft)?;
                    let signing = this!(call, Scoped).sign(draft);
                    signing
                        .await
                        .map(|signed| native!(Event, signed))
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    }
}

fn setting<T>(setting: Setting<T>, render: impl Fn(T) -> serde_json::Value) -> Value {
    Value::from_json(match setting {
        Setting::Inherit => json!("Inherit"),
        Setting::Set(value) => json!({ "Set": render(value) }),
        Setting::Clear => json!("Clear"),
    })
}

fn relay_list<'a>(
    relays: impl IntoIterator<Item = &'a fava_primitives::RelayUrl>,
) -> serde_json::Value {
    relays
        .into_iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .into()
}

fn scope_type() -> TypeBinding {
    TypeBinding {
        name: "Scope",
        widget: None,
        functions: vec![
            Function::sync(
                "new",
                None,
                params![],
                "pub const fn new() -> Self",
                "A scope that sets nothing: every setting inherits.",
                |_| Ok(native!(Scope, Scope::new())),
            ),
            Function::sync(
                "root",
                None,
                params![],
                "pub const fn root() -> Self",
                "A scope that sets every setting to its starting value.",
                |_| Ok(native!(Scope, Scope::root())),
            ),
            Function::sync(
                "with_signer",
                Some(Receiver::Value),
                params![("signer", "Arc<dyn Signer>")],
                "pub fn with_signer(self, signer: Arc<dyn Signer>) -> Self",
                "Sets the signer operations use; its public key is the account.",
                |call| {
                    let signer = call.convert(0, convert::signer)?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_signer(signer)
                    ))
                },
            ),
            Function::sync(
                "clear_signer",
                Some(Receiver::Value),
                params![],
                "pub fn clear_signer(self) -> Self",
                "Removes the outer scope's signer, leaving none.",
                |call| Ok(native!(Scope, this!(call, Scope).clone().clear_signer())),
            ),
            Function::sync(
                "with_use_relays",
                Some(Receiver::Value),
                params![("use_relays", "bool")],
                "pub const fn with_use_relays(self, use_relays: bool) -> Self",
                "Turns relay work on or off.",
                |call| {
                    let use_relays = call.convert(0, convert::boolean)?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_use_relays(use_relays)
                    ))
                },
            ),
            Function::sync(
                "with_on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn with_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self",
                "Sets the relays work also runs on.",
                |call| {
                    let relays =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_on_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "with_exclusive_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn with_exclusive_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self",
                "Sets the only relays work runs on.",
                |call| {
                    let relays =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_exclusive_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "clear_exclusive_relays",
                Some(Receiver::Value),
                params![],
                "pub fn clear_exclusive_relays(self) -> Self",
                "Removes the outer scope's exclusive set.",
                |call| {
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().clear_exclusive_relays()
                    ))
                },
            ),
            Function::sync(
                "signer",
                Some(Receiver::Ref),
                params![],
                "pub const fn signer(&self) -> Setting<&Arc<dyn Signer>>",
                "The signer this scope sets, inherits or clears, shown as its public key.",
                |call| {
                    Ok(setting(this!(call, Scope).signer(), |signer| {
                        json!(signer.public_key().to_hex())
                    }))
                },
            ),
            Function::sync(
                "use_relays",
                Some(Receiver::Ref),
                params![],
                "pub const fn use_relays(&self) -> Option<bool>",
                "Whether this scope turns relay work on or off; null inherits.",
                |call| {
                    Ok(this!(call, Scope)
                        .use_relays()
                        .map_or(Value::Null, Value::Bool))
                },
            ),
            Function::sync(
                "on_relays",
                Some(Receiver::Ref),
                params![],
                "pub const fn on_relays(&self) -> Option<&BTreeSet<RelayUrl>>",
                "The on-relays this scope sets; null inherits.",
                |call| {
                    Ok(this!(call, Scope)
                        .on_relays()
                        .map_or(Value::Null, |relays| Value::from_json(relay_list(relays))))
                },
            ),
            Function::sync(
                "exclusive_relays",
                Some(Receiver::Ref),
                params![],
                "pub const fn exclusive_relays(&self) -> Setting<&BTreeSet<RelayUrl>>",
                "The exclusive set this scope sets or clears, if either.",
                |call| Ok(setting(this!(call, Scope).exclusive_relays(), relay_list)),
            ),
        ],
    }
}
