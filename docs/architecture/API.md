# Provisional API

An app can subscribe, publish and inspect current state through one predictable set of handles while each crate retains its own state and effects.

This is a plausibility sketch, not an exhaustive symbol inventory. Names and exact Rust types remain provisional. The important shape is what an app can ask for, what it gets back, and which owner answers.

## Shared shape

Every long-lived operation returns a handle with the same two operations:

```rust
handle.current();
handle.changed().await;
```

`current()` reads the handle owner's latest complete committed state. `changed()` only wakes the caller to read it again. No handle requires replaying notifications to discover what is true, and no read waits for every dependency to become globally quiet.

Opening a subscription is synchronous and immediately returns locally known matches. Accepting a publication may be asynchronous because its owner must commit it before returning success. Neither waits for network work.

Dropping a `Subscription` releases its demand. Dropping a `Publication` handle does not cancel the durable publication.

## `fava`

`fava` assembles the chosen owners and delegates app calls. It owns no domain state and offers no second implementation path.

```rust
// Illustrative only.
let fava = Fava::new(events, publications, relays)
    .router(AppRelays::new([app_relay]))
    .router(Outbox::new([indexer]))
    .router(RelayHints::new())
    .authentication_policy(authentication);
let notes = fava.subscribe(
    Query::events().kinds([1]).authors([alice]),
);
let publication = fava.publish(note).await?;
```

The main app-facing operations are provisionally:

```rust
impl Fava {
    fn subscribe<T>(&self, query: Query<T>) -> Subscription<T>;
    async fn publish(
        &self,
        publication: impl Into<PublicationInput>,
    ) -> Result<Publication, PublishError>;
    async fn sign(&self, event: EventBuilder) -> Result<Event, SignError>;
    fn to(&self, relays: impl IntoIterator<Item = RelayUrl>) -> WriteAt<'_>;
    fn with_account(&self, account: PublicKey) -> ActingAs<'_>;
    async fn log_in(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, SignerError>;
    fn switch_account(&self, account: PublicKey);
    fn log_out(&self, account: PublicKey);
    fn current_account(&self) -> Option<PublicKey>;
    fn can_sign_as(&self, account: PublicKey) -> bool;
    fn accounts(&self) -> Accounts;
    fn relay(&self, relay: RelayUrl) -> Relay;
    fn relays(&self) -> Vec<Relay>;
}
```

The one-call wrappers only bind one publication choice and delegate to the same primitive:

```rust
fava.subscribe(Query::events().kinds([1]).from([relay])); // explicit read
fava.to([relay]).publish(note).await?;      // bypasses every publication router
fava.with_account(alice).publish(note).await?;
let signed = fava.with_account(alice).sign(builder).await?;
```

An account override does not change the current account. Direct `sign` returns a signed event without creating a Publication, accepted Event or relay work; Accounts supplies the same signer primitive used by Publications and NIP-42. Explicit relays do not merge with routed relays. Read source policy lives only in Query; there is no second `Fava::from` representation that could disagree with nested selection source policies.

## `fava-subscriptions`

This crate owns open query graphs, current results and semantic read demand. Routing supplies choices; Subscriptions is the owner that turns them and the inspectable query expression into demand consumed by Relays.

```rust
pub struct Subscriptions;
pub struct Query<T = EventMatch>;
pub struct ValueSet<T>;
pub struct SelectionFamily<V>;
pub struct CurrentAccount;
pub struct Subscription<T>;
pub struct SubscriptionRevision(u64);
pub enum ReadRelays<R> {
    Routed,
    From(R),
    OnlyFrom(R),
}
impl CurrentAccount {
    fn key() -> ValueSet<PublicKey>;
}
pub struct SubscriptionState<T> {
    pub revision: SubscriptionRevision,
    pub matches: Arc<[EventMatch]>,
    pub result: Arc<[T]>,
    pub sources: Arc<[SubscriptionSource]>,
}
pub struct SubscriptionSource {
    pub selection: EventSelection,
    pub route: Option<Route>,
    pub relay_set: RelaySetState,
    pub replays: Arc<[RelayReplay]>,
    pub relay_author: Option<CurrentRelayAuthor>,
}
pub enum CurrentRelayAuthor {
    Unknown,
    Known(PublicKey),
}
pub enum RelaySetState {
    Unsettled,
    Settled,
}
pub struct RelayReplay {
    pub relay: RelayUrl,
    pub state: RelayReplayState,
}
pub enum RelayReplayState {
    Pending,
    Eose,
    Stopped { reason: RelayReadEnd },
}
pub struct BoundMatch<V> {
    pub value: V,
    pub event_match: EventMatch,
}
pub struct ValueField<V, T>;
pub struct EventSelectionTemplate<V>;
impl<V> ValueSet<V> {
    fn select(
        self,
        selection: EventSelectionTemplate<V>,
    ) -> SelectionFamily<V>;
}
impl<V> EventSelectionTemplate<V> {
    fn tag_value<T>(self, name: &str, field: ValueField<V, T>) -> Self;
    fn from(self, relay: ValueField<V, RelayUrl>) -> Self;
    fn only_from(self, relay: ValueField<V, RelayUrl>) -> Self;
    fn authored_by_relay(self, relay: ValueField<V, RelayUrl>) -> Self;
}
pub trait QueryProjection<V, T>: Send + Sync + 'static {
    fn project(&self, matches: &[BoundMatch<V>]) -> Vec<T>;
}
impl<V> SelectionFamily<V> {
    fn project<T>(
        self,
        projection: impl QueryProjection<V, T>,
    ) -> Query<T>;
}
pub struct PendingPublication;
pub enum EventMatch {
    Event {
        record: EventRecord,
        publication_id: Option<PublicationId>,
    },
    Publication(PendingPublication),
}
impl Query<EventMatch> {
    fn from(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    fn only_from(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
}
impl Subscriptions {
    fn subscribe<T>(&self, query: Query<T>) -> Subscription<T>;
}
impl<T> Subscription<T> {
    fn current(&self) -> SubscriptionState<T>;
    async fn changed(&self);
}
```

