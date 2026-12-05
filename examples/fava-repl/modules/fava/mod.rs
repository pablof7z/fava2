//! `fava`: `Fava` and the builders of its operations.

use std::num::NonZeroUsize;
use std::sync::Arc;

use fava::{AcceptUserRelays, Decline, Fava, FavaBuilder, Filter, PreparedAuthPolicy};
use fava_primitives::RelayUrl;
use fava_router_app::AppRouter;
use fava_router_fallback::FallbackRouter;
use fava_router_outbox::OutboxRouter;

mod subscription_card;
mod tag_map;
mod transcript;
mod value_subscription_card;

use super::fava_event_store::EventCacheObject;
use super::fava_publications_store_memory::PublicationStoreObject;
use super::fava_relay_pools::PoolBuilderObject;
use super::objects::{
    Once, PreparedAuthPolicyObject, PreparedRouterObject, app, moved_object, prepared_auth_policy,
    take,
};
use super::{native, params, this};
use crate::collect::Subscribing;
use crate::convert;
use crate::module::{Call, Failure, Function, Module, Receiver, TypeBinding};
use crate::query::{Mapping, Query};
use crate::value::{AppObject, Collected, LiveView, Native, Value, request_json};
pub(crate) use subscription_card::{Ending, SubscriptionCard};

pub fn fava() -> Module {
    Module {
        name: "fava",
        extensions: Vec::new(),
        types: vec![
            fava_type(),
            fava_builder_type(),
            TypeBinding::new("PreparedRouter", Vec::new()),
            subscribe_builder_type(),
            publish_builder_type(),
            query_builder_type(),
            subscription_type(),
            filter_type(),
            live_query_type(),
            value_subscription_type(),
            sorted_query_type(),
            latest_query_type(),
            latest_subscription_type(),
            by_type(),
            tag_map::binding(),
            transcript::binding(),
            TypeBinding::new("PreparedAuthPolicy", Vec::new()),
            accept_user_relays_type(),
            decline_type(),
        ],
        functions: Vec::new(),
    }
}

/// `on_relays`, `only_on_relays`, `use_relays` and `with_session`, which `SubscribeBuilder` and
/// `PublishBuilder` chain the same way. `$apply(&builder, change)` returns the builder `change`
/// made of a copy of the receiver.
macro_rules! relay_settings {
    ($variant:ident, $apply:ident) => {
        [
            Function::sync(
                "on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                concat!(
                    "pub fn on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> ",
                    stringify!($variant)
                ),
                "Also uses these relays, in addition to the destinations routers choose. Ignored when only_on_relays is set.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        $variant,
                        $apply(this!(call, $variant), move |b| b.on_relays(relays))
                    ))
                },
            ),
            Function::sync(
                "only_on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                concat!(
                    "pub fn only_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> ",
                    stringify!($variant)
                ),
                "Uses only these relays: routers are not consulted, and reads admit only events one of them accepted or returned.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        $variant,
                        $apply(this!(call, $variant), move |b| b.only_on_relays(relays))
                    ))
                },
            ),
            Function::sync(
                "use_relays",
                Some(Receiver::Value),
                params![("use_relays", "bool")],
                concat!("pub fn use_relays(self, use_relays: bool) -> ", stringify!($variant)),
                "Turns relay work on or off for this operation.",
                |call| {
                    let use_relays = call.convert(0, convert::boolean)?;
                    Ok(native!(
                        $variant,
                        $apply(this!(call, $variant), move |b| b.use_relays(use_relays))
                    ))
                },
            ),
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                concat!(
                    "pub fn with_session(self, session: impl Into<Session>) -> ",
                    stringify!($variant)
                ),
                "Runs the operation as this session instead of the logged-in one: a signer (it signs), or a public key (read-only).",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    Ok(native!(
                        $variant,
                        $apply(this!(call, $variant), move |b| b.with_session(session))
                    ))
                },
            ),
        ]
    };
}

fn change_subscribe(
    builder: &Subscribing,
    change: impl FnOnce(fava::SubscribeBuilder) -> fava::SubscribeBuilder,
) -> Subscribing {
    builder.with(change)
}

fn change_publish(
    builder: &fava::PublishBuilder,
    change: impl FnOnce(fava::PublishBuilder) -> fava::PublishBuilder,
) -> fava::PublishBuilder {
    change(builder.clone())
}

