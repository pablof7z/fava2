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
    fn publications(&self) -> Publications;
    fn publication(&self, id: PublicationId) -> Option<Publication>;
    fn relay(&self, relay: RelayUrl) -> Relay;
    fn relays(&self) -> Vec<Relay>;
}
```
`publications()` exposes the Publications owner's current process condition; `publication(id)` delegates lookup to that same owner and is the reconciliation door for an attempted acceptance whose store commit was indeterminate. Neither operation creates, resumes or retries work.
The one-call wrappers only bind one publication choice and delegate to the same primitive:
```rust
fava.subscribe(Query::events().kinds([1]).from([relay])); // explicit read
fava.to([relay]).publish(note).await?;      // bypasses every publication router
fava.with_account(alice).publish(note).await?;
let signed = fava.with_account(alice).sign(builder).await?;
```
An account override does not change the current account. Direct `sign` returns a signed event without creating a Publication, accepted Event or relay work; passing that Event to `publish` later creates ordinary durable publication work. Its signature fixes its author, and that author is the account required by its send demand. Accounts supplies the same signer primitive used by Publications and NIP-42. Explicit relays do not merge with routed relays. Read source policy lives only in Query; there is no second `Fava::from` representation that could disagree with nested selection source policies.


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
    pub relays: Arc<[SubscriptionRelay]>,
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
pub struct SubscriptionRelay {
    pub relay: RelayUrl,
    pub state: SubscriptionRelayState,
}
pub enum SubscriptionRelayState {
    Pending,
    Live,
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
        publication_ids: Arc<[PublicationId]>,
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
`BoundMatch<V>` exposes the complete binding `value` and ordinary `event_match`, not an internal query-node id, materialized `EventSelection`, NIP-01 filter, wire subscription id or subscription-relay state. One accepted event may appear in two bound matches if it satisfies two distinct binding values. That multiplicity preserves correlation for projection; it does not duplicate the raw match view.
Every materialized event selection carries exactly one `ReadRelays<R>` value. `Routed` asks the current Route and permits matching accepted local events from any occurrence. `From(relays)` asks exactly those relays, bypasses Routing and still permits every matching accepted local event. `OnlyFrom(relays)` asks exactly those relays and additionally requires an Events-owned occurrence in that same set. The single three-way value is deliberate: separate acquisition and matching fields would admit unsupported combinations such as routing acquisition with a fixed occurrence restriction, or two exact relay sets that disagree.
Before composition or typed projection, `from(relays)` and `only_from(relays)` set this value on that selection. Nested selections keep their own value; there is no outer override that can rewrite correlated group relays. An explicit empty `From` is local-only. An explicit empty `OnlyFrom` matches nothing. Both remain distinct from a currently empty `Routed` selection, whose Route stays live. No current reactive binding value materializes no selection at all; it is not any of those empty cases. Selection-result normalization includes the mode and exact set. Derived acquisition normalization may still let `From(R)` and `OnlyFrom(R)` over equal filters share relay demand and one wire `REQ`; their matcher nodes and results remain distinct.
A reactive `EventSelectionTemplate<V>` carries the same three modes. A `ValueField<V, T>` identifies one scalar already present in the complete value's structural schema; it does not extract with a callback or compute a new value. Protocol packages use those field tokens to bind filter values and one `From` or `OnlyFrom` relay, then `ValueSet::select` creates the selection family. Materialization resolves the fixed-or-bound expression to the ordinary concrete `ReadRelays<Arc<[RelayUrl]>>`; no callback or hidden discriminator supplies source policy.
`authored_by_relay` is one additional closed predicate. It requires the bound event author to equal the usable NIP-11 `self` key currently owned by the Relay named through that field. It creates inspectable relay-document demand and a dependency on Relay state. The broader raw event remains in `SubscriptionState.matches`; only qualified bound matches enter the typed projection. Its source reports `CurrentRelayAuthor::Unknown` until a usable key exists.
Illustratively, `simple_groups::state_of` lowers to one template that binds its `d` value from `SimpleGroup::ID`, its `OnlyFrom` relay from `SimpleGroup::RELAY`, and its relay-author predicate from that same relay field. Those tokens name fields already created by tolerant same-row extraction. They are inert graph references, not protocol registration.
`SubscriptionState` keeps generic current matches, the complete current typed result and source state separate. Each `SubscriptionSource` names one materialized semantic event selection. Its `route` is the exact Route retained for `Routed` and is `None` for `From` and `OnlyFrom`; no separate route-inspection call creates another Route. The selection's `ReadRelays` value says whether its relays are Route-controlled or fixed, and the entry separately reports current relay-set progress and one `SubscriptionRelayState` at each relay. `Pending` deliberately combines connection waiting, request assembly, authentication waiting and a live request before `EOSE`; the exact wire phase remains on `RelayReadState`. `Live` means that relay sent `EOSE` and the request remains open for later events. `Stopped` retains Relays' `RelayReadEnd` as a derived projection, not a second ending. When relay-author qualification is present, `relay_author` reports the current usable key or `Unknown`; it is `None` when the selection has no such predicate. A stopped source is not empty data or a projection error. A correlated `(group id, relay)` therefore has its own source entry without exposing wire filters or an internal query-node id. Source entries describe availability; a projector does not parse them to recover a bound match. `Settled` describes current progress, not permanence; a routed selection, reactive input, connection reset or accepted replacement may change the entry again. No events plus `Unsettled`, no events after every current source became `Live`, and a `Stopped` source are distinct; none claims global absence.
`matches` is always available, so a typed projection cannot hide an unrecognized or partly readable event. For a raw `Query<EventMatch>`, `result` shares those same matches rather than creating another event copy. Accepted events and pending Publications remain distinct:
```rust
impl EventMatch {
    fn author(&self) -> PublicKey;
    fn kind(&self) -> Kind;
    fn tags(&self) -> &[Tag];
    fn content(&self) -> &str;
    fn event_id(&self) -> Option<EventId>;
    fn publication_ids(&self) -> &[PublicationId];
}
```
For `EventMatch::Event`, `publication_ids` is the complete derived set of current durable Publications whose event id names that accepted Event. Events does not store it. The set may contain several identities when an app publishes the same signed bytes again; the event remains one match while each Publication remains independently inspectable. For `EventMatch::Publication`, exactly one stable publication id exists; `event_id()` remains `None` before signing and returns the candidate id after signing while Events acceptance is still outstanding.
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
    /* one coherent read door and one Events-decided atomic transaction door */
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
`Events::new` requires an EventStore; omitting one cannot create an Events owner. `MemoryEventStore` is the MVP choice and loses accepted events on process exit. It retains every accepted event fact until then and has no capacity or eviction operation. Its change descriptions are bounded independently, so an old revision receives `SnapshotRequired` rather than forcing event eviction. Its `read` and `transact` operations return no operational store failure: it performs no I/O or protocol validation, has no capacity refusal and does not convert allocation or internal invariant failure into `EventAcceptanceError::Store`. Future SQLite, document or key-value implementations satisfy the same Events-owned transaction, read and bounded-change contract without exposing database operations to apps or Subscriptions; a fallible implementation still needs a settled non-polling transition for autonomous expiry failure before it can claim complete expiry liveness.
The store contract has two semantic doors even though the exact Rust borrowing and transaction types remain provisional. `read` exposes one coherent revision with the exact lookups, ordered candidate reads and bounded changes Events needs. `transact` runs an Events-supplied decision against one coherent read and commits its event, occurrence, lifecycle, revision, change-description and derived-index mutation together or commits nothing. An empty mutation advances no revision. The store neither interprets a protocol nor signals dependants; Events alone decides and publishes the committed current level.
`accept` is the only event-validity door. It verifies a new id and signature once. Equal bytes under an already accepted id return the existing `EventRecord` without another signature check; a local replay changes no state or revision, while a new relay occurrence commits that occurrence and advances the revision. Different bytes claiming the known id are `BadId`. `BadId` and `BadSignature` are the only event refusals; malformed protocol-specific fields remain accepted raw material. `Store` means Events could not commit its invariants and therefore accepted nothing. A locally signed Publication enters through this operation before it can become send demand; local acceptance records no relay occurrence. Events returns that exact result to Publications without storing the publication id or lifecycle.
`select` returns accepted current truth and the revision it came from. For matching, Events derives one occurrence predicate from the selection: `Routed` and `From` accept any matching local event, while `OnlyFrom(relays)` requires a recorded occurrence at one of those relays. Events does not route or acquire from the listed relays. `changes_since` returns affected ids and coordinates through a newer revision, or requires a new snapshot when that history is no longer retained. `changed()` only wakes Subscriptions to call one of those level reads; it is never the change record itself.
Apps ordinarily reach Events through a `Subscription`. Direct reads exist for other owners that need a specific accepted event or current winner, not as a competing subscription API.


## `fava-publications`
This crate owns durable app intentions, signing progress, at most one event id per Publication, destinations, relay-and-event-qualified outcomes and whether this process can still advance them.
```rust
pub struct Publications { /* private */ }
pub trait PublicationStore: Send + Sync {
    /* provisional queue snapshot and atomic-transition operations */
}
pub enum PublicationCommit {
    Committed,
    Failed(PublicationCommitFailure),
}
pub enum PublicationCommitFailure {
    Aborted { reason: String },
    Indeterminate { reason: String },
}
pub struct Publication;
pub struct PublicationId;
pub struct PublicationInput {
    pub change: PublicationChange,
    pub relays: WriteRelays,
}
pub enum PublicationChange {
    Draft(EventBuilder),
    Signed(Event),
}
pub enum WriteRelays {
    Routed,
    To(Arc<[RelayUrl]>),
}
pub enum PublicationsCondition {
    Running,
    Failed(PublicationStoreFailure),
}
pub struct PublicationStoreFailure {
    pub publication_id: PublicationId,
    pub commit: PublicationCommitFailure,
}
pub struct PublicationsState {
    pub condition: PublicationsCondition,
    pub publications: Arc<[PublicationState]>,
}
impl Publications {
    fn new(store: Arc<dyn PublicationStore>) -> Result<Self, PublicationStoreOpenError>;
    async fn publish(
        &self,
        publication: PublicationInput,
        account: Option<PublicKey>,
    ) -> Result<Publication, PublishError>;
    fn publication(&self, id: PublicationId) -> Option<Publication>;
    fn current(&self) -> PublicationsState;
    async fn changed(&self);
}
impl Publication {
    fn id(&self) -> PublicationId;
    fn current(&self) -> PublicationState;
    fn route(&self) -> Option<Route>;
    async fn changed(&self);
}
```
`Publications::new` requires an opened PublicationStore and reconstructs only its durable contents. The MVP supplies a redb-backed implementation, while Publications remains unaware of redb. `PublicationCommit::Committed` means the complete transition is durable. `PublicationCommitFailure::Aborted` means it is absent and the same store remains usable. `Indeterminate` means it is atomically complete or absent but requires close and reopen to discover which. A store that cannot prove absence and continued usability must return `Indeterminate`.
`Draft` and `Signed` are the complete `PublicationChange` variants. A draft contains one complete unsigned event body and needs signing; a signed event has one immutable author and event id and starts at Events acceptance without invoking Accounts. `PublicationInput` carries that change and exactly one `WriteRelays` value. `Routed` creates a Route; `To` records the exact set, including an empty set, and invokes no Router. `Fava::to` and protocol extensions such as NIP-29 group binding write this same value rather than passing a second relay argument. One `publish` operation accepts either change and returns the same `Publication` lifecycle. `with_account` selects the author only for input that still needs signing; it cannot override `Signed`.
A replaceable update is an ordinary `Draft`. Before `publish`, a pure protocol constructor receives the app-selected accepted `EventRecord`, preserves source fields it does not change and returns one complete `EventBuilder`. Publications stores that builder, produces at most one event id and never asks Events for a newer base. A concurrent winner may make the update stale; it does not mutate this Publication, and incorporating it requires another builder and another Publication. Concurrent Publications for one coordinate remain independent, each with one event and delivery ledger, while Events alone chooses the current NIP-01 winner.
```rust
pub struct PublicationState {
    pub condition: PublicationsCondition,
    pub relays: WriteRelays,
    pub materialization: MaterializationState,
    pub destinations: Arc<[DestinationState]>,
}
pub enum MaterializationState {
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
    pub delivery: Option<EventDelivery>,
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
    Stopped { reason: RelaySendStop },
}
impl PublicationState {
    fn is_terminal(&self) -> bool;
    fn all_destinations_accepted(&self) -> bool;
}
```
Each `PublicationState` carries the same owner condition so a waiter needs only its existing handle. A post-acceptance store failure wakes that handle after `Failed` and the frozen last committed publication fields are readable. It starts no more effects, exposes no send demand and rejects new publication acceptance. It is neither a materialization ending nor terminality. There is no in-place recovery operation; a new owner is constructed from a reopened store, while old handles remain failed. `publication(id)` lets the app reconcile an indeterminate initial acceptance using the id returned in that error.
Connection state is not copied into `PublicationState`; the app reads the corresponding `Relay`. `relays` is the immutable destination mode accepted with the Publication, not a second current route projection. Each destination has no delivery until Events acceptance and then exactly one `EventDelivery` for the Publication's event id. An unanswered delivery remains `Waiting` rather than becoming failure. `Stopped` records that exact wire work ended locally, such as after authentication decline; it does not rewrite the whole Publication as rejected.
`is_terminal()` is derived from the durable fields and does not store another outcome. It is true only for `WriteRelays::To(D)`, when materialization has ended as `SigningRefused`, `EventRefused` or `EventAcceptanceFailed`, or when materialization is `Accepted` and every relay in `D` has an exact terminal delivery for that event id. `Accepted`, `Refused` and `Stopped` deliveries are terminal; `Waiting` is not. An explicit empty set is terminal once materialization is accepted. `all_destinations_accepted()` is true only for a non-empty `To(D)` whose materialization is accepted and whose exact deliveries are all `Accepted`. Both methods remain false for `Routed`; current Route settlement and current terminal deliveries cannot close a live destination set. `PublicationsCondition::Failed` changes neither predicate.
`Waiting` does not imply that a send exists. An acquired destination has no `EventDelivery` while the publication is unsigned or while its signed candidate awaits Events acceptance. No `RelaySend` is created until Events has committed that signed event and Publications has consumed the result in its next owner-local transition.
`route()` returns the live Route for implicit work and `None` for explicit work. Its current state exposes target resolution and supporting Subscription states separately from the publication's durable destinations and event-qualified deliveries.
For implicit work, `Publications` atomically unions current Route choices and reasons into the durable destination ledger. It exposes semantic send demand only while the owner is `Running`, for the Publication's Events-accepted signed event and a committed destination whose delivery for that event id is unfinished. Later Route revisions can add destinations or reasons but cannot remove a destination, erase an event-qualified outcome or create another publication. A later destination receives that same signed event id. A newer accepted winner for the same replaceable coordinate changes Events' current result but never changes this Publication, its event id or its durable send demand.
Signing and Events acceptance remain separate transitions. Publications keeps the pending projection eligible after recording a signed candidate. Events independently verifies and commits it. During the possible overlap, Subscriptions correlates the candidate using Publications' stable `PublicationId` and current event id, exposes the Events-owned match and suppresses the pending projection. Only after Events returns committed acceptance does Publications retire that projection in its next transition and expose the signed event as send demand.
An Events refusal moves the current materialization to `EventRefused`; inability to commit Events state moves it to `EventAcceptanceFailed`. Both retain the pending projection, create no send demand and remain inspectable after restart. They do not become relay refusals or reject the already accepted Publication. Neither retries automatically. For explicit work they make `is_terminal()` true; another attempt is a new Publication. A crash while acceptance is still `AwaitingEventAcceptance`, including the overlap after Events committed, is recovered by reading both current owner states and replaying the same acceptance idempotently; no cross-owner transaction or repair poll is used.
For explicit work, acceptance records exactly the relays in `WriteRelays::To`, including an empty list. No `Route` exists, no supporting discovery runs and later router changes cannot add destinations. A successful Publications transaction records a terminal materialization or delivery before the corresponding work is withdrawn and before `changed()` wakes the app.
`Publications` does not fetch kind `10002`, open connections or authenticate. It exposes work needing a signature, route or delivery and records results returned by the owners of those effects.
### Signed authors outside Accounts
`PublicationChange::Signed` has no Account lookup or signer precondition. Publications durably accepts the supplied bytes, Events alone verifies them, and accepted bytes become send demand under their signature-fixed author even when that author is absent from Accounts. `with_account` and the current account are irrelevant.
That author still binds the Connection. If its send is blocked by NIP-42, `AuthenticationChallenge.required_account` names it; another Account cannot answer. A relay that does not require authentication can accept the event without Fava ever possessing its signing key.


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
A recovered account may have no attached signer. Existing publications that still need signing can wait for reattachment; new work that still needs signing and names an unattached account is refused before acceptance. Publishing an already signed `Event` bypasses Accounts because its signature already fixes its author.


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
    fn replace_read(
        &self,
        route: &Route,
        expected: RouteRevision,
        read: RoutedRead,
    );
}
impl Route {
    fn current(&self) -> RouteState;
    async fn changed(&self);
}
```
`RoutedRead` contains only the materialized event axes that Routers need; source mode is absent because constructing it already proves the originating selection was `ReadRelays::Routed`. `From` and `OnlyFrom` cannot inhabit `RoutingWork::Read`.
The types are illustrative; the two Router operations and their value flow are required. `reads` returns ordinary raw Queries keyed by normalized Query identity. Every acquisition-bearing selection in them is explicit, so Routing can open each through the same synchronous `Subscriptions::subscribe` operation apps use without recursing into Routing. Routing retains the resulting handles; Routers receive only complete current `SubscriptionState` values and perform no I/O or state transition. A Router that does not apply returns an empty `Ordinary` contribution; no current fact justifies a Router-wide refusal variant.
A Route retains one `RouterState` per configured Router. Its stable `RouterId`, exact supporting Queries and current contribution stay together, so inspection and reevaluation never depend on configuration order or reconstruct attribution from one merged map. When a support handle signals, Routing rereads that Router's complete current states, evaluates it once and commits a complete Route revision before signalling. There is no router-owned lifecycle, replacement callback, delta stream, special Router query type or polling path.
Each `RoutingWork` supplies stable targets. A contribution reports each target separately: unresolved, chosen, known-empty from a current value, or absent after every source in a non-empty exact set becomes `Live`. A stopped source cannot establish absence. No accepted value with no configured source remains unresolved and unsettled; no value with no pending source and at least one stopped source is unresolved and settled, with the exact `RelayReadEnd` inspectable in the supporting Subscription. A current accepted value with no configured source is `Chosen` or `KnownEmpty` and `Settled`, which remains nonterminal. Current choices and source progress are orthogonal, so one target can supply useful relays while an indexer remains `Pending`. Routing unions ordinary choices per target and consults fallback contributions only while the Route has no ordinary choice. Duplicate relays for one target collapse while every reason remains.
A routed-read Route keeps its identity when reactive values replace its `RoutedRead`. `replace_read` cannot accept `RoutingWork::Publish`. Routing acquires new supporting contributors and reads their current states before atomically replacing the read work and contributions; obsolete contributors are released only after that commit. Late work for a superseded Route revision is ignored. Subscriptions tracks exact contributor identities, not a fallible counter, so dropping one Route cannot tear down a Query another Route still needs.
`Settled` describes the current exact source work and is not terminal. `EOSE` changes that indexer's `SubscriptionRelayState` from `Pending` to `Live`; the supporting Subscription remains open and a later event can change a settled Route. A real accepted kind `10002` with no applicable relay is `KnownEmpty`. No accepted list after every indexer in a non-empty configured set is `Live` is `AbsentFromSources`, not a synthetic empty list or global absence. If any source instead stopped, the target remains `Unresolved`; when none is pending its progress may still be `Settled`.
A publication description is fixed from the complete publication input at acceptance. Publication Routes expose no work-replacement operation. A protocol update has already preserved or changed its tags, so no later winner can add recipients or mutate Route identity. An explicit event selection or publication never creates a Route.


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
    pub required_account: Option<PublicKey>,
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
A Connection is one physical socket. Its identity is minted only when that socket opens and remains as an ended row while current wire work or its replacement still refers to it. `required_account` is the complete current public-key compatibility constraint; it may name an author absent from Accounts and is independent of successful authentication. Reconnecting creates a new unbound Connection and records the replacement on the ended Connection; results naming the ended Connection can settle nothing. There is no relay-wide latest-reset slot that loses concurrent resets. The first design has no finite reconnect ceiling: actual failures schedule awaited backoff while unfinished semantic demand remains, and demand removal stops further attempts. Failure count never becomes an `AttemptsExhausted` relay answer.
Subscriptions' and Publications' complete current demand levels are Relays' only wire-work ingress. Relays attaches to their wake signals at assembly and rereads those levels; it exposes no direct `read` or `send` operation that could create work outside the owning semantic lifecycle. `RelayState` exposes the resulting current `RelayRead` and `RelaySend` handles for inspection without letting inspection retain demand.
Relays reuses a compatible Connection or creates another when none exists. A new Connection starts with `required_account: None`. Its first authored send or accepted account choice for an unbound challenge sets that field once; it never changes on the open socket, demand removal does not clear it, and an ended row retains it. `AuthenticationState.authenticated_as`, when present, equals it but remains a separate relay-accepted fact. Alice's and Bob's sends therefore never share a Connection. Fava deliberately supports one authenticated account per Connection, although NIP-42 permits several; the extra-socket cost buys account isolation. Exact semantic contributor identities, rather than a count, retain Connections and shared wire work. The last contributor leaving closes the Connection; inspecting a Relay creates no demand.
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
        phase: RelayReadPhase,
    },
    Ended(RelayReadEnd),
}
pub enum RelayReadPhase {
    BeforeEose,
    Live,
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
pub struct RelaySendStop {
    pub required_by: SendAuthenticationRequired,
    pub end: AuthenticationEnd,
}
pub enum RelaySendEnd {
    Accepted { attempt: SendAttempt, message: String },
    Refused { attempt: SendAttempt, message: String },
    Stopped(RelaySendStop),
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
`RelayReadPhase` can never be stopped: it says whether a live `REQ` is still before `EOSE` or has entered live delivery. `RelayReadState::Ended` is the one wire-read ending, and `SubscriptionRelayState::Stopped` is Subscriptions' derived source projection of that same `RelayReadEnd`; it is not another owner or another ending. `EOSE` therefore changes the phase to `Live` without ending `Reading`. Read and send endings retain the exact attempt. `RelaySendStop` is only the local authentication ending and retains both the exact `auth-required:` answer and `AuthenticationEnd`; accepted and relay-refused endings cannot inhabit `DeliveryState::Stopped`. The current architecture implements NIP-01 `EOSE` only: extra array elements are tolerated and ignored. NIP-67 `more` and `auth` hints create no pagination, blocked-work fact or request recreation.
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
A pending policy future is the deferral; no authenticator object, pending registry or second answer API exists. `NoChallenge` means only that no challenge occasion is current; `authenticated_as` independently says what the relay has accepted. Relays records `Deciding` before invoking policy. Every later phase and `AuthenticationEnd` retains the same exact `AuthenticationChallenge`. Any later `AUTH` on the same open Connection replaces the current attempt, including `Ended`, without clearing `authenticated_as`; late work for the replaced challenge settles nothing. `AuthenticationChallenge.required_account` is the immutable snapshot of `ConnectionState.required_account` taken when that challenge arrived. A present value constrains `Authenticate`; when absent, accepting the policy's account choice sets the Connection requirement while entering `Signing`. The challenge cannot move to another socket and a Connection cannot change accounts. While a `Deciding` Connection remains unbound, it is incompatible with authored send demand, which uses another Connection rather than changing the policy's input beneath it. Accounts supplies the chosen signer's current capability. Relays sends the signed kind `22242` body in an `AUTH` message; it does not create a Publication or accepted Event.
App decline, relay refusal of AUTH, or local failure to answer ends only exact `RelayRead` and `RelaySend` work blocked on that occasion, using the same `AuthenticationEnd`. It is not a connection failure, rejected Publication or empty Subscription result. Other Connections and work continue. Relays applies each policy, signer or handoff completion only while the same challenge and expected phase remain current on the same Connection. An `OK true` sets `authenticated_as` and returns the attempt to `NoChallenge` only while that Connection's current attempt is `Answering` with the exact kind `22242` event id named by the answer; `restricted:` after accepted authentication is a final refusal of exact wire work, not another authentication attempt.


## Storage implementations
`fava-events` defines the required `EventStore` contract. The app must supply exactly one implementation when constructing Events. `fava-event-store-memory` supplies the MVP implementation:
```rust
pub struct MemoryEventStore { /* private */ }
impl MemoryEventStore {
    fn new() -> Self;
}
```
`MemoryEventStore` has no returned operational failure from `read` or `transact`, so the MVP expiry state machine has no failed-store transition. Later SQLite, document or key-value implementations may replace it without changing Events, Subscriptions or protocol APIs. The store's single coherent `read` door includes the earliest not-yet-processed NIP-40 expiration deadline. Events, not the store, awaits that exact deadline and submits the due-time decision through `transact`; no implementation needs a maintenance poll. A fallible implementation cannot yet be adopted: the Events-visible blocked state and non-polling recovery input for a failed autonomous transaction remain unsettled.
`fava-publications` defines the required `PublicationStore` contract. `fava-publications-redb` is the MVP's durable implementation; an in-memory implementation is useful for owner tests. Publications owns queue meaning and transitions, while the store owns persistence mechanics. The redb implementation explicitly requests immediate durability before returning `Committed`. It returns `Aborted` only after a proved rollback that leaves the store usable; an ordinary commit error is `Indeterminate`, fails the owner and requires reconstruction from a reopened store.


## Signer implementations
`fava-signer-*` crates implement `Signer` and carry only dependencies intrinsic to that signer:
```rust
LocalSigner::new(secret_key);
BrowserSigner::new(...);
RemoteSigner::new(...);
```
The exact implementation crate names remain open. Apps using one signer do not need dependencies for another.


## Protocol packages
A protocol package constructs `Query<T>`, `ValueSet<T>`, pure typed projections, complete `EventBuilder` values and tolerant decoded values. It does not register runtime behavior or add another subscription lifecycle.
```rust
let articles = articles::by(alice);          // Query<Article>
let follow = follows::add(current_follow.record(), bob); // EventBuilder
let group_note = groups::note(group, text);  // EventBuilder
let article_subscription = fava.subscribe(articles);
fava.with_account(current_follow.record().event().pubkey)
    .publish(follow).await?;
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
