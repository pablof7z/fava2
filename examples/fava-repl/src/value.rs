//! Values (`docs/specs/e2e-apps.md`, A68): plain data, or a value of a Rust type the bindings
//! know, rendered as one JSON value.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use fava::{Fava, Filter, RelayRequest, Subscription};
use fava_event_builder::EventBuilder;
use fava_live::{Changes, Live};
use fava_nip19::Nip19;
use fava_primitives::{Event, PublicKey};
use fava_publications::{PublicationId, PublicationRecord, PublicationState};
use fava_relay::{
    Connection, Relay, RelayAuthState, RelaySubscription, ReqProgress, ReqState,
};
use fava_relay_pools::FavaRelayPools;
use fava_router_app::AppRouter;
use fava_router_fallback::FallbackRouter;
use fava_router_outbox::OutboxRouter;
use fava_signer_local::LocalSigner;
use serde_json::{Map, Number, json};

use crate::bindings::Ending;
use crate::collect::{Conversation, Heard, Subscribing};
use crate::query::{Latest, Mapping, Query, Sorted, Started, StartedLatest};
use crate::widget::{Drawing, Widget};

/// A variable's value.
#[derive(Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Number(Number),
    Text(String),
    List(Vec<Value>),
    Object(BTreeMap<String, Value>),
    /// An explicit `ref!` path, resolved by presentation consumers.
    Reference(crate::engine::BindingReference),
    /// A value of a Rust type with bindings.
    Native(Native),
}

/// A subscription and the events the REPL's collector gathered for it: what
/// `Fava::subscribe` returns here (A74).
pub struct Collected {
    pub(crate) subscription: Subscription,
    pub(crate) events: Live<Arc<[Arc<Event>]>>,
    /// What the subscription's relays said, as its callbacks heard it.
    pub(crate) conversation: Arc<Conversation>,
    /// Tells the subscription's card that this value dropped, and what it last showed.
    pub(crate) ending: Arc<Ending>,
}

impl Drop for Collected {
    fn drop(&mut self) {
        self.ending
            .finish(&self.subscription, &self.events, &self.conversation);
    }
}

impl Collected {
    /// Wraps a subscription with the collection its `on_change` callback fills and the record
    /// its other callbacks fill.
    pub fn new(
        subscription: Subscription,
        events: Live<Arc<[Arc<Event>]>>,
        conversation: Arc<Conversation>,
    ) -> Self {
        Self {
            subscription,
            events,
            conversation,
            ending: Arc::new(Ending::new()),
        }
    }

    fn events_view(&self) -> LiveView {
        LiveView::new(self.events.clone(), events_value)
    }
}

fn events_value(events: &Arc<[Arc<Event>]>) -> Value {
    Value::List(
        events
            .iter()
            .map(|event| Value::Native(Native::Event(Box::new(event.as_ref().clone()))))
            .collect(),
    )
}

/// A `Live<T>` as the value it currently holds (A68): reading it gives that `T`, and
/// `wait!` waits for it to change (A71).
#[derive(Clone)]
pub struct LiveView {
    watch: Arc<dyn Fn() -> Vec<Changes> + Send + Sync>,
    read: Arc<dyn Fn() -> Value + Send + Sync>,
    /// The `Live<T>` itself, so a call that takes a `Live` (a filter's `authors`, `follows`) gets
    /// the live value and not what it holds now.
    live: Option<Arc<dyn Any + Send + Sync>>,
    /// A widget attached directly to this view, for values whose current snapshot can be `Null`
    /// or needs per-instance context.
    widget: Option<Arc<dyn Drawing>>,
}