fn subscribe_builder_type() -> TypeBinding {
    let mut functions = Vec::from(relay_settings!(SubscribeBuilder, change_subscribe));
    functions.extend([
        Function::sync(
            "accepted_staleness",
            Some(Receiver::Value),
            params![("accepted_staleness", "Duration")],
            "pub fn accepted_staleness(self, accepted_staleness: Duration) -> Self",
            "A relay whose recent check is at most this many seconds old (fractions allowed) is not asked for the authors of replaceable events that check covers. A relay left with nothing to ask gets no REQ (requests() omits it) and appears in `heard.skipped`.",
            |call| {
                let age = call.convert(0, convert::seconds)?;
                Ok(native!(
                    SubscribeBuilder,
                    this!(call, SubscribeBuilder).accepted_staleness(age)
                ))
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
                Ok(native!(
                    SubscribeBuilder,
                    this!(call, SubscribeBuilder).groupable(groupable)
                ))
            },
        ),
        Function::sync(
            "close_on_eose",
            Some(Receiver::Value),
            params![],
            "pub fn close_on_eose(self) -> Self",
            "Ends each relay's request at that relay's EOSE instead of keeping it open: a relay that answers at once is released without waiting for a slower one, and a relay that answered is not asked again for the same filters. The subscription stays open until `.stop()`.",
            |call| {
                Ok(native!(
                    SubscribeBuilder,
                    this!(call, SubscribeBuilder).close_on_eose()
                ))
            },
        ),
        Function::sync(
            "skip_cache",
            Some(Receiver::Value),
            params![],
            "pub fn skip_cache(self) -> Self",
            "Reads nothing stored, at start or when the filters change: the subscription starts empty and receives every matching event that arrives afterwards, repeats of cached events included. It asks its relays itself (not groupable, no accepted staleness).",
            |call| {
                Ok(native!(
                    SubscribeBuilder,
                    this!(call, SubscribeBuilder).skip_cache()
                ))
            },
        ),
        Function::sync(
            "flat_map",
            Some(Receiver::Value),
            params![("f", "impl Fn(&Event) -> I + Send + Sync + 'static")],
            "pub fn flat_map<V, I>(self, f: impl Fn(&Event) -> I + Send + Sync + 'static) -> LiveQuery<V>",
            "The subscription's events mapped to a set of values, as a query: each event's values, joined (union) over the events it holds, live. `f` is a Rust function named, not called: `ids`, `authors`, `event_ids`, `public_keys`, `identifier` or `followed_keys`. Put the query in a filter field (`authors`, `#p`, `#e`, `#d`) and the subscription that reads the filter runs it under its own session and relay settings; `.start()` it to read the set.",
            |call| {
                let mapping = call.convert(0, convert::mapping)?;
                let builder = this!(call, SubscribeBuilder).builder();
                Ok(native!(
                    LiveQuery,
                    match mapping {
                        Mapping::Keys(f) => Query::keys(builder.flat_map(move |event| f(event))),
                        Mapping::Ids(f) => Query::ids(builder.flat_map(move |event| f(event))),
                        Mapping::Texts(f) => Query::texts(builder.flat_map(move |event| f(event))),
                    }
                ))
            },
        ),
        Function::sync(
            "start",
            Some(Receiver::Value),
            params![],
            "pub fn start(self) -> Subscription",
            "Starts the live subscription. The REPL has no closures, so the callbacks are its collector: the Subscription holds the events collected (`events`, `event_count`) and what its relays said (`heard`: `eose` the relays that sent EOSE, `closed` relay to CLOSED message, `skipped` relays not asked, `events_seen` the EVENT frames seen, repeats included).",
            |call| {
                let (subscription, events, conversation) = this!(call, SubscribeBuilder).start();
                Ok(native!(
                    Subscription,
                    Arc::new(Collected::new(subscription, events, conversation))
                ))
            },
        ),
    ]);
    TypeBinding {
        name: "SubscribeBuilder",
        widget: None,
        functions,
    }
}

fn filter_type() -> TypeBinding {
    TypeBinding {
        name: "Filter",
        widget: None,
        functions: vec![
            Function::sync(
                "new",
                None,
                params![],
                "pub fn new() -> Self",
                "A filter that matches every event. `$fava.subscribe($filter)` and `$fava.query($filter)` read it; its fields may be live.",
                |_| Ok(native!(Filter, Filter::new())),
            ),
            Function::sync(
                "kinds",
                Some(Receiver::Ref),
                params![("kinds", "impl Values<u16>")],
                "pub fn kinds(&self, kinds: impl Values<u16>) -> Self",
                "Accepted kinds: a number, a list of them, or a Live of them. Replaces the earlier kinds, and changes every subscription that reads this filter.",
                |call| {
                    let kinds = call.convert(0, |value| convert::values(value, convert::kind))?;
                    let filter = this!(call, Filter);
                    Ok(native!(Filter, kinds.apply(|parts| filter.kinds(parts))))
                },
            ),
            Function::sync(
                "authors",
                Some(Receiver::Ref),
                params![("authors", "impl Values<PublicKey>")],
                "pub fn authors(&self, authors: impl Values<PublicKey>) -> Self",
                "Accepted authors: a key, a list of keys, or a Live of keys (`$fava.current_pubkey()`) that the filter follows, or a query such as `$fava.follows(..)` that the subscription reading the filter runs under its own session and relay settings: when it changes, every subscription that reads this filter changes its authors, events of an author that left go, and an empty set matches nothing. Replaces the earlier authors.",
                |call| {
                    let authors =
                        call.convert(0, |value| convert::values(value, convert::public_key))?;
                    let filter = this!(call, Filter);
                    Ok(native!(
                        Filter,
                        authors.apply(|parts| filter.authors(parts))
                    ))
                },
            ),
        ],
    }
}

