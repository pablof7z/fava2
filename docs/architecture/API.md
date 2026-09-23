# Provisional API
The public Rust shapes an app uses, and which owner answers each call. Names can
still change. This is not a complete symbol list.


## Shared shape: live values
Long-lived state is read through `fava_live::Live<T>`:
```rust
let now: Arc<T> = live.snapshot();   // the current value
let mut changes = live.changes();
changes.changed().await?;            // a wake only: read again
```
A wake carries no value. Readers never replay notifications to learn what is
true. Derived values come from `map`, `zip`, `all` and `fixed`; they are
computed when read and never combine an old input with a new one. See
[fava-live](../../crates/fava-live/README.md).

Subscribing is synchronous and returns at once with the current event level.
Publishing is synchronous: it returns once Publications has stored the
intention. Neither waits for the network. Dropping a `Subscription` releases
its REQs. Dropping a `Publication` handle does not cancel the publication.


## `fava`
`fava` assembles the owners and delegates to them.
```rust
let fava = Fava::new(accounts, events, publications).routers(|fava| {
    Routers::new()
        .with(AppRelays::new([app_relay]))
        .with(RelayHints::new(fava, []))
        .with(Outbox::new(fava, [indexer]))
        .with(Fallback::new([fallback]))
});
let notes = fava.subscribe(Filter::new().kind(Kind::TextNote).author(alice))?;
let publication = fava.publish(EventBuilder::text_note("gm"))?;
```
```rust
impl<P: PublicationStore> Fava<P> {
    fn new(accounts: Accounts, events: Events, publications: Publications<P>) -> Self;
    fn with_transport_and_authentication(
        accounts: Accounts,
        events: Events,
        publications: Publications<P>,
        transport: Arc<dyn Transport>,
        policy: Arc<dyn AuthenticationPolicy>,
    ) -> Self;
    fn routers(self, build: impl FnOnce(&Self) -> Routers) -> Self;

    fn apply(&self, scope: Scope) -> Result<(), ScopeError>;
    fn scoped(&self, scope: Scope) -> Result<FavaHandle<P>, ScopeError>;

    fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError>;
    fn accept(&self, event: Event) -> Result<(), AcceptError>;
    fn watch(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError>;
    fn query(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, EventStoreError>;
    fn count(&self, filters: &[Filter]) -> Result<u64, EventStoreError>;
    fn publish(&self, event: impl Into<EventInput>)
        -> Result<Publication<P>, PublishError>;
    fn sign(&self, event: EventBuilder) -> Result<Event, SignError>;

    fn relays(&self) -> &RelayPool;
    fn accounts(&self) -> Accounts;
    fn publications(&self) -> Publications<P>;
    fn publication(&self, id: PublicationId) -> Option<Publication<P>>;

    fn log_in(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError>;
    fn switch_account(&self, account: PublicKey) -> Result<(), AccountError>;
    fn log_out(&self, account: PublicKey) -> Result<(), AccountError>;
    fn current_account(&self) -> Option<PublicKey>;
    fn can_sign_as(&self, account: PublicKey) -> bool;
    // also: add_account, add_signer, replace_signer, remove_account,
    // select_account, clear_current_account, account_state

    fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static;
}
```
`Fava::new` uses the WebSocket transport and declines every AUTH challenge.
`with_transport_and_authentication` takes another transport and an AUTH
policy; AUTH events are signed through Accounts. `Fava` is cloneable so routers
can retain it. Dropping it does not run `shutdown`; an app calls and awaits
`shutdown` explicitly, or its store and connections remain alive.

The scoped handle snapshots all operation context and exposes the same six
operations as `Fava`:
```rust
let as_alice_on_relay = fava.scoped(Scope {
    account: Update::set(Some(alice)),
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay])),
        ..Default::default()
    },
})?;
as_alice_on_relay.publish(note)?;
let signed = as_alice_on_relay.sign(builder)?;
```
An account override does not change the current account. `sign` returns a
signed event without creating a publication, an accepted event or relay work.
`Fava::apply(scope)?` changes shared defaults atomically; existing handles keep
their prior snapshots. Both entry points reject a resolved
`exclusive_relays` plus enabled-routing combination before returning a handle
or changing any default. Exclusivity with omitted routing resolves to false and
remains valid, as does `on_relays` plus routing.

`fava` re-exports `EventRecord` and `Source` from `fava-events`;
`ScopeError` from `fava-scope`; `Subscription`, `Request`, `LiveFilter`, `Item`,
`Results`, `RelayReply`, `RelayStatus` and `SubscribeError` from `fava-subscriptions`;
`Relay`, `Req`, `ReqState`, `Count`, `Sent` and `RelayDocument` from
`fava-relay`; and `RelayPool` from `fava-relay-pools`.