impl LiveView {
    /// The view of `live`, which `read` turns into a value each time it is read.
    pub fn new<T: Send + Sync + 'static>(
        live: Live<T>,
        read: impl Fn(&T) -> Value + Send + Sync + 'static,
    ) -> Self {
        let watched = live.clone();
        let typed: Arc<dyn Any + Send + Sync> = Arc::new(live.clone());
        Self {
            watch: Arc::new(move || vec![watched.changes()]),
            read: Arc::new(move || read(&live.snapshot())),
            live: Some(typed),
            widget: None,
        }
    }

    /// The `Live<T>` this view shows, when it shows one of that type.
    pub(crate) fn live<T: Send + Sync + 'static>(&self) -> Option<Live<T>> {
        self.live.as_ref()?.downcast_ref::<Live<T>>().cloned()
    }

    /// A presentation read on data wakes, with its wake cursors supplied separately.
    /// The read may capture a plain frame from a resource held elsewhere.
    pub(crate) fn changing(
        read: impl Fn() -> Value + Send + Sync + 'static,
        watch: impl Fn() -> Vec<Changes> + Send + Sync + 'static,
    ) -> Self {
        Self {
            watch: Arc::new(watch),
            read: Arc::new(read),
            live: None,
            widget: None,
        }
    }

    /// Attaches a widget directly to this live view.
    #[must_use]
    pub fn with_widget(mut self, widget: impl Widget) -> Self {
        self.widget = Some(Arc::new(widget));
        self
    }

    /// The widget attached directly to this live view, if any.
    pub(crate) fn widget(&self) -> Option<Arc<dyn Drawing>> {
        self.widget.clone()
    }

    /// Also wakes `wait!` for the changes of values nested in this one, such as each relay's
    /// own `Live` fields. `more` returns their cursors.
    #[must_use]
    pub fn also_watching(self, more: impl Fn() -> Vec<Changes> + Send + Sync + 'static) -> Self {
        let first = self.watch;
        Self {
            watch: Arc::new(move || {
                let mut all = first();
                all.extend(more());
                all
            }),
            read: self.read,
            live: self.live,
            widget: self.widget,
        }
    }

    /// The current value.
    pub fn read(&self) -> Value {
        (self.read)()
    }

    /// New cursors that wake on the next change of what this view shows.
    pub(crate) fn changes(&self) -> Vec<Changes> {
        (self.watch)()
    }
}

/// A Rust value an app's module defines, with the views the REPL needs of it. Its methods are
/// the app's `TypeBinding` of the same `type_name`.
pub trait AppObject: Send + Sync + 'static {
    /// The Rust type's name, as help and errors name it.
    fn type_name(&self) -> &'static str;
    /// Whether the bound Rust value is cloned when a line takes it by value.
    fn is_clone(&self) -> bool {
        true
    }
    /// The value as one JSON value.
    fn render(&self) -> serde_json::Value;
    /// Optional single-line human summary used by generic list widgets such as `ValueSubscriptionCard`.
    fn summary_line(&self) -> Option<String> {
        None
    }
    /// `.name`: the Rust value of a public field, if the type has one by that name; else
    /// the field of the rendering is read.
    fn field(&self, _name: &str) -> Option<Value> {
        None
    }
    /// Cursors that wake when the value changes, for `wait!`.
    fn watch(&self) -> Vec<Changes> {
        Vec::new()
    }
    /// The event builder the Rust type converts into (`From<T> for EventBuilder`), if it does,
    /// so a call that takes `impl Into<EventBuilder>` takes it.
    fn builder(&self) -> Option<fava_event_builder::EventBuilder> {
        None
    }
    fn as_any(&self) -> &dyn Any;
}