fn live_query_type() -> TypeBinding {
    TypeBinding {
        name: "LiveQuery",
        widget: None,
        functions: vec![
            Function::sync(
                "on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> LiveQuery<V>",
                "Relays to ask in addition to the destinations routers discover, for this query. Ignored when only_on_relays applies.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(LiveQuery, this!(call, LiveQuery).on_relays(relays)))
                },
            ),
            Function::sync(
                "only_on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn only_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> LiveQuery<V>",
                "The only relays to ask, and the only relays whose events the query admits.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        LiveQuery,
                        this!(call, LiveQuery).only_on_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "use_relays",
                Some(Receiver::Value),
                params![("use_relays", "bool")],
                "pub fn use_relays(self, use_relays: bool) -> LiveQuery<V>",
                "Turns relay work on or off for this query.",
                |call| {
                    let use_relays = call.convert(0, convert::boolean)?;
                    Ok(native!(
                        LiveQuery,
                        this!(call, LiveQuery).use_relays(use_relays)
                    ))
                },
            ),
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(self, session: impl Into<Session>) -> LiveQuery<V>",
                "Runs this query as `session` instead of the inherited one.",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    Ok(native!(
                        LiveQuery,
                        this!(call, LiveQuery).with_session(session)
                    ))
                },
            ),
            Function::sync(
                "skip_cache",
                Some(Receiver::Value),
                params![],
                "pub fn skip_cache(self) -> LiveQuery<V>",
                "Reads nothing stored for this query, starting empty and receiving only later arrivals.",
                |call| Ok(native!(LiveQuery, this!(call, LiveQuery).skip_cache())),
            ),
            Function::sync(
                "union",
                Some(Receiver::Value),
                params![("other", "LiveQuery<V>")],
                "pub fn union(self, other: LiveQuery<V>) -> LiveQuery<V>",
                "The native union of two queries of the same value type; every attributed value remains intact.",
                |call| {
                    let other = call.convert(0, |value| match value {
                        Value::Native(Native::LiveQuery(query)) => Ok(query.clone()),
                        _ => Err("expected LiveQuery".to_owned()),
                    })?;
                    Ok(native!(
                        LiveQuery,
                        this!(call, LiveQuery)
                            .union(&other)
                            .map_err(Failure::repl)?
                    ))
                },
            ),
            Function::sync(
                "start",
                Some(Receiver::Value),
                params![],
                "pub fn start(self) -> ValueSubscription<V>",
                "Starts the query to read its set: `.live` is the set, live. Put the query itself in a filter field instead and the subscription that reads the filter starts it, under its own session and relay settings.",
                |call| Ok(native!(ValueSubscription, this!(call, LiveQuery).start())),
            ),
            Function::sync(
                "sorted",
                Some(Receiver::Value),
                params![("by", "By")],
                "pub fn sorted(self, by: By) -> SortedQuery<V>",
                "This query with its values in an order, for `.start()`: `By::Count` (named by the most events first), `By::Newest` (named most recently first) or `By::Oldest` (named first first). Started, it shows as a list of `{ value, events, newest, oldest }`.",
                |call| {
                    let by = call.convert(0, convert::order)?;
                    Ok(native!(SortedQuery, this!(call, LiveQuery).sorted(by)))
                },
            ),
            Function::sync(
                "without",
                Some(Receiver::Value),
                params![("other", "impl Values<V>")],
                "pub fn without(self, other: impl Values<V>) -> LiveQuery<V>",
                "This query's set minus what `other` gives: a query, a Live, a value, or a list mixing them (`$fava.follows($me).without(mutes($me))`). Both run under the same session and relay settings. When the logged-in account changes, the result keeps its last whole set until both parts have read the new account.",
                |call| set_operation(&call, this!(call, LiveQuery), true),
            ),
            Function::sync(
                "intersect",
                Some(Receiver::Value),
                params![("other", "impl Values<V>")],
                "pub fn intersect(self, other: impl Values<V>) -> LiveQuery<V>",
                "This query's set restricted to what `other` gives, with the parts and the behavior of `without`.",
                |call| set_operation(&call, this!(call, LiveQuery), false),
            ),
        ],
    }
}