These types are illustrative, but the split is required: `Query<T>` contains an inspectable event-and-value plan used for acquisition plus a pure final projection applied only after generic matching. Instantiating an event-selection template from `ValueSet<V>` produces a typed `SelectionFamily<V>`. Its projector receives one `BoundMatch<V>` for every binding value and matching event, and can only use the same `V` that instantiated the family. It cannot interpret wire coverage, add a dependency, alter source scope or create relay demand. Generic source state remains beside the typed result in `SubscriptionState`. Protocol packages can therefore return typed queries without registering runtime behavior or adding another subscribe operation.

`BoundMatch<V>` exposes the complete binding `value` and ordinary `event_match`, not an internal query-node id, materialized `EventSelection`, NIP-01 filter, wire subscription id or replay state. One accepted event may appear in two bound matches if it satisfies two distinct binding values. That multiplicity preserves correlation for projection; it does not duplicate the raw match view.

Every materialized event selection carries exactly one `ReadRelays<R>` value. `Routed` asks the current Route and permits matching accepted local events from any occurrence. `From(relays)` asks exactly those relays, bypasses Routing and still permits every matching accepted local event. `OnlyFrom(relays)` asks exactly those relays and additionally requires an Events-owned occurrence in that same set. The single three-way value is deliberate: separate acquisition and matching fields would admit unsupported combinations such as routing acquisition with a fixed occurrence restriction, or two exact relay sets that disagree.

Before composition or typed projection, `from(relays)` and `only_from(relays)` set this value on that selection. Nested selections keep their own value; there is no outer override that can rewrite correlated group relays. An explicit empty `From` is local-only. An explicit empty `OnlyFrom` matches nothing. Both remain distinct from a currently empty `Routed` selection, whose Route stays live. No current reactive binding value materializes no selection at all; it is not any of those empty cases. Selection-result normalization includes the mode and exact set. Derived acquisition normalization may still let `From(R)` and `OnlyFrom(R)` over equal filters share relay demand and one wire `REQ`; their matcher nodes and results remain distinct.

A reactive `EventSelectionTemplate<V>` carries the same three modes. A `ValueField<V, T>` identifies one scalar already present in the complete value's structural schema; it does not extract with a callback or compute a new value. Protocol packages use those field tokens to bind filter values and one `From` or `OnlyFrom` relay, then `ValueSet::select` creates the selection family. Materialization resolves the fixed-or-bound expression to the ordinary concrete `ReadRelays<Arc<[RelayUrl]>>`; no callback or hidden discriminator supplies source policy.

`authored_by_relay` is one additional closed predicate. It requires the bound event author to equal the usable NIP-11 `self` key currently owned by the Relay named through that field. It creates inspectable relay-document demand and a dependency on Relay state. The broader raw event remains in `SubscriptionState.matches`; only qualified bound matches enter the typed projection. Its source reports `CurrentRelayAuthor::Unknown` until a usable key exists.

Illustratively, `simple_groups::state_of` lowers to one template that binds its `d` value from `SimpleGroup::ID`, its `OnlyFrom` relay from `SimpleGroup::RELAY`, and its relay-author predicate from that same relay field. Those tokens name fields already created by tolerant same-row extraction. They are inert graph references, not protocol registration.

`SubscriptionState` keeps generic current matches, the complete current typed result and source state separate. Each `SubscriptionSource` names one materialized semantic event selection. Its `route` is the exact Route retained for `Routed` and is `None` for `From` and `OnlyFrom`; no separate route-inspection call creates another Route. The selection's `ReadRelays` value says whether its relays are Route-controlled or fixed, and the entry separately reports current relay-set progress and one `RelayReplayState` at each relay. `Pending` deliberately combines connection waiting, request assembly, authentication waiting and a live request before `EOSE`; the exact wire phase remains on `RelayReadState`. `Stopped` retains Relays' `RelayReadEnd` as a derived projection, not a second ending. When relay-author qualification is present, `relay_author` reports the current usable key or `Unknown`; it is `None` when the selection has no such predicate. A stopped source is not empty data or a projection error. A correlated `(group id, relay)` therefore has its own source entry without exposing wire filters or an internal query-node id. Source entries describe availability; a projector does not parse them to recover a bound match. `Settled` describes current progress, not permanence; a routed selection, reactive input, connection reset or accepted replacement may change the entry again. No events plus `Unsettled`, no events after every current source reached `Eose`, and a `Stopped` source are distinct; none claims global absence.