## `fava-subscriptions`
```rust
pub struct LiveFilter; // a Filter whose set fields may be live
impl From<Filter> for LiveFilter {}
impl LiveFilter {
    pub fn ids(self, ids: Live<BTreeSet<EventId>>) -> Self;
    pub fn authors(self, authors: Live<BTreeSet<PublicKey>>) -> Self;
    pub fn kinds(self, kinds: Live<BTreeSet<Kind>>) -> Self;
    pub fn tag(self, tag: SingleLetterTag, values: Live<BTreeSet<String>>) -> Self;
}

pub struct Request; // filters and event references
impl Request {
    pub fn new(filters: impl IntoIterator<Item = impl Into<LiveFilter>>) -> Self;
    pub fn event_references(self, references: impl IntoIterator<Item = Nip19Event>) -> Self;
}
// Request also comes from a Filter, a LiveFilter, [F; N] or Vec<F>.

impl Subscription {
    pub async fn next(&mut self) -> Option<Item>;
    pub fn live(&self) -> Live<Results>;
    pub fn flat_map<U: Ord + Clone + Send + Sync + 'static, I: IntoIterator<Item = U>>(
        self,
        f: impl Fn(&EventRecord) -> I + Send + Sync + 'static,
    ) -> Live<BTreeSet<U>>;
}

pub enum Item {
    Event(EventRecord),
    Removed(EventId),
    RelayAdded { relay: RelayUrl, filters: Vec<Filter> },
    RelayRemoved(RelayUrl),
    Eose(RelayUrl),
    Closed { relay: RelayUrl, message: String },
}

pub struct Results {
    pub events: imbl::OrdMap<EventId, EventRecord>,
    pub relays: BTreeMap<RelayUrl, RelayReply>,
    pub eose: bool,
    pub error: Option<String>,
}
pub struct RelayReply {
    pub filters: Vec<Filter>,
    pub status: RelayStatus,
    pub eose: bool,
    pub closed: Option<String>,
}
pub enum RelayStatus { WaitingRelay, Asked, Eosed, Closed(String) }

pub enum SubscribeError { Store(String) }
```
`Subscriptions` opens the one event level; `Fava` builds it over Events,
Publications, the relay pool and Routing. Query, count, watch and subscribe all
use this owner, and watch forces both relay work and routing off. See
[subscriptions](subscriptions.md).


## `fava-events`
This crate decides what to ingest, saves it before delivery, and owns cache
watches. It holds no event bodies, clock, or cache snapshot.
```rust
pub struct Events;
impl Events {
    fn new(store: impl EventStore) -> Self;
    fn accept(&self, events: impl IntoIterator<Item = Event>, source: Source)
        -> Vec<Result<(), AcceptError>>;
    fn watch(&self, filters: Vec<Filter>) -> Result<(Watch, Vec<EventRecord>), EventStoreError>;
    fn query(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>)
        -> Result<Vec<EventRecord>, EventStoreError>;
    fn count(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>)
        -> Result<u64, EventStoreError>;
    fn shutdown(&self);
}
impl Watch {
    fn current(&self) -> imbl::OrdMap<EventId, EventRecord>;
    fn drain(&self) -> Drained;
    fn refilter(&self, filters: Vec<Filter>) -> Result<(), String>;
    fn changes(&self) -> Changes;
}
pub struct Drained {
    pub changes: Vec<Change>,
    pub current: imbl::OrdMap<EventId, EventRecord>,
}
pub enum Change { Added(EventRecord), Removed(EventId) }
impl EventRecord {
    fn event(&self) -> &Event;
    fn event_arc(&self) -> Arc<Event>;
    fn sources(&self) -> &BTreeSet<Source>;
}
```
`accept` takes an event batch and one `Source`, and returns one result per
event. A copy the store already holds is verified before it can record a new
source, and is not streamed. A new event is verified before it is saved and streamed. Coordinate
versions are compared before verification; a newer version also streams the
old id's removal. A deletion finds its same-author targets before saving and
then streams their removals. Ephemeral events are verified and streamed but
never saved.

