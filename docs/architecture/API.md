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

Subscribing is synchronous and returns at once with what the cache holds.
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
impl<P: PublicationStore, S: EventStore> Fava<P, S> {
    fn new(accounts: Accounts, events: Events<S>, publications: Publications<P, S>) -> Self;
    fn with_transport_and_authentication(
        accounts: Accounts,
        events: Events<S>,
        publications: Publications<P, S>,
        transport: Arc<dyn Transport>,
        policy: Arc<dyn AuthenticationPolicy>,
    ) -> Self;
    fn routers(self, build: impl FnOnce(&Self) -> Routers) -> Self;

    fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError>;
    fn accept(&self, event: Event) -> Result<(), AcceptError<S::Error>>;
    fn watch(&self, filters: Vec<Filter>) -> Result<Watch, S::Error>;
    fn query(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>)
        -> Result<Vec<EventRecord>, S::Error>;
    fn count(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>)
        -> Result<u64, S::Error>;
    fn publish(&self, publication: impl Into<PublicationInput>) -> Result<Publication, PublishError>;
    fn to(&self, relays: impl IntoIterator<Item = RelayUrl>) -> WriteAt<'_>;
    fn with_account(&self, account: PublicKey) -> ActingAs<'_>;
    fn sign(&self, event: EventBuilder) -> Result<Event, SignError>;

    fn relays(&self) -> &RelayPool;
    fn accounts(&self) -> Accounts;
    fn publications(&self) -> Publications<P, S>;
    fn publication(&self, id: PublicationId) -> Option<Publication<P, S>>;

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

The one-call wrappers bind one choice and call the same owner:
```rust
fava.to([relay]).publish(note)?;          // only these relays; no router runs
fava.with_account(alice).publish(note)?;  // sign as Alice, not the current account
let signed = fava.with_account(alice).sign(builder)?;
```
An account override does not change the current account. `sign` returns a
signed event without creating a publication, an accepted event or relay work.
`fava.to([]).publish(..)` is refused with `PublishError::EmptyDestinations`.

`fava` re-exports `Subscription`, `Request`, `LiveFilter`, `Match`, `Item`,
`Results`, `RelayReply`, `RelayStatus` and `SubscribeError` from `fava-subscriptions`;
`Relay`, `Req`, `ReqItem`, `Count`, `Sent` and `RelayDocument` from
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

pub struct Request; // filters, and where to ask
impl Request {
    pub fn new(filters: impl IntoIterator<Item = impl Into<LiveFilter>>) -> Self;
    pub fn from(self, relays: Live<BTreeSet<RelayUrl>>) -> Self;      // routed, plus these
    pub fn only_from(self, relays: Live<BTreeSet<RelayUrl>>) -> Self; // only these, no router
    pub fn event_references(self, references: impl IntoIterator<Item = Nip19Event>) -> Self;
}
// Request also comes from a Filter, a LiveFilter, [F; N] or Vec<F>.

impl Subscription {
    pub async fn next(&mut self) -> Option<Item>;
    pub fn live(&self) -> Live<Results>;
    pub fn flat_map<U: Ord + Clone + Send + Sync + 'static, I: IntoIterator<Item = U>>(
        self,
        f: impl Fn(&Match) -> I + Send + Sync + 'static,
    ) -> Live<BTreeSet<U>>;
}

pub enum Match {
    Signed(EventRecord),
    Unsigned(EventId, Arc<UnsignedEvent>),
} // id(), pubkey(), kind(), created_at(), tags(), content(), is_signed(), sources()

pub enum Item {
    Event(Match),
    Removed(EventId),
    RelayAdded { relay: RelayUrl, filters: Vec<Filter> },
    RelayRemoved(RelayUrl),
    Eose(RelayUrl),
    Closed { relay: RelayUrl, message: String },
}