`matches` is always available, so a typed projection cannot hide an unrecognized or partly readable event. For a raw `Query<EventMatch>`, `result` shares those same matches rather than creating another event copy. Accepted events and pending Publications remain distinct:

```rust
impl EventMatch {
    fn author(&self) -> PublicKey;
    fn kind(&self) -> Kind;
    fn tags(&self) -> &[Tag];
    fn content(&self) -> &str;
    fn event_id(&self) -> Option<EventId>;
    fn publication_id(&self) -> Option<PublicationId>;
}
```

For `EventMatch::Event`, `publication_id` is optional correlation derived by Subscriptions from Events' accepted event id and Publications' current stable identity. Events does not store it. For `EventMatch::Publication`, the stable publication id always exists; `event_id()` remains `None` before signing and returns the candidate id after signing while Events acceptance is still outstanding.

A pending publication can match only fields it already has. It cannot match an event-id filter before signing creates that id. Signing records a candidate id but does not produce an `EventMatch::Event`; the Publication match remains eligible until Events independently accepts the signed event.

`ValueSet<T>` is a reactive expression, not a collection captured when the Query is built. `Query` carries a closed, immutable and acyclic structural plan consisting only of current-account roots, tolerant field or same-tag-row extraction, compatible set algebra, event-selection instantiation from each complete value and relay-author qualification:

```rust
let followed: ValueSet<PublicKey> =
    follows::followed_by(CurrentAccount::key());
let notes: Query<EventMatch> = Query::events()
    .kinds([1])
    .authors(followed);
```

When the current account or follow-list winner changes, the same Subscription updates its result and read demand. Value sets support union, intersection and difference. Empty means match nothing.

Correlated values such as a NIP-29 `(group id, relay)` remain one typed value through extraction, set operations, contribution tracking, selection binding and retraction. Instantiation produces a typed selection family, and its final projector receives the complete value beside every matching `EventMatch`. Exact Rust spellings remain provisional; flattening the pair, projecting from only the deduplicated raw matches, parsing source entries or asking the app to coordinate child Subscriptions is not allowed.

Subscriptions retains the current authoritative contributors to each value. The first contributor adds the value and dependent work; equal additional contributors do not duplicate it. Removing one contributor preserves the value while another remains, and removing the last retracts its uniquely dependent selections, demand and results.

The full behavior and protocol-composition example are in [queries](queries.md) and [subscriptions](subscriptions.md).

## `fava-events`

This crate owns accepted signed events, relay occurrences, replacement winners, deletions and expiry.

```rust
pub struct Events { /* private */ }
pub trait EventStore: Send + Sync {
    /* provisional snapshot, commit and change-read operations */
}
pub struct EventRecord {
    event: Event,
    relays: Arc<[RelayUrl]>,
}
pub enum EventArrival {
    Local,
    Relay(RelayUrl),
}
pub struct EventRevision(u64);
pub enum EventRefusal {
    BadId,
    BadSignature,
}
pub enum EventAcceptanceError {
    Refused(EventRefusal),
    Store { reason: String },
}
pub struct EventSelection<R = Arc<[RelayUrl]>> {
    pub filters: Arc<[Filter]>,
    pub relays: ReadRelays<R>,
}
pub struct EventSnapshot {
    pub revision: EventRevision,
    pub events: Arc<[EventRecord]>,
}
pub enum EventChanges {
    Available {
        through: EventRevision,
        ids: Arc<[EventId]>,
        coordinates: Arc<[EventCoordinate]>,
    },
    SnapshotRequired {
        current: EventRevision,
    },
}
impl Events {
    fn new(store: Arc<dyn EventStore>) -> Self;
    async fn accept(
        &self,
        event: Event,
        arrival: EventArrival,
    ) -> Result<EventRecord, EventAcceptanceError>;
    fn event(&self, id: EventId) -> Option<EventRecord>;
    fn winner(&self, coordinate: EventCoordinate) -> Option<EventRecord>;
    fn select(&self, selection: &EventSelection) -> EventSnapshot;
    fn changes_since(&self, revision: EventRevision) -> EventChanges;
    async fn changed(&self);
}
impl EventRecord {
    fn event(&self) -> &Event;
    fn relays(&self) -> &[RelayUrl];
}
```

`Events::new` requires an EventStore; omitting one cannot create an Events owner. `MemoryEventStore` is the MVP choice and loses accepted events on process exit. Future SQLite, document or key-value implementations satisfy the same Events-owned snapshot, atomic-commit and bounded-change contract without exposing database operations to apps or Subscriptions.

`accept` is the only event-validity door. It verifies a new id and signature once. Equal bytes under an already accepted id return the existing `EventRecord` without another signature check; a local replay changes no state or revision, while a new relay occurrence commits that occurrence and advances the revision. Different bytes claiming the known id are `BadId`. `BadId` and `BadSignature` are the only event refusals; malformed protocol-specific fields remain accepted raw material. `Store` means Events could not commit its invariants and therefore accepted nothing. A locally signed Publication enters through this operation before it can become send demand; local acceptance records no relay occurrence. Events returns that exact result to Publications without storing the publication id or lifecycle.

`select` returns accepted current truth and the revision it came from. For matching, Events derives one occurrence predicate from the selection: `Routed` and `From` accept any matching local event, while `OnlyFrom(relays)` requires a recorded occurrence at one of those relays. Events does not route or acquire from the listed relays. `changes_since` returns affected ids and coordinates through a newer revision, or requires a new snapshot when that history is no longer retained. `changed()` only wakes Subscriptions to call one of those level reads; it is never the change record itself.