fn sorted_query_type() -> TypeBinding {
    TypeBinding::new(
        "SortedQuery",
        vec![
            Function::sync(
                "on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> SortedQuery<V>",
                "Also uses these relays for this sorted query, in addition to routers. Ignored when only_on_relays applies.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        SortedQuery,
                        this!(call, SortedQuery).on_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "only_on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn only_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> SortedQuery<V>",
                "Uses only these relays for this sorted query and admits only their events.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        SortedQuery,
                        this!(call, SortedQuery).only_on_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "use_relays",
                Some(Receiver::Value),
                params![("use_relays", "bool")],
                "pub fn use_relays(self, use_relays: bool) -> SortedQuery<V>",
                "Turns relay work on or off for this sorted query.",
                |call| {
                    let use_relays = call.convert(0, convert::boolean)?;
                    Ok(native!(
                        SortedQuery,
                        this!(call, SortedQuery).use_relays(use_relays)
                    ))
                },
            ),
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(self, session: impl Into<Session>) -> SortedQuery<V>",
                "Runs this sorted query as `session` instead of the inherited one.",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    Ok(native!(
                        SortedQuery,
                        this!(call, SortedQuery).with_session(session)
                    ))
                },
            ),
            Function::sync(
                "skip_cache",
                Some(Receiver::Value),
                params![],
                "pub fn skip_cache(self) -> SortedQuery<V>",
                "Reads nothing stored for this sorted query, starting empty and receiving only later arrivals.",
                |call| Ok(native!(SortedQuery, this!(call, SortedQuery).skip_cache())),
            ),
            Function::sync(
                "start",
                Some(Receiver::Value),
                params![],
                "pub fn start(self) -> ValueSubscription<V, Vec<(V, Seen)>>",
                "Starts the query to read its values in order: `.live` is the list, live, each entry `{ value, events, newest, oldest }`.",
                |call| Ok(native!(ValueSubscription, this!(call, SortedQuery).start())),
            ),
        ],
    )
}

fn latest_query_type() -> TypeBinding {
    TypeBinding::new(
        "LatestQuery",
        vec![
            Function::sync(
                "on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> LatestQuery<T>",
                "Also uses these relays, in addition to routers. Ignored when only_on_relays is set.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).on_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "only_on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn only_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> LatestQuery<T>",
                "Uses only these relays and admits only their events.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).only_on_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "use_relays",
                Some(Receiver::Value),
                params![("use_relays", "bool")],
                "pub fn use_relays(self, use_relays: bool) -> LatestQuery<T>",
                "Turns relay work on or off for this read.",
                |call| {
                    let use_relays = call.convert(0, convert::boolean)?;
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).use_relays(use_relays)
                    ))
                },
            ),
            Function::sync(
                "with_session",
                Some(Receiver::Value),
                params![("session", "impl Into<Session>")],
                "pub fn with_session(self, session: impl Into<Session>) -> LatestQuery<T>",
                "Runs this read as `session` instead of the logged-in one.",
                |call| {
                    let session = call.convert(0, convert::session)?;
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).with_session(session)
                    ))
                },
            ),
            Function::sync(
                "skip_cache",
                Some(Receiver::Value),
                params![],
                "pub fn skip_cache(self) -> LatestQuery<T>",
                "Reads nothing stored, starting empty and receiving only later arrivals.",
                |call| Ok(native!(LatestQuery, this!(call, LatestQuery).skip_cache())),
            ),
            Function::sync(
                "close_on_eose",
                Some(Receiver::Value),
                params![],
                "pub fn close_on_eose(self) -> LatestQuery<T>",
                "Ends each relay's request at that relay's EOSE while keeping cache observation open.",
                |call| {
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).close_on_eose()
                    ))
                },
            ),
            Function::sync(
                "accepted_staleness",
                Some(Receiver::Value),
                params![("staleness", "Duration")],
                "pub fn accepted_staleness(self, staleness: Duration) -> LatestQuery<T>",
                "Skips relays whose recent check is at most this many seconds old.",
                |call| {
                    let age = call.convert(0, convert::seconds)?;
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).accepted_staleness(age)
                    ))
                },
            ),
            Function::sync(
                "without_accepted_staleness",
                Some(Receiver::Value),
                params![],
                "pub fn without_accepted_staleness(self) -> LatestQuery<T>",
                "Removes accepted staleness so every relay is asked.",
                |call| {
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).without_accepted_staleness()
                    ))
                },
            ),
            Function::sync(
                "groupable",
                Some(Receiver::Value),
                params![("groupable", "bool")],
                "pub fn groupable(self, groupable: bool) -> LatestQuery<T>",
                "Whether this read's requests may share a relay REQ with equal ones.",
                |call| {
                    let groupable = call.convert(0, convert::boolean)?;
                    Ok(native!(
                        LatestQuery,
                        this!(call, LatestQuery).groupable(groupable)
                    ))
                },
            ),
            Function::sync(
                "start",
                Some(Receiver::Value),
                params![],
                "pub fn start(self) -> LatestSubscription<T>",
                "Starts the single-entity read and returns its handle.",
                |call| {
                    Ok(native!(
                        LatestSubscription,
                        this!(call, LatestQuery).start()
                    ))
                },
            ),
        ],
    )
}