/// The Rust types the bindings carry. A type that is `Clone` is cloned where Rust clones it;
/// one that is not is moved (A69).
#[derive(Clone)]
pub enum Native {
    Fava(Fava),
    PublicKey(PublicKey),
    Signer(LocalSigner),
    Builder(Box<EventBuilder>),
    Event(Box<Event>),
    Nip19(Nip19),
    /// `fava::SubscribeBuilder`: `.start()` attaches the REPL's collector.
    SubscribeBuilder(Box<Subscribing>),
    /// `fava::Filter`: fields that may be `Live`. A copy shares its fields, as Rust's does.
    Filter(Filter),
    /// `fava::PublishBuilder`: `.start()` starts the publication.
    PublishBuilder(Box<fava::PublishBuilder>),
    /// `fava::QueryBuilder`: `.get()` reads the events.
    QueryBuilder(Box<fava::QueryBuilder>),
    /// `fava::Subscription` with the events the REPL collected for it. Not `Clone`: it is moved.
    Subscription(Arc<Collected>),
    /// `fava::LiveQuery`: a query whose result goes into a filter field.
    LiveQuery(Query),
    /// `fava::ValueSubscription`: a started `LiveQuery`. Not `Clone`: it is moved.
    ValueSubscription(Started),
    /// `fava::SortedQuery`: a `LiveQuery` with an order, for `.start()`.
    SortedQuery(Sorted),
    /// `fava::LatestQuery`: a lazy single-entity read, for `.start()`.
    LatestQuery(Latest),
    /// `fava::LatestSubscription`: a started `LatestQuery`. Not `Clone`: it is moved.
    LatestSubscription(StartedLatest),
    /// A Rust function by name (`public_keys`), which `flat_map` takes.
    Mapping(Mapping),
    /// A `fava::By` variant (`By::Count`), which `sorted` takes.
    Order(fava::By),
    Live(LiveView),
    RelayPools(FavaRelayPools),
    /// What `FavaRelayPools::relays` holds.
    RelayList(Arc<[Relay]>),
    Relay(Relay),
    PublicationId(PublicationId),
    PublicationState(PublicationState),
    PublicationRecord(PublicationRecord),
    OutboxRouter(OutboxRouter),
    AppRouter(AppRouter),
    FallbackRouter(FallbackRouter),
    /// An interactive side-by-side REPL pane created by `pane!()`.
    Pane(crate::pane::PaneHandle),
    /// A type an app's module defines.
    App(Arc<dyn AppObject>),
}