Apps ordinarily reach Events through a `Subscription`. Direct reads exist for other owners that need a specific accepted event or current winner, not as a competing subscription API.

## `fava-publications`

This crate owns durable app intentions, signing progress, materialized event ids, destinations and relay-and-event-qualified outcomes.

```rust
pub struct Publications { /* private */ }
pub trait PublicationStore: Send + Sync {
    /* provisional queue snapshot and atomic-transition operations */
}
pub struct Publication;
pub struct PublicationId;
pub struct EventEdit;
pub struct PublicationInput {
    pub change: PublicationChange,
    pub relays: WriteRelays,
}
pub enum PublicationChange {
    Draft(EventBuilder),
    Edit(EventEdit),
}
pub enum WriteRelays {
    Routed,
    To(Arc<[RelayUrl]>),
}
impl Publications {
    fn new(store: Arc<dyn PublicationStore>) -> Self;
    async fn publish(
        &self,
        publication: PublicationInput,
        account: Option<PublicKey>,
    ) -> Result<Publication, PublishError>;
}
impl Publication {
    fn id(&self) -> PublicationId;
    fn current(&self) -> PublicationState;
    fn route(&self) -> Option<Route>;
    async fn changed(&self);
}
```

`Publications::new` requires a PublicationStore. The MVP supplies a redb-backed implementation, while Publications remains unaware of redb. Draft publication and portable edit are different `PublicationChange` variants because an edit may need a prior event and may be rebased. `PublicationInput` carries that change and exactly one `WriteRelays` value. `Routed` creates a Route; `To` records the exact set, including an empty set, and invokes no Router. `Fava::to` and protocol extensions such as NIP-29 group binding write this same value rather than passing a second relay argument. One `publish` operation accepts both changes and returns the same `Publication` lifecycle.

```rust
pub struct PublicationState {
    pub materialization: MaterializationState,
    pub event_ids: Arc<[EventId]>,
    pub destinations: Arc<[DestinationState]>,
}
pub enum MaterializationState {
    NeedsPriorEvent,
    WaitingForSigner,
    Signing,
    AwaitingEventAcceptance { event_id: EventId },
    Accepted { event_id: EventId },
    SigningRefused { reason: String },
    EventRefused { event_id: EventId, reason: EventRefusal },
    EventAcceptanceFailed { event_id: EventId, reason: String },
}
pub struct DestinationState {
    pub relay: RelayUrl,
    pub reasons: Arc<[DestinationReason]>,
    pub deliveries: Arc<[EventDelivery]>,
}
pub struct EventDelivery {
    pub event_id: EventId,
    pub state: DeliveryState,
}
pub enum DestinationReason {
    Explicit,
    Routed(RouteReason),
}
pub enum DeliveryState {
    Waiting,
    Accepted { message: String },
    Refused { message: String },
    Stopped { reason: RelaySendEnd },
}
```

Connection state is not copied into `PublicationState`; the app reads the corresponding `Relay`. Every relay answer or local stop is nested under the exact event id whose delivery it ended. An unanswered `EventDelivery` remains `Waiting` rather than becoming failure. `Stopped` records that exact wire work ended locally, such as after authentication decline; it does not rewrite the whole Publication as rejected.

There is no aggregate `PublicationActivity`. Terminal deliveries do not close a live implicit Route, and a currently settled Route can change later. A Publication-level terminal requires an explicit boundary after which neither routing nor rebasing may create more work and a rule for abandoning unreachable destinations. Those rules remain unsettled, so `Finished` would currently promise something Fava cannot establish.

`Waiting` does not imply that a send exists. An acquired destination has no `EventDelivery` while the publication is unsigned or while its signed candidate awaits Events acceptance. No `RelaySend` is created until Events has committed that signed event and Publications has consumed the acceptance result in its next owner-local transition.

`route()` returns the live Route for implicit work and `None` for explicit work. Its current state exposes target resolution and supporting Subscription states separately from the publication's durable destinations and event-qualified deliveries.

For implicit work, `Publications` atomically unions current Route choices and reasons into the durable destination ledger. It exposes semantic send demand only for a current Events-accepted signed event and a committed destination whose delivery for that event id is unfinished. Later Route revisions can add destinations or reasons but cannot remove a destination, erase an event-qualified outcome or create another publication. A later destination receives the current signed event id.

If rebasing produces a successor event, every acquired destination receives a new `EventDelivery`, including relays that accepted the predecessor. Once Publications commits the accepted successor, it atomically withdraws predecessor send demand and exposes successor demand. A predecessor not yet handed off leaves Relays without an outcome; an already handed-off predecessor may still consume an `OK` on its exact Connection but is not recreated after that Connection ends. Its durable delivery remains inspectable and `Waiting` unless the relay actually answered. Because every relay answer names an event id, a late answer for the predecessor updates only that entry and cannot settle the successor.

Signing and Events acceptance remain separate transitions. Publications keeps the pending projection eligible after recording a signed candidate. Events independently verifies and commits it. During the possible overlap, Subscriptions correlates the candidate using Publications' stable `PublicationId` and current event id, exposes the Events-owned match and suppresses the pending projection. Only after Events returns committed acceptance does Publications retire that projection in its next transition and expose the signed event as send demand.