fn latest_subscription_type() -> TypeBinding {
    TypeBinding::new(
        "LatestSubscription",
        vec![
            Function::sync(
                "live",
                Some(Receiver::Ref),
                params![],
                "pub fn live(&self) -> Live<Option<T>>",
                "The live latest projected value. Keeping it keeps the read open even if the subscription handle is dropped.",
                |call| Ok(native!(Live, this!(call, LatestSubscription).view())),
            ),
            Function::sync(
                "requests",
                Some(Receiver::Ref),
                params![],
                "pub fn requests(&self) -> Live<Arc<[RelayRequest]>>",
                "The relay demand this read opened, live.",
                |call| {
                    let requests = this!(call, LatestSubscription).requests();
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
                    ))
                },
            ),
            Function::sync(
                "backfill",
                Some(Receiver::Ref),
                params![],
                "pub fn backfill(&self) -> Live<Backfill>",
                "Initial relay-read progress for a read started with `close_on_eose`.",
                |call| {
                    let backfill = this!(call, LatestSubscription).backfill();
                    Ok(native!(
                        Live,
                        LiveView::new(backfill, |state| Value::Text(format!("{state:?}")))
                    ))
                },
            ),
            Function::sync(
                "close",
                Some(Receiver::Ref),
                params![],
                "pub fn close(&self)",
                "Releases relay demand now while keeping cache observation alive.",
                |call| {
                    this!(call, LatestSubscription).close();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "stop",
                Some(Receiver::Ref),
                params![],
                "pub fn stop(&self)",
                "Ends relay demand and cache observation immediately, even while live() clones remain.",
                |call| {
                    this!(call, LatestSubscription).stop();
                    Ok(Value::Null)
                },
            ),
        ],
    )
}

/// The variants of `By`, which `sorted` takes by name.
fn by_type() -> TypeBinding {
    TypeBinding::new(
        "By",
        vec![
            Function::order(
                "Count",
                "By::Count",
                "Named by the most events first (\"most tagged\"); an event that names a value twice counts once.",
                fava::By::Count,
            ),
            Function::order(
                "Newest",
                "By::Newest",
                "Named most recently first: by the newest `created_at` among the events that name the value.",
                fava::By::Newest,
            ),
            Function::order(
                "Oldest",
                "By::Oldest",
                "Named first first: by the oldest `created_at` among the events that name the value.",
                fava::By::Oldest,
            ),
        ],
    )
}

/// `query.without(other)` or `query.intersect(other)`, `other` converted to the query's value type.
fn set_operation(call: &Call, query: &Query, without: bool) -> Result<Value, Failure> {
    Ok(native!(
        LiveQuery,
        call.convert(0, |value| query.select(value, without))?
    ))
}