impl Native {
    /// The Rust type's name, as help and errors name it.
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Self::Fava(_) => "Fava",
            Self::PublicKey(_) => "PublicKey",
            Self::Signer(_) => "LocalSigner",
            Self::Builder(_) => "EventBuilder",
            Self::Event(_) => "Event",
            Self::Nip19(_) => "Nip19",
            Self::SubscribeBuilder(_) => "SubscribeBuilder",
            Self::Filter(_) => "Filter",
            Self::PublishBuilder(_) => "PublishBuilder",
            Self::QueryBuilder(_) => "QueryBuilder",
            Self::Subscription(_) => "Subscription",
            Self::LiveQuery(_) => "LiveQuery",
            Self::ValueSubscription(_) => "ValueSubscription",
            Self::SortedQuery(_) => "SortedQuery",
            Self::LatestQuery(_) => "LatestQuery",
            Self::LatestSubscription(_) => "LatestSubscription",
            Self::Mapping(_) => "Function",
            Self::Order(_) => "By",
            Self::Live(_) => "Live",
            Self::RelayPools(_) => "FavaRelayPools",
            Self::RelayList(_) => "RelayList",
            Self::Relay(_) => "Relay",
            Self::PublicationId(_) => "PublicationId",
            Self::PublicationState(_) => "PublicationState",
            Self::PublicationRecord(_) => "PublicationRecord",
            Self::OutboxRouter(_) => "OutboxRouter",
            Self::AppRouter(_) => "AppRouter",
            Self::FallbackRouter(_) => "FallbackRouter",
            Self::Pane(_) => "Pane",
            Self::App(object) => object.type_name(),
        }
    }

    /// Whether Rust would copy this value where a call takes it by value.
    pub(crate) fn is_clone(&self) -> bool {
        match self {
            Self::Subscription(_) | Self::ValueSubscription(_) | Self::LatestSubscription(_) => {
                false
            }
            Self::App(object) => object.is_clone(),
            _ => true,
        }
    }

    /// Cursors that wake when something this value shows changes (A71).
    pub(crate) fn watch(&self) -> Vec<Changes> {
        match self {
            Self::Live(view) => view.changes(),
            Self::Subscription(collected) => {
                vec![collected.events.changes(), collected.conversation.changes()]
            }
            Self::ValueSubscription(started) => started.changes(),
            Self::LatestSubscription(started) => started.changes(),
            Self::Relay(relay) => relay_changes(relay),
            Self::App(object) => object.watch(),
            _ => Vec::new(),
        }
    }

    /// `.name` (A68): the Rust value of a public field where the type has one and the REPL
    /// binds the field's type (`Event::pubkey` is a `PublicKey`, so `$e.pubkey.to_hex()` calls
    /// a method on it); else the field of the rendering. The other public fields of `Event`
    /// (`id`, `created_at`, `kind`, `tags`, `content`, `sig`) are of types with no binding, so
    /// they read as they print. A `Live` reads the field of its current value.
    fn field(&self, name: &str) -> Result<Value, String> {
        match (self, name) {
            (Self::Event(event), "pubkey") => {
                return Ok(Value::Native(Self::PublicKey(event.pubkey)));
            }
            (Self::PublicationState(state), "record") => {
                return Ok(Value::Native(Self::PublicationRecord(state.record.clone())));
            }
            (Self::PublicationRecord(record), "id") => {
                return Ok(Value::Native(Self::PublicationId(record.id)));
            }
            (Self::PublicationRecord(record), "event") => {
                return Ok(Value::Native(Self::Event(Box::new(
                    record.event.as_ref().clone(),
                ))));
            }
            (Self::Subscription(collected), "events") => {
                return Ok(Value::Native(Self::Live(collected.events_view())));
            }
            (Self::ValueSubscription(started), "live") => {
                return Ok(Value::Native(Self::Live(started.view())));
            }
            (Self::ValueSubscription(started), "set") => {
                return Ok(Value::Native(Self::Live(started.set_view())));
            }
            (Self::LatestSubscription(started), "live") => {
                return Ok(Value::Native(Self::Live(started.view())));
            }
            (Self::Subscription(collected), "event_count") => {
                return Ok(Value::Number(collected.events.snapshot().len().into()));
            }
            (Self::Live(view), _) => return view.read().field(name),
            (Self::Pane(pane), "title") => {
                return Ok(Value::Text(pane.title().to_owned()));
            }
            (Self::App(object), _) => {
                if let Some(value) = object.field(name) {
                    return Ok(value);
                }
            }
            _ => {}
        }
        Value::from_json(self.render())
            .field(name)
            .map_err(|_| format!("{} has no field `{name}`", self.type_name()))
    }

    /// The value as one JSON value. A `PublicKey` is its hex and a `LocalSigner` its private key
    /// in hex, whether the line's whole value or inside another value.
    fn render(&self) -> serde_json::Value {
        match self {
            Self::Subscription(collected) => json!({
                "heard": heard_json(&collected.conversation.heard()),
                "event_count": collected.events.snapshot().len(),
                "events": events_value(&collected.events.snapshot()).to_json(),
            }),
            Self::SubscribeBuilder(builder) => json!({
                "filters": builder.filters(),
                "skip_cache": builder.skips_cache(),
                "accepted_staleness": builder.staleness().map(|age| age.as_secs()),
                "groupable": builder.is_groupable(),
                "close_on_eose": builder.closes_on_eose(),
            }),
            Self::Filter(filter) => json!([fava::snapshot(filter)]),
            Self::LiveQuery(_) => json!("LiveQuery"),
            Self::SortedQuery(_) => json!("SortedQuery"),
            Self::LatestQuery(_) => json!("LatestQuery"),
            Self::LatestSubscription(started) => json!({
                "live": started.view().read().to_json(),
            }),
            Self::Mapping(_) => json!("fn"),
            Self::Order(by) => json!(format!("{by:?}")),
            Self::ValueSubscription(started) => json!({
                "live": started.view().read().to_json(),
            }),
            Self::PublishBuilder(_) => json!("PublishBuilder"),
            Self::QueryBuilder(_) => json!("QueryBuilder"),
            Self::Live(view) => view.read().to_json(),
            Self::RelayPools(_) => json!("FavaRelayPools"),
            Self::RelayList(relays) => relay_list_json(relays),
            Self::Relay(_) => json!("Relay"),
            Self::PublicationId(id) => serde_json::to_value(id).expect("an id serializes"),
            Self::PublicationState(state) => {
                serde_json::to_value(state).expect("a publication state serializes")
            }
            Self::PublicationRecord(record) => {
                serde_json::to_value(record).expect("a publication record serializes")
            }
            Self::OutboxRouter(_) => json!("OutboxRouter"),
            Self::AppRouter(app) => json!(format!("{app:?}")),
            Self::Nip19(value) => crate::bindings::render_nip19(value),
            Self::FallbackRouter(_) => json!("FallbackRouter"),
            Self::Pane(pane) => json!({ "pane": pane.title() }),
            Self::App(object) => object.render(),
            _ => self.render_fava(),
        }
    }

    fn render_fava(&self) -> serde_json::Value {
        match self {
            Self::Fava(_) => json!("Fava"),
            Self::PublicKey(key) => json!(key.to_hex()),
            Self::Signer(signer) => json!(hex(&signer.private_key_bytes())),
            Self::Builder(builder) => serde_json::to_value(builder).expect("a draft serializes"),
            Self::Event(event) => serde_json::to_value(event).expect("an event serializes"),
            _ => unreachable!("rendered by `render`"),
        }
    }
}