An Events refusal moves the current materialization to `EventRefused`; inability to commit Events state moves it to `EventAcceptanceFailed`. Both retain the pending projection, create no send demand and remain inspectable after restart. They do not become relay refusals or reject the already accepted Publication. Neither retries automatically. A crash while acceptance is still `AwaitingEventAcceptance`, including the overlap after Events committed, is recovered by reading both current owner states and replaying the same acceptance idempotently; no cross-owner transaction or repair poll is used.

For explicit work, acceptance records exactly the relays in `WriteRelays::To`, including an empty list. No `Route` exists, no supporting discovery runs and later router changes cannot add destinations.

`Publications` does not fetch kind `10002`, open connections or authenticate. It exposes work needing a signature, route or delivery and records results returned by the owners of those effects.

## `fava-accounts`

This crate owns known accounts, the current account, signer attachment, signer availability and the serializable session payload.

```rust
pub struct Accounts;
pub struct Account;
pub struct AccountState {
    pub public_key: PublicKey,
    pub signer: SignerAttachment,
}
pub enum SignerAttachment {
    Detached,
    Attached(SignerAvailability),
}
pub struct AccountsState;
impl Accounts {
    async fn log_in(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, SignerError>;
    async fn sign(
        &self,
        account: PublicKey,
        event: UnsignedEvent,
    ) -> Result<Event, SignError>;
    fn switch_to(&self, account: PublicKey);
    fn log_out(&self, account: PublicKey);
    fn current_account(&self) -> Option<PublicKey>;
    fn account(&self, account: PublicKey) -> Option<Account>;
    fn current(&self) -> AccountsState;
    async fn changed(&self);
}
impl Account {
    fn current(&self) -> AccountState;
    async fn changed(&self);
}
```

The signer contract lives at this boundary because local keys, browser extensions and remote signers have genuinely different behavior:

```rust
pub trait Signer: Send + Sync {
    async fn public_key(&self) -> Result<PublicKey, SignerError>;
    fn current(&self) -> SignerAvailability;
    async fn changed(&self);
    async fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError>;
}
pub enum SignerAvailability {
    Unavailable,
    Available,
}
```

A recovered account may have no attached signer. Existing publications can wait for reattachment; new work naming an unattached account is refused before acceptance.

## `fava-routing`

This owner retains active Route projections and combines independently supplied Router contributions.

```rust
pub struct Routing;
pub struct Route;
pub struct RouteRevision(u64);
pub struct RoutedRead {
    pub filters: Arc<[Filter]>,
}
pub struct PublicationDescription {
    pub author: PublicKey,
    pub recipients: Arc<[PublicKey]>,
    pub referenced_events: Arc<[EventId]>,
    pub relay_hints: Arc<[RelayUrl]>,
}
pub struct RelayChoice {
    pub relay: RelayUrl,
    pub reasons: Arc<[RouteReason]>,
}
pub enum RoutingWork {
    Read(RoutedRead),
    Publish(PublicationDescription),
}
pub enum RouteTarget {
    WholeWork,
    Author(PublicKey),
    Recipient(PublicKey),
    ReferencedEvent(EventId),
}
pub struct RouteTargetState {
    pub target: RouteTarget,
    pub result: RouteTargetResult,
    pub progress: RouteProgress,
}
pub enum RouteTargetResult {
    Unresolved,
    Chosen(Arc<[RelayChoice]>),
    KnownEmpty,
    AbsentFromSources,
}
pub enum RouteProgress {
    Unsettled,
    Settled,
}
pub enum RouteContribution {
    Ordinary(Arc<[RouteTargetState]>),
    Fallback(Arc<[RouteTargetState]>),
}
pub trait Router: Send + Sync {
    fn reads(&self, work: &RoutingWork) -> BTreeSet<Query<EventMatch>>;
    fn choose(
        &self,
        work: &RoutingWork,
        reads: &BTreeMap<Query<EventMatch>, SubscriptionState<EventMatch>>,
    ) -> RouteContribution;
}
pub struct RouterId(u64);
pub struct RouterState {
    pub id: RouterId,
    pub reads: BTreeMap<Query<EventMatch>, SubscriptionState<EventMatch>>,
    pub contribution: RouteContribution,
}
pub struct RouteState {
    pub revision: RouteRevision,
    pub targets: Arc<[RouteTargetState]>,
    pub progress: RouteProgress,
    pub routers: Arc<[RouterState]>,
}
impl Routing {
    fn route(&self, work: RoutingWork) -> Route;
    fn replace(&self, route: &Route, expected: RouteRevision, work: RoutingWork);
}
impl Route {
    fn current(&self) -> RouteState;
    async fn changed(&self);
}
```

`RoutedRead` contains only the materialized event axes that Routers need; source mode is absent because constructing it already proves the originating selection was `ReadRelays::Routed`. `From` and `OnlyFrom` cannot inhabit `RoutingWork::Read`.

The types are illustrative; the two Router operations and their value flow are required. `reads` returns ordinary raw Queries keyed by normalized Query identity. Every acquisition-bearing selection in them is explicit, so Routing can open each through the same synchronous `Subscriptions::subscribe` operation apps use without recursing into Routing. Routing retains the resulting handles; Routers receive only complete current `SubscriptionState` values and perform no I/O or state transition. A Router that does not apply returns an empty `Ordinary` contribution; no current fact justifies a Router-wide refusal variant.