fn value_subscription_type() -> TypeBinding {
    TypeBinding {
        name: "ValueSubscription",
        widget: Some(Arc::new(value_subscription_card::ValueSubscriptionCard)),
        functions: vec![
            Function::sync(
                "requests",
                Some(Receiver::Ref),
                params![],
                "pub fn requests(&self) -> Live<Arc<[RelayRequest]>>",
                "The relay demand of the subscriptions that fill the set, live.",
                |call| {
                    let requests = this!(call, ValueSubscription).requests();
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
                    ))
                },
            ),
            Function::sync(
                "close",
                Some(Receiver::Ref),
                params![],
                "pub fn close(&self)",
                "Releases the relay REQs of every query that fills the set, now.",
                |call| {
                    this!(call, ValueSubscription).close();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "stop",
                Some(Receiver::Ref),
                params![],
                "pub fn stop(&self)",
                "Ends every query that fills the set.",
                |call| {
                    this!(call, ValueSubscription).stop();
                    Ok(Value::Null)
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
                "The relay demand this subscription opened: each relay (URL, its connection state, why its last connection attempt failed) and the filters sent to it, with the REQ's progress. Pending progress with a connection other than Connected is a REQ waiting for the relay to come online. Keeping it keeps the subscription alive until it drops, even after close().",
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
                                        request.relay.connection().changes(),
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
            fava_builder(),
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
                "The logged-in key, null when nobody is logged in. It reads as the key now and changes with `log_in` and `log_out`; a filter's `authors` and `follows` follow it.",
                |call| {
                    Ok(native!(
                        Live,
                        LiveView::new(this!(call, Fava).current_pubkey(), |key| key
                            .map_or(Value::Null, |key| native!(PublicKey, key)))
                    ))
                },
            ),
            Function::sync(
                "router",
                Some(Receiver::Ref),
                params![("R", "Router + Clone")],
                "pub fn router<R: Router + Clone>(&self) -> Option<R>",
                "The installed router of type R, named as text: \"AppRouter\", \"OutboxRouter\" or \"FallbackRouter\"; null when none is installed. It is a handle: its relays() are read, and add, remove and set change them.",
                |call| {
                    let name = call.convert(0, convert::text)?;
                    router(this!(call, Fava), &name)
                },
            ),
            Function::sync(
                "query",
                Some(Receiver::Ref),
                params![("filters", "impl Into<Vec<Filter>>")],
                "pub fn query(&self, filters: impl Into<Vec<Filter>>) -> QueryBuilder",
                "A QueryBuilder for the known events matching any of filters; `.get()` reads them, and a statement that ends here reads them too. A query requests no relay work.",
                |call| {
                    let filters = call.convert(0, convert::filter_list)?;
                    Ok(native!(QueryBuilder, this!(call, Fava).query(filters)))
                },
            ),
            Function::sync(
                "subscribe",
                Some(Receiver::Ref),
                params![("filters", "impl Into<Vec<Filter>>")],
                "pub fn subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder",
                "A SubscribeBuilder for the filters; relay settings are chained on it and `.start()` starts the live subscription. Nothing runs before `.start()`.",
                |call| {
                    let filters = call.convert(0, convert::filter_list)?;
                    Ok(native!(
                        SubscribeBuilder,
                        Box::new(Subscribing::new(this!(call, Fava), filters))
                    ))
                },
            ),
            Function::sync(
                "publish",
                Some(Receiver::Ref),
                params![("event", "impl Into<Publishable>")],
                "pub fn publish(&self, event: impl Into<Publishable>) -> PublishBuilder",
                "A PublishBuilder for an EventBuilder or protocol draft, which `.start()` finalizes as the logged-in session (or the one given to with_session), or for an Event, published as it is; an unsigned event is signed by that session's signer. Relay settings are chained on it. Nothing runs before `.start()`.",
                |call| {
                    let event = call.convert(0, convert::publishable)?;
                    Ok(native!(
                        PublishBuilder,
                        Box::new(this!(call, Fava).publish(event))
                    ))
                },
            ),
            Function::sync(
                "publication",
                Some(Receiver::Ref),
                params![("id", "PublicationId")],
                "pub fn publication(&self, id: PublicationId) -> Option<Live<PublicationState>>",
                "The current state of a publication, or null for an unknown id.",
                |call| {
                    let id = call.convert(0, convert::publication_id)?;
                    Ok(this!(call, Fava)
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
                "publications",
                Some(Receiver::Ref),
                params![],
                "pub fn publications(&self) -> Vec<Live<PublicationState>>",
                "Every currently retained publication (restored and in-session), ordered by id.",
                |call| {
                    let list = this!(call, Fava)
                        .publications()
                        .into_iter()
                        .map(|live| {
                            native!(
                                Live,
                                LiveView::new(live, |state| native!(
                                    PublicationState,
                                    state.clone()
                                ))
                            )
                        })
                        .collect();
                    Ok(Value::List(list))
                },
            ),
            Function::sync(
                "stop_publication",
                Some(Receiver::Ref),
                params![("id", "PublicationId")],
                "pub fn stop_publication(&self, id: PublicationId)",
                "Stops this publication's remaining delivery work, keeping its readable progress.",
                |call| {
                    let id = call.convert(0, convert::publication_id)?;
                    this!(call, Fava).stop_publication(id);
                    Ok(Value::Null)
                },
            ),
            Function::asynchronous(
                "decrypt",
                Some(Receiver::Ref),
                params![("event", "&Event")],
                "pub fn decrypt(&self, event: &Event) -> impl Future<Output = Result<Decrypted, EncryptionError>>",
                "Decrypts the event's content for the logged-in session and keeps the original event beside its plaintext.",
                |call| async move {
                    let event = call.event(0)?;
                    this!(call, Fava)
                        .decrypt(event)
                        .await
                        .map(super::primitives::decrypted)
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::asynchronous(
                "sign",
                Some(Receiver::Ref),
                params![("draft", "impl Into<EventBuilder>")],
                "pub fn sign(&self, draft: impl Into<EventBuilder>) -> impl Future<Output = Result<Event, SignError>>",
                "Finalizes the EventBuilder (its explicit fields are kept) or Event (as &Event: a fresh draft, author, creation time, id and signature replaced) as the logged-in signer and returns it signed; NoSigner when nobody, or a read-only session, is logged in.",
                |call| async move {
                    let draft = call.convert(0, convert::draft)?;
                    let signing = this!(call, Fava).sign(draft);
                    signing
                        .await
                        .map(|signed| native!(Event, signed))
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "pool",
                Some(Receiver::Ref),
                params![],
                "pub fn pool(&self) -> FavaRelayPools",
                "The relay pool: every relay fava holds. Reading it creates and connects nothing.",
                |call| Ok(native!(RelayPools, this!(call, Fava).pool())),
            ),
            Function::sync(
                "check_connections",
                Some(Receiver::Ref),
                params![],
                "pub fn check_connections(&self)",
                "Checks every pooled relay connection: probes Connected sockets immediately, cancels backoff on Retrying relays, and does nothing on Disconnected relays.",
                |call| {
                    this!(call, Fava).check_connections();
                    Ok(Value::Null)
                },
            ),
        ],
    }
}

fn publish_builder_type() -> TypeBinding {
    let mut functions = Vec::from(relay_settings!(PublishBuilder, change_publish));
    functions.push(Function::sync(
        "start",
        Some(Receiver::Value),
        params![],
        "pub fn start(self) -> Result<PublicationId, PublishError>",
        "Starts publishing the event to the chained relays plus the routers' destinations; an unsigned event is signed by the session's signer. Nothing is published before `.start()`.",
        |call| {
            this!(call, PublishBuilder)
                .clone()
                .start()
                .map(|id| native!(PublicationId, id))
                .map_err(|error| Failure::call(&error))
        },
    ));
    TypeBinding {
        name: "PublishBuilder",
        widget: None,
        functions,
    }
}

fn query_builder_type() -> TypeBinding {
    TypeBinding {
        name: "QueryBuilder",
        widget: None,
        functions: vec![
            Function::sync(
                "only_on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn only_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> QueryBuilder",
                "Admits only events one of these relays accepted or returned on a REQ.",
                |call| {
                    let relays: Vec<RelayUrl> =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    let builder: fava::QueryBuilder = (**this!(call, QueryBuilder)).clone();
                    Ok(native!(QueryBuilder, builder.only_on_relays(relays)))
                },
            ),
            Function::sync(
                "get",
                Some(Receiver::Value),
                params![],
                "pub fn get(self) -> Result<Vec<Arc<Event>>, CacheError>",
                "The known events matching any of the filters now, newest first. Requests no relay work.",
                |call| {
                    let builder: fava::QueryBuilder = (**this!(call, QueryBuilder)).clone();
                    Ok(Value::List(
                        builder
                            .get()
                            .map_err(|error| Failure::call(&error))?
                            .iter()
                            .map(|event| native!(Event, event.as_ref().clone()))
                            .collect(),
                    ))
                },
            ),
        ],
    }
}

/// `FavaBuilder`: moved through `.routers(...)`, `.auth_policies(...)`, `.recent_check_capacity(...)` and `.build()`.
struct FavaBuilderObject(Once<FavaBuilder>);
moved_object!(FavaBuilderObject, "FavaBuilder");

fn accept_user_relays_type() -> TypeBinding {
    TypeBinding::new(
        "AcceptUserRelays",
        vec![Function::sync(
            "prepare",
            None,
            params![],
            "pub fn prepare() -> PreparedAuthPolicy",
            "Prepares the shipped NIP-42 policy that automatically authenticates to relays listed in the acting account's NIP-65 relay list (kind 10002), and passes otherwise.",
            |_| Ok(prepared_auth_policy(AcceptUserRelays::prepare())),
        )],
    )
}

fn decline_type() -> TypeBinding {
    TypeBinding::new(
        "Decline",
        vec![Function::sync(
            "prepare",
            None,
            params![],
            "pub fn prepare() -> PreparedAuthPolicy",
            "Prepares the shipped NIP-42 policy that declines every authentication challenge.",
            |_| Ok(prepared_auth_policy(PreparedAuthPolicy::from(Decline))),
        )],
    )
}

fn fava_builder_type() -> TypeBinding {
    TypeBinding::new(
        "FavaBuilder",
        vec![
            Function::sync(
                "routers",
                Some(Receiver::Value),
                params![("routers", "impl IntoIterator<Item = PreparedRouter>")],
                "pub fn routers(self, routers: impl IntoIterator<Item = PreparedRouter>) -> Self",
                "Sets the routers to build and install in the order listed (`[]` for none). Consumes the routers.",
                |call| {
                    let routers = call.convert(0, |value| {
                        convert::list(value, |router| {
                            convert::app_object::<PreparedRouterObject>(router, "PreparedRouter")
                        })
                    })?;
                    let builder = take(call.app::<FavaBuilderObject>()?.0.take())?;
                    let routers = routers
                        .into_iter()
                        .map(|router| take(router.0.take()))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(app(FavaBuilderObject(Once::new(builder.routers(routers)))))
                },
            ),
            Function::sync(
                "auth_policies",
                Some(Receiver::Value),
                params![("policies", "impl IntoIterator<Item = PreparedAuthPolicy>")],
                "pub fn auth_policies(self, policies: impl IntoIterator<Item = PreparedAuthPolicy>) -> Self",
                "Sets the NIP-42 authentication policies to evaluate in order when a relay sends AUTH (`[]` for none; default declines all).",
                |call| {
                    let policies = call.convert(0, |value| {
                        convert::list(value, |policy| {
                            convert::app_object::<PreparedAuthPolicyObject>(
                                policy,
                                "PreparedAuthPolicy",
                            )
                            .map(|object| object.0.clone())
                        })
                    })?;
                    let builder = take(call.app::<FavaBuilderObject>()?.0.take())?;
                    Ok(app(FavaBuilderObject(Once::new(
                        builder.auth_policies(policies),
                    ))))
                },
            ),
            Function::sync(
                "recent_check_capacity",
                Some(Receiver::Value),
                params![("capacity", "NonZeroUsize")],
                "pub fn recent_check_capacity(self, capacity: NonZeroUsize) -> Self",
                "Sets how many recent relay checks subscriptions remember (default 100,000 keys).",
                |call| {
                    let capacity = call.convert(0, |value| match value {
                        Value::Number(number) => number
                            .as_u64()
                            .and_then(|number| usize::try_from(number).ok())
                            .and_then(NonZeroUsize::new)
                            .ok_or_else(|| format!("expected a number above 0, got {number}")),
                        other => Err(format!("expected a number, got {}", other.type_name())),
                    })?;
                    let builder = take(call.app::<FavaBuilderObject>()?.0.take())?;
                    Ok(app(FavaBuilderObject(Once::new(
                        builder.recent_check_capacity(capacity),
                    ))))
                },
            ),
            Function::sync(
                "build",
                Some(Receiver::Value),
                params![],
                "pub fn build(self) -> Result<Fava, StoreFailure>",
                "Assembles a Fava: completes the relay pool, builds and installs the routers in the order listed, and starts delivering restored publications. Nobody is logged in.",
                |call| {
                    let builder = take(call.app::<FavaBuilderObject>()?.0.take())?;
                    builder
                        .build()
                        .map(|fava| Value::Native(Native::Fava(fava)))
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    )
}

/// `Fava::builder`, a function of the `fava` module's `Fava`.
pub(super) fn fava_builder() -> Function {
    Function::sync(
        "builder",
        None,
        params![
            ("publication_store", "impl PublicationStore"),
            ("event_cache", "Arc<dyn EventCache>"),
            ("pool", "FavaRelayPoolsBuilder")
        ],
        "pub fn builder(publication_store: impl PublicationStore, event_cache: Arc<dyn EventCache>, pool: FavaRelayPoolsBuilder) -> FavaBuilder",
        "Begins assembling a Fava over this publication store, event cache and relay pool builder. Chain `.routers(...)`, `.auth_policies(...)` or `.recent_check_capacity(...)` and finish with `.build()`. Consumes the pool builder; the event cache can serve another Fava.",
        |call| {
            let store = call
                .app_arg::<PublicationStoreObject>(0, "MemoryPublicationStore")?
                .0
                .clone();
            let cache = Arc::clone(&call.app_arg::<EventCacheObject>(1, "EventStore")?.0);
            let pool = call.app_arg::<PoolBuilderObject>(2, "FavaRelayPoolsBuilder")?;
            let pool = take(pool.0.take())?;
            Ok(app(FavaBuilderObject(Once::new(fava::Fava::builder(
                store, cache, pool,
            )))))
        },
    )
}

/// `Fava::router::<R>()`, `R` named as text: `$fava.router("AppRouter")`. Null when that router
/// is not installed. A name that is not one of the router types is the line's error.
pub(super) fn router(fava: &Fava, name: &str) -> Result<Value, Failure> {
    match name {
        "AppRouter" => Ok(fava
            .router::<AppRouter>()
            .map_or(Value::Null, |router| native!(AppRouter, router))),
        "OutboxRouter" => Ok(fava
            .router::<OutboxRouter>()
            .map_or(Value::Null, |router| native!(OutboxRouter, router))),
        "FallbackRouter" => Ok(fava
            .router::<FallbackRouter>()
            .map_or(Value::Null, |router| native!(FallbackRouter, router))),
        other => Err(Failure::repl(format!(
            "`{other}` is not a router type: AppRouter, OutboxRouter or FallbackRouter"
        ))),
    }
}