`watch` atomically registers filters and returns the opening matches. The watch
owns a persistent current map and a net per-event queue; `refilter` reuses it
and queries only newly admitted filter regions. See
[events](events.md#watching-accepted-owner-state).

This accepted-owner `Watch` is an internal Subscriptions input; `fava` does not
re-export it. Public `Fava::watch(Request)` returns the same `Subscription`
shape as subscribe with both relay work and routing disabled.

The SQLite event store is the current engine. Its `save` applies the Nostr
storage rules and records every source; `has_event_id`, `query`, and
`count` are the other store operations used by this layer.

## `fava-relay` and `fava-relay-pools`
```rust
impl RelayPool {
    pub fn new(create: impl Fn(RelayUrl) -> Relay + Send + Sync + 'static) -> Self;
    pub fn relay(&self, url: RelayUrl) -> Relay;
    pub fn relay_for(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay;
    pub fn try_relay(&self, url: RelayUrl) -> Option<Relay>;
    pub fn try_relay_for(&self, url: RelayUrl, account: Option<PublicKey>) -> Option<Relay>;
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static;
}

impl Relay {
    pub fn new(url: RelayUrl, transport: Arc<dyn Transport>, events: Events) -> Self;
    pub fn url(&self) -> &RelayUrl;
    pub fn connect(&self) -> RelayConnection;
    pub fn connected(&self) -> Live<bool>;
    pub fn req(&self, filters: impl IntoIterator<Item = Filter>) -> Req;
    pub fn count(&self, filters: impl IntoIterator<Item = Filter>)
        -> impl Future<Output = Result<Count, String>>;
    pub fn send(&self, event: Event) -> impl Future<Output = Option<Sent>>; // None: fava shut down
    pub fn nip11(&self) -> Live<Option<Result<RelayDocument, String>>>;
    pub fn notices(&self) -> Notices; // yields String
}
impl Req {
    pub fn state(&self) -> Live<ReqState>; // readable at any moment, wakes on every change
}
pub enum ReqState { WaitingRelay, Asked, Eosed, Closed(String) } // Closed is terminal
pub struct Count { pub count: u64, pub approximate: bool }
pub enum Sent { Accepted { message: String }, Refused { message: String } }
pub struct RelayDocument { pub fields: JsonValue, pub self_key: Option<PublicKey> }
```
Holding or observing a `Relay` is non-demanding. `RelayConnection`, REQ, count,
send, and notice operations retain their own demand. A REQ's current execution
state is `Req::state()`; events go directly to `Events`. Each stable Relay owns
execution and observations for one `(URL, required read-authentication account)` identity.
Equal pairs share; different accounts and `None` versus an account do not.
RelayPool owns only that strong pair map, shutdown, and a URL-only construction
closure; it applies the required account after construction.

A required-account relay's Main connection sends AUTH only as that account.
A different policy choice or signed account fails like a decline and ends only
the REQs and COUNTs actually refused for AUTH. Without a required account, a
pending sender still supplies ordinary send-only AUTH. See
[relays](relays.md).


## `fava-publications`
This crate owns durable app intentions, their event ids, destinations, and each
relay's answer.
```rust
impl<P: PublicationStore> Publications<P> {
    fn new(store: P, accounts: Accounts, events: Events) -> Result<Self, StoreFailure>;
    fn publish(&self, event: impl Into<EventInput>, options: PublishOptions)
        -> Result<Publication<P>, PublishError>;
    fn current(&self) -> PublicationsSnapshot;
    fn publication(&self, id: PublicationId) -> Publication<P>;
    fn install_relays(&self, relays: RelayPool);
    fn install_routing(&self, routing: Routing);
    fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static;
}
pub enum EventInput {
    Builder(EventBuilder),
    Event(Event),
}
impl From<EventBuilder> for EventInput;
impl From<Event> for EventInput;
pub struct EventTarget;  // any current EventRecord, for replies and tags
pub struct RepostTarget; // EventTarget with verified canonical id and signature
impl EventTarget {
    fn from_record(record: &EventRecord) -> Self;
}
impl TryFrom<EventTarget> for RepostTarget;
pub fn repost(target: &RepostTarget) -> Result<EventBuilder, ConstructionError>;
pub struct PublishOptions {
    pub relay_work: bool,
    pub on_relays: BTreeSet<RelayUrl>,
    pub routing: bool,
    pub account: Option<PublicKey>,
}

// publish returns PublishError::NoDeliveryPath when relay_work is false, or
// when on_relays is empty and routing is false.
impl PublicationState {
    fn event(&self) -> &Event;                     // present from admission
    fn error(&self) -> Option<&PublicationError>;  // signing or the event failed
    fn routing(&self) -> bool;
    fn destinations(&self) -> impl Iterator<Item = &RelayUrl>;
    fn answers(&self) -> impl Iterator<Item = (&RelayUrl, &Sent)>;
    fn answer(&self, relay: &RelayUrl) -> Option<&Sent>;
}
pub enum PublicationError { Signing(String), Event(String) }
impl<P: PublicationStore> Publication<P> {
    fn id(&self) -> PublicationId;
    fn current(&self) -> Option<PublicationState>;
    fn route(&self) -> Option<Route>; // None when routing is false
    async fn changed(&self) -> bool;
}
```
- Publishing resolves author and `created_at`, calculates the final id, and
  stores one Event before returning. A builder or all-zero input Event requires
  a configured signer and uses the all-zero signature until signing succeeds.
  A nonzero input Event is retained unchanged.
- Every retained Publication Event contributes one `EventRecord` with
  `Source::Local` to query, count, watch and subscribe. Signing, acceptance,
  failure, terminal delivery and stop do not remove that contribution.
- Accepted storage and relay sends require a verified real signature.
  `EventTarget` still permits replies and ordinary tags to name a local
  all-zero Event; `RepostTarget` prevents repost content from embedding one.
- After Events verifies and accepts the real-signature Event, Publications calls
  `pool.relay(url).send(event)` for each destination absent from the answer map
  and records the first `Accepted` or `Refused` answer with the relay's exact
  message. No waiting record or per-destination event id is persisted.
- A store failure stops the owner: every later call that needs a write
  returns it as `PublishError::Failed`.
- When `routing` is true, Publications opens a route from the retained Event;
  the route can add destinations before signing and only grows the retained
  destination set. When `routing` is false, Publications retains exactly the
  destinations admitted with the publication and runs no router.
- `is_terminal()` and `all_destinations_accepted()` are derived from the stored
  fields, and remain false while `routing` is true.

See [publications](publications.md).


## `fava-accounts`
This crate owns known accounts, the current account, signers and whether they
are available. Apps persist their account records and rebuild this state.
```rust
impl Accounts {
    fn add_account(&self, public_key: PublicKey) -> Result<(), AccountError>;
    fn add_signer(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError>;
    fn replace_signer(&self, signer: Arc<dyn Signer>) -> Result<(), AccountError>;
    fn select_account(&self, account: PublicKey) -> Result<(), AccountError>;
    fn remove_account(&self, account: PublicKey) -> Result<(), AccountError>;
    fn current_account(&self) -> Option<PublicKey>;
    fn can_sign_as(&self, account: PublicKey) -> bool;
    fn snapshot(&self) -> Arc<AccountsSnapshot>;
    fn live(&self) -> Live<AccountsSnapshot>;
    fn sign(&self, builder: EventBuilder, account: Option<PublicKey>) -> Result<Event, SignError>;
    fn wait_and_sign(&self, builder: EventBuilder, author: PublicKey) -> SigningRequest;
}
pub trait Signer: Send + Sync {
    fn public_key(&self) -> PublicKey;
    fn availability(&self) -> SignerAvailability; // Available or Unavailable
    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError>;
}
```
The snapshot holds public keys, the current account, a revision and signer
availability, not signers. The current account as a live set is
`accounts.live().map(|a| a.current().into_iter().collect())`.
`wait_and_sign` gives `Option<Result<Event, SignError>>`: `None` while it
waits for the signer or signs, then the signed event or the error. A request
released or shut down before it finishes closes with `None`. Publications and
relay AUTH both use it. See [accounts](accounts.md).


## `fava-routing`
The app lists its routers in order. Each sees the whole request and the
destinations earlier routers picked. Consumers see only the accumulated
relays and filters.
```rust
pub enum RouteRequest {
    Read(ReadRouteRequest),               // filters(), event_references()
    Publication(PublicationRouteRequest), // author(), kind(), tags(), content(), recipients()
}
impl RouteRequest {
    pub fn read(filters: impl IntoIterator<Item = Filter>, routed: &RoutedRead) -> Self;
}
pub trait Router: Send + Sync + 'static {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork>;
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>; // default: no work
}
pub trait RouterWork: Send + Sync {
    fn routes(&self, earlier: &[Destination]) -> Vec<Destination>;
    fn changes(&self) -> Option<Changes>; // default None: never changes
}
pub struct Destination {
    pub relay: RelayUrl,
    pub filters: Vec<Filter>,        // reads: the filters to send there
    pub covers: BTreeSet<PublicKey>, // empty: covers no one, included anyway
}
impl Routing {
    pub fn install(&self, routers: Routers) -> Result<(), InstallError>;
    pub fn route(&self, request: RouteRequest) -> Route;
    pub fn shutdown(&self) -> impl Future<Output = ()>;
}
impl Route {
    pub fn snapshot(&self) -> Arc<RouteState>; // id(), revision(), destinations()
    pub fn live(&self) -> Live<RouteState>;
}
```
`RoutedRead` carries a read's NIP-19 event references. On `Routing::route` and
whenever a router's `changes` fires, the engine asks every router in order and
adds every pick. `routes` answers from memory. A router starts its lookups in
`open`. A route only grows while held; dropping its last handle drops each
router's work. Router lookups name their relays, or read only the cache, and
are never routed. See [routing](routing.md).


## `fava-follows`
```rust
pub fn follow_lists(fava: &Fava, authors: Live<BTreeSet<PublicKey>>)
    -> Result<Subscription, SubscribeError>;
pub fn follows(fava: &Fava, authors: Live<BTreeSet<PublicKey>>)
    -> Result<Live<BTreeSet<PublicKey>>, SubscribeError>;
pub fn followed_keys(event: &Event) -> Vec<PublicKey>;
pub fn follow(base: &EventRecord, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder;
pub fn unfollow(base: &EventRecord, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder;
```
`follows` gives the keys the authors follow and follows every change of their
lists and of `authors`, including a local all-zero-signature list. `followed_keys` reads only
kind-3 events and ignores malformed `p` rows. `follow` and `unfollow` take the
current record, keep its content and every other tag, and return
a builder with no timestamp.


## `fava-simple-groups`
```rust
pub fn saved_by(fava: &Fava, authors: Live<BTreeSet<PublicKey>>)
    -> Result<Live<BTreeSet<SimpleGroup>>, SubscribeError>;
pub fn events_in(fava: &Fava, groups: BTreeSet<SimpleGroup>, filter: Filter)
    -> Result<Subscription, SubscribeError>;
pub fn state_of(fava: &Fava, groups: BTreeSet<SimpleGroup>)
    -> Result<Live<Vec<SimpleGroupState>>, SubscribeError>;
pub fn apply(group: &SimpleGroup, event: EventBuilder) -> EventBuilder;
pub fn scope<'a>(groups: impl IntoIterator<Item = &'a SimpleGroup>) -> Scope;
```
Management builders (`put_users`, `edit_metadata`, `create_invite` and so on)
return authorless `EventBuilder`s. See [NIP-29](nip29.md).


## Router crates
Each router is an ordinary crate the app lists, in order, inside
`Fava::routers`:
```rust
AppRelays::new([relay]);
RelayHints::new(fava, [hint]);
Outbox::new(fava, [indexer]);
Fallback::new([relay]);
```
- `fava-router-app` includes its relays, with every read filter, covering no
  one.
- `fava-router-hints` includes its relays, `nevent` and `e`/`a` tag relay
  hints, and the relays where the local cache saw referenced events. It reads
  only the cache and covers no one.
- `fava-router-outbox` watches every cached kind 10002, keeps up to 1000 parsed
  lists, and asks its indexers only about pubkeys with no cached list. Reads go
  to authors' write relays, two per author, picked across all authors.
  Publications go to the author's write relays and each recipient's read
  relays.
- `fava-router-fallback`, listed last, covers on its relays every pubkey no
  earlier destination covers, at once.


## Signers
`fava-signer-*` crates implement `Signer` and carry only their own
dependencies. `fava-signer-local` signs with a local key.


## Protocol packages
A protocol package builds live values from `fava.subscribe`, decodes events,
and returns complete `EventBuilder`s. It keeps no state of its own and
registers nothing.
```rust
let me = fava.accounts().live().map(|a| a.current().into_iter().collect());
let follows = fava_follows::follows(&fava, me)?;
let groups = fava_simple_groups::saved_by(&fava, follows)?;
let selected = groups.snapshot().as_ref().clone();
for state in fava_simple_groups::state_of(&fava, selected)?.snapshot().iter() {
    if let Some(metadata) = &state.metadata {
        println!("{:?}", metadata.value.name);
    }
}
```
Follow and saved-group composition stays live. Relay-dependent group
operations capture an owned group snapshot; start replacement work to use a
later list. Their subscription results and captured hosts' NIP-11 documents
remain live.
Unknown kinds and malformed unrelated tags stay available as raw event data.


## Deliberately unsettled
- which crate owns shared value types such as `EventBuilder` and Nostr ids;
- exact collection, borrowing and async trait types;
- every refusal and protocol failure type;
- foreign-language bindings;
- the final crate count.