A Route retains one `RouterState` per configured Router. Its stable `RouterId`, exact supporting Queries and current contribution stay together, so inspection and reevaluation never depend on configuration order or reconstruct attribution from one merged map. When a support handle signals, Routing rereads that Router's complete current states, evaluates it once and commits a complete Route revision before signalling. There is no router-owned lifecycle, replacement callback, delta stream, special Router query type or polling path.

Each `RoutingWork` supplies stable targets. A contribution reports each target separately: unresolved, chosen, known-empty from a current value, or absent after every source in a non-empty exact set reaches `EOSE`. A stopped source cannot establish absence. No accepted value with no configured source remains unresolved and unsettled; no value with no pending source and at least one stopped source is unresolved and settled, with the exact `RelayReadEnd` inspectable in the supporting Subscription. A current accepted value with no configured source is `Chosen` or `KnownEmpty` and `Settled`, which remains nonterminal. Current choices and source progress are orthogonal, so one target can supply useful relays while its indexer replay remains unsettled. Routing unions ordinary choices per target and consults fallback contributions only while the Route has no ordinary choice. Duplicate relays for one target collapse while every reason remains.

A Route keeps its identity when its work changes. Routing acquires new supporting contributors and reads their current states before atomically replacing the work and contributions; obsolete contributors are released only after that commit. Late work for a superseded Route revision is ignored. Subscriptions tracks exact contributor identities, not a fallible counter, so dropping one Route cannot tear down a Query another Route still needs.

`Settled` describes the current exact source work and is not terminal. `EOSE` marks the transition from stored replay to live NIP-01 delivery; the supporting Subscription remains open and a later event can change a settled Route. A real accepted kind `10002` with no applicable relay is `KnownEmpty`. No accepted list after every indexer in a non-empty configured set reaches `EOSE` is `AbsentFromSources`, not a synthetic empty list or global absence. If any source instead stopped, the target remains `Unresolved`; when none is pending its progress may still be `Settled`.

A publication description contains only authored routing intent fixed at acceptance. Source-preserved tags introduced while rebasing cannot silently add recipients or mutate Route identity. An explicit event selection or publication never creates a Route.

## Router crates

Each Router is independently imported and satisfies the same pure contract:

```rust
AppRelays::new([relay]);
Outbox::new([indexer]);
RelayHints::new();
Fallback::new([relay]);
```

- `fava-router-app` contributes every configured app relay with no supporting Query.
- `fava-router-outbox` declares an explicit kind `10002` Query over every relevant author and configured indexer, then chooses from its complete current raw Subscription state.
- `fava-router-hints` contributes normalized reference hints and may use local-only Queries for accepted relay occurrences.
- `fava-router-fallback` contributes relays only while ordinary contributions currently choose none.

These are examples, not the complete set of possible Routers. No Router opens a connection, sees a Subscription handle, judges another Router or depends on upstream Route state.

## `fava-relays`

This crate owns Relay aggregates, NIP-11 documents, Connections, authentication state, `REQ`s, sent events and relay answers. It consumes relay-document demand and semantic read demand from Subscriptions plus signed send demand from Publications; Routing never supplies wire demand.

```rust
pub struct Relays;
pub struct Relay;
pub struct RelayRead;
pub struct RelaySend;
pub struct RelayRevision(u64);
pub struct ConnectionId;
impl Relays {
    fn relay(&self, relay: RelayUrl) -> Relay;
    fn relays(&self) -> Vec<Relay>;
}
impl Relay {
    fn url(&self) -> &RelayUrl;
    fn current(&self) -> RelayState;
    fn reload_document(&self);
    async fn changed(&self);
}
pub struct RelayState {
    pub revision: RelayRevision,
    pub document: RelayDocumentState,
    pub connections: Arc<[ConnectionState]>,
    pub reads: Arc<[RelayRead]>,
    pub sends: Arc<[RelaySend]>,
}
pub enum RelayDocumentState {
    NotLoaded,
    Loading { previous: Option<RelayDocument> },
    Loaded { document: RelayDocument },
    LoadFailed {
        previous: Option<RelayDocument>,
        reason: String,
    },
}
pub struct ConnectionState {
    pub id: ConnectionId,
    pub phase: ConnectionPhase,
}
pub enum ConnectionPhase {
    Open { authentication: AuthenticationState },
    Ended {
        reason: String,
        replacement: Option<ConnectionId>,
    },
}
```

A Relay is the stable view of one URL and may currently contain one NIP-11 document and several Connections. A usable `self` field is exposed as the relay's current public key; absent or malformed fields remain untyped raw material and yield no key. The first current demand for that key loads the document, a replacement Connection loads it again, and `reload_document` is the explicit app operation. A failed refresh retains the previous document; a successful document without a usable key removes the prior key. There is no periodic refresh.

A Connection is one physical socket. Its identity is minted only when that socket opens and remains as an ended row while current wire work or its replacement still refers to it. Reconnecting creates a new Connection, starts with no authenticated account and records the replacement on the ended Connection; results naming the ended Connection can settle nothing. There is no relay-wide latest-reset slot that loses concurrent resets. The first design has no finite reconnect ceiling: actual failures schedule awaited backoff while unfinished semantic demand remains, and demand removal stops further attempts. Failure count never becomes an `AttemptsExhausted` relay answer.

