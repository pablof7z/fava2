//! `fava`: `Fava`, `Scoped` and `Scope`.

use std::sync::Arc;

use fava::{Scope, Setting};
use serde_json::json;

use super::{SubscriptionCard, native, params, this};
use crate::collect::{CollectOptions, Subscribing, fixed};
use crate::convert;
use crate::module::{Call, Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{Collected, LiveView, Value, request_json};

pub fn fava() -> Module {
    Module {
        name: "fava",
        types: vec![
            fava_type(),
            scoped_type(),
            scope_type(),
            subscribe_builder_type(),
            publish_builder_type(),
            subscription_type(),
        ],
        functions: Vec::new(),
    }
}

fn subscribe_builder_type() -> TypeBinding {
    TypeBinding {
        name: "SubscribeBuilder",
        widget: None,
        functions: vec![
            Function::sync(
                "accepted_staleness",
                Some(Receiver::Value),
                params![("accepted_staleness", "Duration")],
                "pub fn accepted_staleness(self, accepted_staleness: Duration) -> Self",
                "A relay whose recent check is at most this many seconds old (whole seconds) is not asked for the authors of replaceable events that check covers. A relay left with nothing to ask gets no REQ (requests() omits it) and appears in `heard.skipped`.",
                |call| {
                    let age = call.convert(0, convert::seconds)?;
                    let mut builder = this!(call, SubscribeBuilder).clone();
                    builder.options.accepted_staleness = Some(age);
                    Ok(native!(SubscribeBuilder, builder))
                },
            ),
            Function::sync(
                "groupable",
                Some(Receiver::Value),
                params![("groupable", "bool")],
                "pub fn groupable(self, groupable: bool) -> Self",
                "Whether this subscription's requests may share a relay REQ with equal ones (default true). With false it has a REQ of its own: it joins nothing and nothing joins it.",
                |call| {
                    let groupable = call.convert(0, convert::boolean)?;
                    let mut builder = this!(call, SubscribeBuilder).clone();
                    builder.options.groupable = groupable;
                    Ok(native!(SubscribeBuilder, builder))
                },
            ),
            Function::sync(
                "start",
                Some(Receiver::Value),
                params![],
                "pub fn start(self) -> Subscription",
                "Starts the live subscription. The REPL has no closures, so the callbacks are its collector: the Subscription holds the events collected (`events`, `event_count`) and what its relays said (`heard`: `eose` the relays that sent EOSE, `closed` relay to CLOSED message, `skipped` relays not asked, `events_seen` the EVENT frames seen, repeats included).",
                |call| {
                    let (subscription, events, conversation) =
                        this!(call, SubscribeBuilder).start();
                    Ok(native!(
                        Subscription,
                        Arc::new(Collected::new(subscription, events, conversation))
                    ))
                },
            ),
        ],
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
                "Changes the relay defaults every later default() and scoped() resolve against. A session in the scope is ignored: log_in is the one door.",
                |call| {
                    this!(call, Fava).apply(call.convert(0, convert::scope)?.clone());
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "log_in",
                Some(Receiver::Ref),
                params![("session", "impl Into<Session>")],
                "pub fn log_in(&self, session: impl Into<Session>)",
                "Acts as the session from now on: a signer, or a public key (read-only). A signer also signs the restored unsigned publications by its key.",
                |call| {
                    this!(call, Fava).log_in(call.convert(0, convert::session)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "log_out",
                Some(Receiver::Ref),
                params![],
                "pub fn log_out(&self)",
                "Logs out. A publication already bound to a signer keeps it.",
                |call| {
                    this!(call, Fava).log_out();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "current_pubkey",
                Some(Receiver::Ref),
                params![],
                "pub fn current_pubkey(&self) -> Live<Option<PublicKey>>",
                "The logged-in key now, null when nobody is logged in.",
                |call| {
                    Ok((*this!(call, Fava).current_pubkey().snapshot())
                        .map_or(Value::Null, |key| native!(PublicKey, key)))
                },
            ),
            Function::sync(
                "scoped",
                Some(Receiver::Ref),
                params![("scope", "Scope")],
                "pub fn scoped(&self, scope: Scope) -> Scoped",
                "A handle whose operations use scope applied over the current defaults and the logged-in session.",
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
                "A handle whose operations use the current defaults and the logged-in session, with no override.",
                |call| Ok(native!(Scoped, this!(call, Fava).default())),
            ),
            Function::sync(
                "subscribe",
                Some(Receiver::Ref),
                params![("filter_input", "impl Into<FilterInput>")],
                "pub fn subscribe(&self, filter_input: impl Into<FilterInput>) -> SubscribeBuilder",
                "`self.default().subscribe(filter_input)`: a SubscribeBuilder for the filters under the current defaults; `.start()` starts the live subscription. Nothing runs before `.start()`.",
                |call| subscribe_on(&call, &this!(call, Fava).default()),
            ),
            Function::sync(
                "publish",
                Some(Receiver::Ref),
                params![("event", "Arc<Event>")],
                "pub fn publish(&self, event: Arc<Event>) -> PublishBuilder",
                "`self.default().publish(event)`: a PublishBuilder for the event under the current defaults; `.start()` starts publishing it to their destinations, signing an unsigned event with the default signer. Nothing runs before `.start()`.",
                |call| publish_on(&call, &this!(call, Fava).default()),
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

/// `subscribe` on a `Scoped`, shared by `Fava` (its default scope) and `Scoped`.
fn subscribe_on(call: &Call, scoped: &fava::Scoped) -> Result<Value, Failure> {
    let filters = call.convert(0, convert::filters)?;
    Ok(native!(
        SubscribeBuilder,
        Box::new(Subscribing {
            scoped: scoped.clone(),
            filters,
            options: CollectOptions::default(),
        })
    ))
}

/// `publish` on a `Scoped`, shared by `Fava` (its default scope) and `Scoped`.
fn publish_on(call: &Call, scoped: &fava::Scoped) -> Result<Value, Failure> {
    let event = call.event(0)?.clone();
    Ok(native!(
        PublishBuilder,
        Box::new(scoped.publish(Arc::new(event)))
    ))
}

fn publish_builder_type() -> TypeBinding {
    TypeBinding {
        name: "PublishBuilder",
        widget: None,
        functions: vec![Function::sync(
            "start",
            Some(Receiver::Value),
            params![],
            "pub fn start(self) -> Result<PublicationId, PublishError>",
            "Starts publishing the event to the scope's destinations; an unsigned event is signed by the scope's signer. Nothing is published before `.start()`.",
            |call| {
                this!(call, PublishBuilder)
                    .clone()
                    .start()
                    .map(|id| native!(PublicationId, id))
                    .map_err(|error| Failure::call(&error))
            },
        )],
    }
}

fn scoped_type() -> TypeBinding {
    TypeBinding {
        name: "Scoped",
        widget: None,
        functions: vec![
            Function::sync(
                "session",
                Some(Receiver::Ref),
                params![],
                "pub fn session(&self) -> Option<Session>",
                "This handle's session, shown as its public key; null when it has none.",
                |call| {
                    Ok(this!(call, Scoped)
                        .session()
                        .map_or(Value::Null, |session| {
                            native!(PublicKey, session.public_key())
                        }))
                },
            ),
            Function::sync(
                "signer",
                Some(Receiver::Ref),
                params![],
                "pub fn signer(&self) -> Option<&Arc<dyn Signer>>",
                "This handle's signer, shown as its public key; null for a read-only scope.",
                |call| {
                    Ok(this!(call, Scoped).signer().map_or(Value::Null, |signer| {
                        native!(PublicKey, signer.public_key())
                    }))
                },
            ),
            Function::sync(
                "query",
                Some(Receiver::Ref),
                params![("filters", "impl Into<FilterInput>")],
                "pub fn query(&self, filters: impl Into<FilterInput>) -> Vec<Arc<Event>>",
                "The known events matching any of filters under this scope's relay admission. Requests no relay work.",
                |call| {
                    let filters = call.convert(0, convert::filters)?;
                    Ok(Value::List(
                        this!(call, Scoped)
                            .query(fixed(filters))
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
                "A SubscribeBuilder for the filters; `.start()` starts the live subscription. Nothing runs before `.start()`.",
                |call| subscribe_on(&call, this!(call, Scoped)),
            ),
            Function::sync(
                "publish",
                Some(Receiver::Ref),
                params![("event", "Arc<Event>")],
                "pub fn publish(&self, event: Arc<Event>) -> PublishBuilder",
                "A PublishBuilder for the event; `.start()` starts publishing it to this scope's destinations, signing an unsigned event with this scope's signer. Nothing runs before `.start()`.",
                |call| publish_on(&call, this!(call, Scoped)),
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
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(self, session: impl Into<Session>) -> Self",
                "Sets the session operations act as: a signer (it signs), or a public key (read-only).",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_session(session)
                    ))
                },
            ),
            Function::sync(
                "clear_session",
                Some(Receiver::Value),
                params![],
                "pub fn clear_session(self) -> Self",
                "Removes the outer scope's session, leaving none.",
                |call| Ok(native!(Scope, this!(call, Scope).clone().clear_session())),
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
                "session",
                Some(Receiver::Ref),
                params![],
                "pub fn session(&self) -> Setting<&Session>",
                "The session this scope sets, inherits or clears, shown as its public key.",
                |call| {
                    Ok(setting(this!(call, Scope).session(), |session| {
                        json!(session.public_key().to_hex())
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