pub struct Results {
    pub events: imbl::OrdMap<EventId, Match>,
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

pub enum SubscribeError { Search, Store(String) }
```
`Subscriptions` opens subscriptions; `Fava` builds it over Events, the relay
pool, Routing and `Publications::unsigned()`. See
[subscriptions](subscriptions.md).


## `fava-events`
This crate decides what to ingest, saves it before delivery, and owns cache
watches. It holds no event bodies, clock, or cache snapshot.
```rust
pub struct Events<S: EventStore>;
impl<S: EventStore> Events<S> {
    fn new(store: S) -> Self;
    fn accept(&self, deliveries: &[Delivery])
        -> Vec<Result<(), AcceptError<S::Error>>>;
    fn watch(&self, filters: Vec<Filter>) -> Result<(Watch, Vec<EventRecord>), S::Error>;
    fn query(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>)
        -> Result<Vec<EventRecord>, S::Error>;
    fn count(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>)
        -> Result<u64, S::Error>;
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
    fn sources(&self) -> &BTreeSet<Source>;
}
```
`accept` takes a batch of events and their `Source`s and returns one result per
delivery. A copy the store already holds is
saved without another verification so the source is recorded, and is not
streamed. A new event is verified before it is saved and streamed. Coordinate
versions are compared before verification; a newer version also streams the
old id's removal. A deletion finds its same-author targets before saving and
then streams their removals. Ephemeral events are verified and streamed but
never saved.

`watch` atomically registers filters and returns the opening matches. The watch
owns a persistent current map and a net per-event queue; `refilter` reuses it
and queries only newly admitted filter regions. See
[events](events.md#watching-the-cache).

The SQLite event store is the current engine. Its `save` applies the Nostr
storage rules and records every delivery source; `has_event_id`, `query`, and
`count` are the other store operations used by this layer.

### Event-ingest API transition

| After save-before-delivery | Current API |
| --- | --- |
| `Events::accept(event, source) -> Result<…>` | `Events::accept(&[Delivery]) -> Vec<Result<…>>` |
| opening-only `Watch::current()` slice | persistent `OrdMap<EventId, EventRecord>` |
| `Watch::drain() -> Vec<Change>` | `Drained { changes, current }` |
| refilter queries every new filter | refilter queries only newly admitted regions |
| async per-event acceptor | `EventAcceptor::accept(&[Delivery]) -> Vec<EventAcceptance>` |
| `Results::events: BTreeMap` | `Results::events: imbl::OrdMap` |
| no live-view identity | `Live::ptr_eq` compares view identity |
| `Fava::events()` and source-bearing accept | `Fava::{accept, watch, query, count}`; no public source forging |


## `fava-relay` and `fava-relay-pools`
```rust
impl RelayPool {
    pub fn new(context: RelayContext) -> Self;
    pub fn relay(&self, url: RelayUrl) -> Relay;
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static;
}

impl Relay {
    pub fn url(&self) -> &RelayUrl;
    pub fn connected(&self) -> Live<bool>;
    pub fn req(&self, filters: impl IntoIterator<Item = Filter>) -> Req;
    pub fn count(&self, filters: impl IntoIterator<Item = Filter>)
        -> impl Future<Output = Result<Count, String>>;
    pub fn send(&self, event: Event) -> impl Future<Output = Option<Sent>>; // None: fava shut down
    pub fn nip11(&self) -> Live<Option<Result<RelayDocument, String>>>;
    pub fn notices(&self) -> Notices; // yields String
}
pub enum ReqItem { Eose, Closed(String) } // Req::next().await; events reach the cache, not the REQ
pub struct Count { pub count: u64, pub approximate: bool }
pub enum Sent { Accepted { message: String }, Refused { message: String } }
pub struct RelayDocument { pub fields: JsonValue, pub self_key: Option<PublicKey> }
```
Holding a `Relay`, or anything made from it, keeps that relay connected. A REQ
yields `Eose` and `Closed`; events go directly to the event cache. A send
settles only on the relay's `OK`. `RelayContext` holds what every relay shares:
the transport, the event cache, the AUTH policy and signer, and NIP-11
documents. `fava-relay` also owns the frames, their codec and the `Transport`
contract. See [relays](relays.md).


## `fava-publications`
This crate owns durable app intentions, their event ids, destinations, and each
relay's answer.
```rust
impl Publications {
    fn new(store: P, accounts: Accounts, events: Events) -> Result<Self, StoreFailure>;
    fn publish(&self, input: PublicationInput) -> Result<Publication, PublishError>;
    fn publish_as(&self, input: PublicationInput, account: Option<PublicKey>)
        -> Result<Publication, PublishError>;
    fn unsigned(&self) -> Live<BTreeMap<EventId, Arc<UnsignedEvent>>>;
    fn current(&self) -> PublicationsSnapshot;
    fn publication(&self, id: PublicationId) -> Publication;
    fn install_relays(&self, relays: RelayPool);
    fn install_routing(&self, routing: Routing);
    fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static;
}
impl PublicationInput {
    fn builder(event: EventBuilder, relays: WriteRelays) -> Self; // From<EventBuilder>: Routed
    fn signed(event: Event, relays: WriteRelays) -> Self;         // From<Event>: Routed
}
pub enum WriteRelays { Routed, To(BTreeSet<RelayUrl>) }
impl PublicationState {
    fn event(&self) -> Option<&Event>;             // the signed event, once it exists
    fn error(&self) -> Option<&PublicationError>;  // signing or the event failed
    fn deliveries(&self) -> impl Iterator<Item = &Delivery>;
}
pub enum PublicationError { Signing(String), Event(String) }
pub enum DeliveryState {
    Waiting,
    Accepted { message: String }, // the relay's message, possibly empty
    Refused { message: String },
}
impl Publication {
    fn id(&self) -> PublicationId;
    fn current(&self) -> Option<PublicationState>;
    fn route(&self) -> Option<Route>; // None for explicit destinations
    async fn changed(&self) -> bool;
}
```
- Publishing sets `created_at` when the builder has none, before storing it.
  The event id is therefore known before signing, stays the same when signed,
  and survives a restart.
- `unsigned()` holds each publication that Events has not accepted and that
  has not failed, with its final id. An entry leaves once Events accepts the
  signed event, or once signing or acceptance fails. Subscriptions lay these
  over the cache.
- After Events accepts the signed event, Publications calls
  `pool.relay(url).send(event)` for each destination still `Waiting` and
  records `Accepted` or `Refused` with the relay's message. A send that gets no
  answer stays `Waiting`, through dropped connections, until the relay answers.
- A store failure stops the owner: every later call that needs a write
  returns it as `PublishError::Failed`.
- `Routed` opens a route from the unsigned event, so destinations exist before
  signing. A route only adds destinations. `To` records the exact set and runs
  no router.
- `is_terminal()` and `all_destinations_accepted()` are derived from the stored
  fields, and are always false for `Routed`.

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
pub fn follow(base: &Match, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder;
pub fn unfollow(base: &Match, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder;
```
`follows` gives the keys the authors follow and follows every change of their
lists and of `authors`, including an unsigned list. `followed_keys` reads only
kind-3 events and ignores malformed `p` rows. `follow` and `unfollow` take the
current list, signed or not, keep its content and every other tag, and return
a builder with no timestamp.


## `fava-simple-groups`
```rust
pub fn saved_by(fava: &Fava, authors: Live<BTreeSet<PublicKey>>)
    -> Result<Live<BTreeSet<SimpleGroup>>, SubscribeError>;
pub fn events_in(fava: &Fava, groups: Live<BTreeSet<SimpleGroup>>, filter: Filter)
    -> Result<Subscription, SubscribeError>;
pub fn state_of(fava: &Fava, groups: Live<BTreeSet<SimpleGroup>>)
    -> Result<Live<Vec<SimpleGroupState>>, SubscribeError>;
pub fn apply(group: &SimpleGroup, input: PublicationInput)
    -> Result<PublicationInput, ApplyGroupError>;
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
for state in fava_simple_groups::state_of(&fava, groups)?.snapshot().iter() {
    if let Some(metadata) = &state.metadata {
        println!("{:?}", metadata.value.name);
    }
}
```
Unknown kinds and malformed unrelated tags stay available as raw event data.


## Deliberately unsettled
- which crate owns shared value types such as `EventBuilder` and Nostr ids;
- exact collection, borrowing and async trait types;
- every refusal and protocol failure type;
- foreign-language bindings;
- the final crate count.