Subscriptions' and Publications' complete current demand levels are Relays' only wire-work ingress. Relays attaches to their wake signals at assembly and rereads those levels; it exposes no direct `read` or `send` operation that could create work outside the owning semantic lifecycle. `RelayState` exposes the resulting current `RelayRead` and `RelaySend` handles for inspection without letting inspection retain demand.

Relays reuses a compatible Connection or creates another when none exists. A Connection may carry reads and sends authored by at most one account, even before authentication; Alice's and Bob's sends never share it. Once authenticated as Alice it may still carry reads and Alice-authored sends, but never a Bob-authored send. Fava deliberately supports one authenticated account per Connection, although NIP-42 permits several; the extra-socket cost buys account isolation. Exact semantic contributor identities, rather than a count, retain Connections and shared wire work. The last contributor leaving closes the Connection; inspecting a Relay creates no demand.

`RelayRead` and `RelaySend` expose complete current Connection-qualified wire state plus a change signal:

```rust
pub struct ReadAttempt {
    pub connection: ConnectionId,
    pub request: SubscriptionId,
}
pub struct SendAttempt {
    pub connection: ConnectionId,
    pub event_id: EventId,
}
pub struct ReadAuthenticationRequired {
    pub attempt: ReadAttempt,
    pub message: String,
}
pub struct SendAuthenticationRequired {
    pub attempt: SendAttempt,
    pub message: String,
}
pub enum RelayReadState {
    WaitingForConnection { interrupted: Option<ReadAttempt> },
    Assembling { connection: ConnectionId },
    WaitingForAuthentication { required_by: ReadAuthenticationRequired },
    Reading {
        attempt: ReadAttempt,
        replay: ReplayProgress,
    },
    Ended(RelayReadEnd),
}
pub enum ReplayProgress {
    Pending,
    Eose,
}
pub enum RelayReadEnd {
    Closed { attempt: ReadAttempt, message: String },
    Authentication {
        required_by: ReadAuthenticationRequired,
        end: AuthenticationEnd,
    },
}
pub enum AuthenticationEnd {
    Declined { challenge: AuthenticationChallenge },
    Refused {
        challenge: AuthenticationChallenge,
        message: String,
    },
    Failed {
        challenge: AuthenticationChallenge,
        reason: String,
    },
}
pub enum RelaySendState {
    WaitingForConnection { interrupted: Option<SendAttempt> },
    WaitingForAuthentication { required_by: SendAuthenticationRequired },
    HandingOff(SendAttempt),
    AwaitingOk(SendAttempt),
    Ended(RelaySendEnd),
}
pub enum RelaySendEnd {
    Accepted { attempt: SendAttempt, message: String },
    Refused { attempt: SendAttempt, message: String },
    Authentication {
        required_by: SendAuthenticationRequired,
        end: AuthenticationEnd,
    },
}
impl RelayRead {
    fn filters(&self) -> &[Filter];
    fn current(&self) -> RelayReadState;
    async fn changed(&self);
}
impl RelaySend {
    fn event_id(&self) -> EventId;
    fn current(&self) -> RelaySendState;
    async fn changed(&self);
}
```

Before a `REQ` is handed off, the first uncovered read demand starts one fixed, non-sliding assembly window. Compatible demand arriving before that deadline is compiled into the same immutable `REQ`. `Assembling` exposes that wait when a compatible Connection already exists; demand waiting for a Connection remains `WaitingForConnection`, and an expired window does not delay handoff once one opens. The deadline is caused by demand and awaited; it is not a poll. After handoff, the same Relays-owned coverage relation either attaches new demand to an existing `REQ` that already covers it or opens another `REQ`. A live `REQ` is never widened or narrowed, and it closes only after its last contributor leaves.

`ReplayProgress` can never be stopped: it describes only a live `REQ` before or after `EOSE`. `RelayReadState::Ended` is the one wire-read ending, and `RelayReplayState::Stopped` is Subscriptions' derived source projection of that same `RelayReadEnd`; it is not another owner or another ending. `EOSE` therefore remains live `Reading` state. Read and send endings retain the exact attempt; authentication endings also retain the exact `auth-required:` answer that caused the wait. The current architecture implements NIP-01 `EOSE` only: extra array elements are tolerated and ignored. NIP-67 `more` and `auth` hints create no pagination, blocked-work fact or request recreation.

A socket ending moves only current unfinished reads and sends back to `WaitingForConnection`; a replacement uses a fresh `ConnectionId` and fresh `SubscriptionId`, and a current send reuses the same immutable event id. Work already stopped by `CLOSED` or an `AuthenticationEnd`, accepted by `OK true`, refused by non-authentication `OK false`, or withdrawn before handoff is not recreated merely because a connection changes. A withdrawn send already awaiting `OK` may consume that exact answer while its Connection remains open but is not recreated after interruption. The first design has no finite connection-attempt ceiling: while semantic demand remains, actual connection failures lead to awaited backoff and another attempt. Silence while connected leaves a read pending or a current send awaiting `OK`; it creates no ending. Dropping Subscription demand withdraws the read rather than manufacturing `Cancelled`, and dropping a Publication handle does not withdraw its durable send demand. There is no polling and no retry operation in Subscriptions or Publications.