/// What a subscription's relays said: `eose` (relays whose request reached EOSE), `closed`
/// (relay URL to its `CLOSED` message), `skipped` (relays not asked) and `events_seen`.
pub(crate) fn heard_json(heard: &Heard) -> serde_json::Value {
    json!({
        "eose": heard.eose.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "closed": heard
            .closed
            .iter()
            .map(|(relay, message)| (relay.to_string(), json!(message)))
            .collect::<Map<_, _>>(),
        "skipped": heard.skipped.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "events_seen": heard.events_seen,
    })
}

/// `ReqProgress` with its `ReqState` externally tagged.
pub(crate) fn progress_json(progress: &ReqProgress) -> serde_json::Value {
    let state = match &progress.state {
        ReqState::Pending => json!("Pending"),
        ReqState::Active => json!("Active"),
        ReqState::Closed(message) => json!({ "Closed": message }),
    };
    json!({ "state": state, "eose": progress.eose })
}

/// A `Connection` as the name of its variant.
pub(crate) fn connection_name(connection: Connection) -> &'static str {
    match connection {
        Connection::Disconnected => "Disconnected",
        Connection::Connecting => "Connecting",
        Connection::Connected => "Connected",
        Connection::Retrying => "Retrying",
    }
}

/// One `RelayRequest`: the relay's URL and the status of the connection holding the REQ, the
/// filters sent to it and the REQ's progress.
pub(crate) fn request_json(request: &RelayRequest) -> serde_json::Value {
    json!({
        "relay": request.relay.url().to_string(),
        "connection": connection_name(*request.relay.connection().snapshot()),
        "connect_error": request
            .relay
            .connect_error()
            .snapshot()
            .as_ref()
            .as_ref()
            .map(ToString::to_string),
        "filters": serde_json::to_value(&*request.filters).expect("filters serialize"),
        "progress": progress_json(&request.progress.snapshot()),
    })
}

/// One `RelaySubscription`: a REQ on a relay's wire.
pub(crate) fn relay_subscription_json(subscription: &RelaySubscription) -> serde_json::Value {
    json!({
        "id": subscription.id,
        "filters": serde_json::to_value(&subscription.filters).expect("filters serialize"),
        "holders": subscription.holders,
        "progress": progress_json(&subscription.progress),
    })
}

/// `RelayAuthState` externally tagged, matching `ReqState`.
pub(crate) fn auth_state_json(state: &RelayAuthState) -> serde_json::Value {
    match state {
        RelayAuthState::Unauthenticated => json!("Unauthenticated"),
        RelayAuthState::Requested => json!("Requested"),
        RelayAuthState::Authenticating(pubkey) => json!({ "Authenticating": pubkey.to_hex() }),
        RelayAuthState::Authenticated(pubkey) => json!({ "Authenticated": pubkey.to_hex() }),
        RelayAuthState::Rejected(reason) => json!({ "Rejected": reason }),
    }
}

/// Cursors that wake when a relay's connection, last connection error, authentication state or
/// REQs change. Not its NIP-11 document: asking for that starts a fetch.
pub(crate) fn relay_changes(relay: &Relay) -> Vec<Changes> {
    vec![
        relay.connection().changes(),
        relay.connect_error().changes(),
        relay.authentication().changes(),
        relay.subscriptions().changes(),
    ]
}