[Authentication](authentication.md) is one Relays-owned state machine with one app policy for read and send challenges:

```rust
pub struct AuthenticationState {
    pub authenticated_as: Option<PublicKey>,
    pub attempt: AuthenticationAttempt,
}
pub enum AuthenticationAttempt {
    NoChallenge,
    Deciding { challenge: AuthenticationChallenge },
    Signing {
        challenge: AuthenticationChallenge,
        account: PublicKey,
    },
    Answering {
        challenge: AuthenticationChallenge,
        account: PublicKey,
        event_id: EventId,
    },
    Ended(AuthenticationEnd),
}
pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub connection: ConnectionId,
    pub text: String,
    pub required_account: Option<PublicKey>,
}
pub enum AuthenticationDecision {
    Authenticate { account: PublicKey },
    Decline,
}
pub trait AuthenticationPolicy: Send + Sync {
    async fn decide(
        &self,
        challenge: AuthenticationChallenge,
    ) -> AuthenticationDecision;
}
```

A pending policy future is the deferral; no authenticator object, pending registry or second answer API exists. `NoChallenge` means only that no challenge occasion is current; `authenticated_as` independently says what the relay has accepted. Relays records `Deciding` before invoking policy. Every later phase and `AuthenticationEnd` retains the same exact `AuthenticationChallenge`. Any later `AUTH` on the same open Connection replaces the current attempt, including `Ended`, without clearing `authenticated_as`; late work for the replaced challenge settles nothing. `required_account` is the account already binding the Connection through accepted authentication or authored send demand, and is `None` only for an unbound Connection. A present value constrains `Authenticate`; a challenge cannot move to another socket and a Connection cannot change accounts. While a `Deciding` Connection remains unbound, it is incompatible with authored send demand, which uses another Connection rather than changing the policy's input beneath it. Accounts supplies the chosen signer's current capability. Relays sends the signed kind `22242` body in an `AUTH` message; it does not create a Publication or accepted Event.

App decline, relay refusal of AUTH, or local failure to answer ends only exact `RelayRead` and `RelaySend` work blocked on that occasion, using the same `AuthenticationEnd`. It is not a connection failure, rejected Publication or empty Subscription result. Other Connections and work continue. Only `OK true` for the kind `22242` response sets `authenticated_as` and returns the attempt to `NoChallenge`; `restricted:` after that is a final refusal of exact wire work, not another authentication attempt.

## Storage implementations

`fava-events` defines the required `EventStore` contract. The app must supply exactly one implementation when constructing Events. `fava-event-store-memory` supplies the MVP implementation:

```rust
pub struct MemoryEventStore { /* private */ }
impl MemoryEventStore {
    fn new() -> Self;
}
```

Later SQLite, document or key-value implementations may replace it without changing owner or app query APIs.

`fava-publications` defines the required `PublicationStore` contract. `fava-publications-redb` is the MVP's durable implementation; an in-memory implementation is useful for owner tests. Publications owns queue meaning and transitions, while the store owns persistence mechanics.

## Signer implementations

`fava-signer-*` crates implement `Signer` and carry only dependencies intrinsic to that signer:

```rust
LocalSigner::new(secret_key);
BrowserSigner::new(...);
RemoteSigner::new(...);
```

The exact implementation crate names remain open. Apps using one signer do not need dependencies for another.

## Protocol packages

A protocol package constructs `Query<T>`, `ValueSet<T>`, pure typed projections, `EventBuilder`, `EventEdit` and tolerant decoded values. It does not register runtime behavior or add another subscription lifecycle.

```rust
let articles = articles::by(alice);          // Query<Article>
let follow = follows::add(bob);              // EventEdit
let group_note = groups::note(group, text);  // EventBuilder
let article_subscription = fava.subscribe(articles);
fava.publish(follow).await?;
fava.publish(group_note).await?;
```

Nested protocol combinators remain ordinary expressions:

```rust
let groups = simple_groups::saved_by(
    follows::followed_by(CurrentAccount::key()),
);
let states: Query<SimpleGroupState> = simple_groups::state_of(groups);
let group_subscription = fava.subscribe(states);
for group in group_subscription.current().result.iter() {
    if let Some(metadata) = group.metadata() {
        println!("{:?}", metadata.name());
    }
}
```

The exact function names are illustrative. The single `subscribe` operation and typed current result are not: an app does not manually open intermediate subscriptions or pass an untyped event snapshot into a decoder that cannot say which query produced it.

Unknown kinds and malformed unrelated tags remain available as raw event material. Protocol packages read what they understand and preserve what they do not author.

## Deliberately unsettled

This sketch does not settle:

- exact ownership of shared value types such as `Query`, `EventBuilder` and Nostr identifiers;
- concrete collection, borrowing or async trait types;
- exact Rust spellings and storage layout for the settled closed query plan, typed selection families and bound-match projection input;
- future query operations beyond the current account root, tolerant field or same-row extraction, compatible set algebra, per-value selection instantiation and relay-author qualification;
- every refusal and protocol failure type;
- foreign-language bindings;
- the final crate count.

Those details should change when exercising this shape exposes awkwardness. The ownership boundaries, explicit-relay bypass, current-state handles and single app verbs `subscribe` and `publish` are the constraints the next revision must preserve.