/// A pool's relays as a list, ordered as the pool orders them: each relay's URL, its connection
/// state, why its last connection attempt failed, its authentication state, and its REQs.
fn relay_list_json(relays: &[Relay]) -> serde_json::Value {
    relays
        .iter()
        .map(|relay| {
            json!({
                "relay": relay.url().to_string(),
                "connection": connection_name(*relay.connection().snapshot()),
                "connect_error": relay
                    .connect_error()
                    .snapshot()
                    .as_ref()
                    .as_ref()
                    .map(ToString::to_string),
                "authentication": auth_state_json(&relay.authentication().snapshot()),
                "subscriptions": relay
                    .subscriptions()
                    .snapshot()
                    .iter()
                    .map(relay_subscription_json)
                    .collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl std::fmt::Debug for Value {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.to_json())
    }
}

impl Value {
    /// Whether Rust would copy this value where a call or an array takes it by value: a list
    /// or object holding a value that is not `Clone` is itself moved.
    pub(crate) fn is_clone(&self) -> bool {
        match self {
            Self::Native(native) => native.is_clone(),
            Self::List(items) => items.iter().all(Self::is_clone),
            Self::Object(members) => members.values().all(Self::is_clone),
            _ => true,
        }
    }

    pub fn from_json(value: serde_json::Value) -> Self {
        match value {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(value),
            serde_json::Value::Number(number) => Self::Number(number),
            serde_json::Value::String(text) => Self::Text(text),
            serde_json::Value::Array(items) => {
                Self::List(items.into_iter().map(Self::from_json).collect())
            }
            serde_json::Value::Object(members) => Self::Object(
                members
                    .into_iter()
                    .map(|(key, value)| (key, Self::from_json(value)))
                    .collect(),
            ),
        }
    }

    /// The value as it prints (A14); `assert_eq!` compares the same JSON.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(value) => (*value).into(),
            Self::Number(number) => serde_json::Value::Number(number.clone()),
            Self::Text(text) => text.as_str().into(),
            Self::List(items) => items.iter().map(Self::to_json).collect(),
            Self::Object(members) => serde_json::Value::Object(
                members
                    .iter()
                    .map(|(key, value)| (key.clone(), value.to_json()))
                    .collect::<Map<_, _>>(),
            ),
            Self::Native(native) => native.render(),
            Self::Reference(reference) => reference.expression().into(),
        }
    }

    /// The text an interpolation inserts: text as it is, a public key as hex, a signer as its
    /// private key in hex (what each prints), anything else as one line of JSON.
    pub(crate) fn interpolated(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Native(Native::PublicKey(key)) => key.to_hex(),
            Self::Native(Native::Signer(signer)) => hex(&signer.private_key_bytes()),
            other => other.to_json().to_string(),
        }
    }

    /// The Rust type's name, or the JSON kind of plain data.
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "a boolean",
            Self::Number(_) => "a number",
            Self::Text(_) => "text",
            Self::List(_) => "a list",
            Self::Object(_) => "an object",
            Self::Native(native) => native.type_name(),
            Self::Reference(_) => "a binding reference",
        }
    }

    /// The Rust receiver name used by registered methods. Plain lists bind as `Vec`; their
    /// element conversion remains with the module providing the method.
    pub(crate) fn method_type_name(&self) -> Option<&'static str> {
        match self {
            Self::Native(native) => Some(native.type_name()),
            Self::List(_) => Some("Vec"),
            _ => None,
        }
    }

    /// `.name`, `.N` and `.count` (A68, A50).
    pub(crate) fn field(&self, name: &str) -> Result<Self, String> {
        match self {
            Self::Object(members) => match members.get(name) {
                Some(member) => Ok(member.clone()),
                None if name == "count" => Ok(Self::Number(members.len().into())),
                None => Err(format!("{} has no field `{name}`", self.type_name())),
            },
            Self::List(items) if name == "count" => Ok(Self::Number(items.len().into())),
            Self::List(items) => {
                let position: usize = name.parse().map_err(|_| {
                    format!("a list has no field `{name}`; `{name}` is not a position")
                })?;
                items.get(position).cloned().ok_or_else(|| {
                    format!(
                        "`{position}` is past the end: the list has {} items",
                        items.len()
                    )
                })
            }
            Self::Native(native) => native.field(name),
            other => Err(format!("{} has no field `{name}`", other.type_name())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava::Signer;
    use fava_event_builder::Draft;

    #[test]
    fn a_public_key_prints_hex_and_has_no_fields() {
        let key = LocalSigner::generate().public_key();
        let alone = Value::Native(Native::PublicKey(key));
        assert_eq!(alone.to_json(), json!(key.to_hex()));
        let inside = Value::List(vec![alone.clone()]);
        assert_eq!(inside.to_json(), json!([key.to_hex()]));
        assert_eq!(alone.interpolated(), key.to_hex());
        assert!(alone.field("pubkey").is_err());
        assert!(alone.field("npub").is_err());
    }

    #[test]
    fn a_signer_prints_its_private_key_and_has_no_fields() {
        let signer = LocalSigner::generate();
        let hex_key = hex(&signer.private_key_bytes());
        let value = Value::Native(Native::Signer(signer));
        assert_eq!(value.to_json(), json!(hex_key));
        assert_eq!(value.interpolated(), hex_key);
        for name in ["private_key", "public_key", "nsec", "npub"] {
            assert!(value.field(name).is_err(), "{name}");
        }
    }

    #[test]
    fn fields_index_and_count() {
        let list = Value::from_json(json!({ "a": [1, [2, 3]] }));
        let a = list.field("a").unwrap();
        assert_eq!(a.field("count").unwrap().to_json(), json!(2));
        assert_eq!(
            a.field("1").unwrap().field("0").unwrap().to_json(),
            json!(2)
        );
        assert!(a.field("2").unwrap_err().contains("past the end"));
        assert!(list.field("b").is_err());
        let object = Value::from_json(json!({ "ws://r/": 1, "ws://s/": 2 }));
        assert_eq!(object.field("count").unwrap().to_json(), json!(2));
        assert!(Value::Text("x".into()).field("y").is_err());
    }

    #[test]
    fn an_unsigned_event_prints_a_null_signature() {
        let event = EventBuilder::new()
            .kind(1)
            .finalize(PublicKey::from_byte_array([1; 32]));
        let value = Value::Native(Native::Event(Box::new(event.unwrap())));
        assert_eq!(value.to_json()["sig"], serde_json::Value::Null);
    }

    #[test]
    fn auth_state_json_renders_every_variant() {
        let pk = PublicKey::from_byte_array([0xab; 32]);
        assert_eq!(
            auth_state_json(&RelayAuthState::Unauthenticated),
            json!("Unauthenticated")
        );
        assert_eq!(
            auth_state_json(&RelayAuthState::Requested),
            json!("Requested")
        );
        assert_eq!(
            auth_state_json(&RelayAuthState::Authenticating(pk)),
            json!({ "Authenticating": pk.to_hex() })
        );
        assert_eq!(
            auth_state_json(&RelayAuthState::Authenticated(pk)),
            json!({ "Authenticated": pk.to_hex() })
        );
        assert_eq!(
            auth_state_json(&RelayAuthState::Rejected("denied".into())),
            json!({ "Rejected": "denied" })
        );
    }

    #[tokio::test]
    async fn relay_list_json_includes_authentication_for_multiple_sockets_per_url() {
        let transport = Arc::new(fava_transport_mock::MockTransport::new());
        let input = fava_event_model::EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        };
        let pool = FavaRelayPools::builder(transport).build(input);
        let url: fava_primitives::RelayUrl = "wss://relay.example".parse().unwrap();
        let bob = PublicKey::from_byte_array([0x11; 32]);
        let alice = PublicKey::from_byte_array([0x22; 32]);

        let first = pool.relay(url.clone(), Some(bob));
        let _req = first.request(Vec::new(), fava_relay::ReqOptions::default());
        first.set_authentication_for_test(RelayAuthState::Authenticated(bob));
        let _second = pool.relay(url.clone(), Some(alice));

        let relays = pool.relays().snapshot();
        assert_eq!(relays.len(), 2);
        let rendered = Value::Native(Native::RelayList(Arc::clone(&relays))).to_json();
        assert_eq!(rendered.as_array().unwrap().len(), 2);
        assert_eq!(rendered[0]["relay"], json!(url.to_string()));
        assert_eq!(
            rendered[0]["authentication"],
            json!({ "Authenticated": bob.to_hex() })
        );
        assert_eq!(rendered[1]["relay"], json!(url.to_string()));
        assert_eq!(rendered[1]["authentication"], json!("Unauthenticated"));
    }
}
