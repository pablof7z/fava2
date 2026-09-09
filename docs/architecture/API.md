# Provisional API
An app can subscribe, publish and inspect current state through one predictable set of handles while each crate retains its own state and effects.
This is a plausibility sketch, not an exhaustive symbol inventory. Names and exact Rust types remain provisional. The important shape is what an app can ask for, what it gets back, and which owner answers.


## Shared shape
Every long-lived operation returns a handle with the same two operations:
```rust
handle.snapshot();
let mut live = handle.live();
live.changed().await?;
```
`snapshot()` reads the handle owner's latest complete committed state. Each `live()` view has an independent cursor; `changed()` only wakes the caller to read the level again. No handle requires replaying notifications to discover what is true, and no read waits for every dependency to become globally quiet.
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
    Query::events([Filter::new().kind(Kind::TextNote)])
        .authors([Query::fixed(alice)]),
);
let publication = fava.publish(note).await?;
```
The main app-facing operations are provisionally:
```rust
impl Fava {
    fn subscribe<T>(&self, query: Query<T>) -> Result<Subscription<T>, StoreError>;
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
fava.subscribe(Query::from([Filter::new().kind(Kind::TextNote)], [relay]))?;
fava.to([relay]).publish(note).await?;      // bypasses every publication router
fava.with_account(alice).publish(note).await?;
let signed = fava.with_account(alice).sign(builder).await?;
```
An account override does not change the current account. Direct `sign` returns a signed event without creating a Publication, accepted Event or relay work; passing that Event to `publish` later creates ordinary durable publication work. Its signature fixes its author, and that author is the account required by its send demand. Accounts supplies the same signer primitive used by Publications and NIP-42. Explicit relays do not merge with routed relays. Read source policy lives only in Query; there is no second `Fava::from` representation that could disagree with nested selection source policies.


## `fava-queries` and `fava-subscriptions`

`fava-queries` owns the one inert public description and accepted-result
language. `fava-subscriptions` owns its ordinary retained execution.

```rust
pub struct Query<T>;
pub struct QueryResult<T>;
pub struct QueryValue<T>;
pub enum EventSource { Routed(RoutedRead), From(BTreeSet<RelayUrl>), OnlyFrom(BTreeSet<RelayUrl>) }

impl Query<Event> {
    fn events(filters: impl IntoIterator<Item = Filter>) -> Self;
    fn from(filters: impl IntoIterator<Item = Filter>, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    fn only_from(filters: impl IntoIterator<Item = Filter>, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    fn authors(self, authors: impl IntoIterator<Item = Query<PublicKey>>) -> Self;
    fn authored_by_relay_document(self, relay: RelayUrl) -> Self;
}
impl<T> Query<T> {
    fn fixed(value: T) -> Self;
    fn live(value: Live<T>) -> Self;
    fn filter_map<U>(self, f: impl Fn(&T) -> Option<U> + Send + Sync + 'static) -> Query<U>;
    fn flat_map<U, I>(self, f: impl Fn(&T) -> I + Send + Sync + 'static) -> Query<U>
    where I: IntoIterator<Item = U>;
    fn union(queries: impl IntoIterator<Item = Query<T>>) -> Self;
}
impl<T> QueryResult<T> {
    fn values(&self) -> &[QueryValue<T>];
    fn iter(&self) -> impl Iterator<Item = &QueryValue<T>>;
    fn sources(&self) -> &[SourceRecord];
}
impl<T> QueryValue<T> {
    fn value(&self) -> &T;
    fn value_arc(&self) -> Arc<T>;
    fn associations(&self) -> &[ValueAssociation];
}
impl Subscriptions {
    fn subscribe<T>(&self, query: Query<T>) -> Result<Subscription<T>, StoreError>;
}
impl<T> Subscription<T> {
    fn snapshot(&self) -> Arc<SubscriptionState<T>>;
    fn live(&self) -> Live<SubscriptionState<T>>;
}
```

Every event leaf preserves its complete native filter and independent captured
source. Fixed, live, event, and relay-document inputs retain typed associations
through `filter_map`, `flat_map`, nested queries, and protocol aggregation.
Author-producing branches union and deduplicate public keys; no values means no
event request, never an unrestricted filter.

`SubscriptionState::accepted()` is the immutable `QueryResult<T>`.
`QueryResult::sources()` keeps unfinished input, processed EOSE, acceptance
failure, refusal, and later interruption as distinct facts. The existing
pending-publication observation remains separately available through
`SubscriptionState::pending()`; drafts never become typed callback or router
inputs. See [queries](queries.md) and [subscriptions](subscriptions.md).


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
    fn current(&self) -> Result<EventSnapshot, StoreError>;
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
`route()` returns the retained immutable publication-route source for implicit work and `None` for explicit work. Its current state exposes only its revision and current relay/reason destinations; target resolution and supporting Subscription states remain on the corresponding read Route rather than becoming publication state.
For implicit work, `Publications` atomically unions current Route choices and reasons into the durable destination ledger. It exposes semantic send demand only while the owner is `Running`, for the Publication's Events-accepted signed event and a committed destination whose delivery for that event id is unfinished. Later Route revisions can add destinations or reasons but cannot remove a destination, erase an event-qualified outcome or create another publication. A later destination receives that same signed event id. A newer accepted winner for the same replaceable coordinate changes Events' current result but never changes this Publication, its event id or its durable send demand.
Signing and Events acceptance remain separate transitions. Publications keeps the pending projection eligible after recording a signed candidate. Events independently verifies and commits it. During the possible overlap, Subscriptions correlates the candidate using Publications' stable `PublicationId` and current event id, exposes the Events-owned match and suppresses the pending projection. Only after Events returns committed acceptance does Publications retire that projection in its next transition and expose the signed event as send demand.
An Events refusal moves the current materialization to `EventRefused`; inability to commit Events state moves it to `EventAcceptanceFailed`. Both retain the pending projection, create no send demand and remain inspectable after restart. They do not become relay refusals or reject the already accepted Publication. Neither retries automatically. For explicit work they make `is_terminal()` true; another attempt is a new Publication. A crash while acceptance is still `AwaitingEventAcceptance`, including the overlap after Events committed, is recovered by reading both current owner states and replaying the same acceptance idempotently; no cross-owner transaction or repair poll is used.
For explicit work, acceptance records exactly the relays in `WriteRelays::To`, including an empty list. No `Route` exists, no supporting discovery runs and later router changes cannot add destinations. A successful Publications transaction records a terminal materialization or delivery before the corresponding work is withdrawn and before `changed()` wakes the app.
`Publications` does not fetch kind `10002`, open connections or authenticate. It exposes work needing a signature, route or delivery and records results returned by the owners of those effects.
### Signed authors outside Accounts
`PublicationChange::Signed` has no Account lookup or signer precondition. Publications durably accepts the supplied bytes, Events alone verifies them, and accepted bytes become send demand under their signature-fixed author even when that author is absent from Accounts. `with_account` and the current account are irrelevant.
That author still binds the Connection. If its send is blocked by NIP-42, `AuthenticationChallenge.required_account` names it; another Account cannot answer. A relay that does not require authentication can accept the event without Fava ever possessing its signing key.


## `fava-accounts`
This crate owns live known accounts, the current account, signer attachment and signer availability. Applications persist their account records and reconstruct this state explicitly.
```rust
pub struct Accounts;
pub struct Account;
pub struct AccountsSnapshot;
pub struct AccountsRevision(u64);
impl Accounts {
    fn add_account(&self, public_key: PublicKey) -> Result<(), AccountError>;
    fn add_signer(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError>;
    fn replace_signer(&self, signer: Arc<dyn Signer>) -> Result<(), AccountError>;
    fn select_account(&self, account: PublicKey) -> Result<(), AccountError>;
    fn remove_account(&self, account: PublicKey) -> Result<(), AccountError>;
    fn current_account(&self) -> Option<PublicKey>;
    fn can_sign_as(&self, account: PublicKey) -> bool;
    fn snapshot(&self) -> Arc<AccountsSnapshot>;
    fn live(&self) -> fava_live::Live<AccountsSnapshot>;
    fn sign(
        &self,
        builder: EventBuilder,
        account: Option<PublicKey>,
    ) -> Result<Event, SignError>;
}
```
Direct and live reads return the same shared immutable snapshot. Each live view
has an independent cursor; reads do not consume wakes. Producer closure returns
the common `fava_live::Closed` result while leaving the final snapshot readable.
The snapshot contains only public keys, selection, revision and signer
availability—not signer implementations or signing access. Idempotent input
that leaves this public level unchanged does not invent another revision.

The signer contract lives at this boundary because local keys, browser extensions and remote signers have genuinely different behavior:
```rust
pub trait Signer: Send + Sync {
    fn public_key(&self) -> PublicKey;
    fn availability(&self) -> SignerAvailability;
    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError>;
}
pub enum SignerAvailability {
    Unavailable,
    Available,
}
```
A recovered account may have no attached signer. Existing publications that still need signing can wait for reattachment; new work that still needs signing and names an unattached account is refused before acceptance. Publishing an already signed `Event` bypasses Accounts because its signature already fixes its author.

This delivery does not rename other owners' observation APIs or turn fallible
store reads into cached successes. Whole-owner and store-backed live adaptation
requires its own contract.


## `fava-routing` and retained route execution

`fava-routing` is a pure value/calculation crate. `fava-subscriptions` owns the retained executor and public `Route` view.

```rust
pub enum RouteRequest {
    Read(ReadRouteRequest),
    Publication(PublicationRouteRequest),
}

pub enum DestinationReason {
    Explicit,
    App,
    Outbox,
    Hint,
    Fallback,
}

pub trait Router: Send + Sync + 'static {
    type Input: Send + Sync + 'static;
    fn reads(&self, request: &RouteRequest) -> Vec<Query<Self::Input>> {
        Vec::new()
    }
    fn choose(
        &self,
        request: &RouteRequest,
        results: &[QueryResult<Self::Input>],
    ) -> RouteContribution;
}

pub struct Routers;
impl Routers {
    pub fn new() -> Self;
    pub fn with<R: Router>(self, router: R) -> Self;
}

pub enum ContributionMode { Ordinary, Fallback }
pub enum ContributionOutcome {
    Proposed,
    NoApplicableRelay,
    NotSeenInResponses,
    Unresolved,
}

impl RouteContribution {
    pub fn no_applicable_relay(mode: ContributionMode) -> Self;
    pub fn not_seen_in_responses(mode: ContributionMode) -> Self;
    pub fn unresolved(mode: ContributionMode) -> Self;
}

pub struct RouteInputState;
impl RouteInputState {
    pub fn query(&self) -> QueryId;
    pub fn sources(&self) -> &[SourceRecord];
    pub fn associations(&self) -> &[ValueAssociation];
}

pub struct RouteState;
impl RouteState {
    pub fn revision(&self) -> RouteRevision;
    pub fn routers(&self) -> &[RouterState];
    pub fn destinations(&self) -> &[SelectedDestination];
    pub fn supporting_work(&self) -> SupportingWork;
    pub fn failure(&self) -> Option<&RouteFailure>;
}

// Defined by fava-routing; constructed and mutated only by fava-subscriptions.
pub struct Route;
impl Route {
    pub fn snapshot(&self) -> Arc<RouteState>;
    pub fn live(&self) -> Live<RouteState>;
}
```

`DestinationReason` has this single canonical home in `fava-routing`; durable
Publications destinations store that same vocabulary with its established wire
encoding. The default `reads` implementation declares zero supporting queries
for either request variant.

## `fava-follows`

```rust
pub fn follow_list(authors: Query<PublicKey>) -> Query<Event>;
pub fn followed_by(authors: Query<PublicKey>) -> Query<PublicKey>;
pub fn followed_keys(event: &Event) -> Vec<PublicKey>;
pub fn follow(base: &EventRecord, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder;
pub fn unfollow(base: &EventRecord, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder;
```

Follow queries are ordinary `Query` composition: fixed keys use `Query::fixed`,
and an application represents its selected account directly as
`Query::live(accounts.live()).filter_map(|level| level.current())`, then passes
that query to either constructor. There is no mirrored selection value or
account-query API. `followed_by` and `followed_keys` read readable `p` tags
only from kind-3 winners and ignore malformed or unrelated rows; the latter is
the pure decoder for an already available event. Explicit-base edits preserve
content and every unrelated or unreadable tag, but return a normal fresh
builder with no timestamp unless the caller explicitly sets one.

Read requests retain exact filters and reference hints; publication requests retain author, kind, tags, and recipients. `reads` may return zero or multiple queries of the router's associated input type. `choose` receives one `QueryResult<T>` per declaration in the same order. It runs without an executor and does no I/O.

`RouterState` groups the contributor identity, its ordered `RouteInputState` facts, and its proposal. Input inspection publishes source records, revisions, and accepted-record associations, not arbitrary custom typed values. `compose` selects ordinary proposals request-wide when any exist, otherwise fallback proposals. Equal selected relays retain every router/reason attribution; suppressed fallback remains only on its contributor. No routing value reports aggregate publication completion.

Subscriptions validates all declared support before opening it, rejects nested routed acquisition, executes allowed support through ordinary `subscribe`, shares equal query nodes, and publishes recomputations through `Live<RouteState>`. Every empty-outcome constructor requires its `ContributionMode`, so fallback priority survives `NoApplicableRelay`, `NotSeenInResponses`, and `Unresolved`. `SubscriptionSource::route()` exposes the exact retained routed-read view. Failed and unfinished facts remain present, so fallback selection cannot turn failed discovery into successful emptiness. Explicit reads and publications bypass routers; Fava still rejects an explicit-empty publication at its app boundary.


## Router crates
Each Router is independently imported and satisfies the same pure contract:
```rust
AppRelays::new([relay]);
Outbox::new([indexer]);
RelayHints::new([hint]);
Fallback::new([relay]);
```
- `fava-router-app` contributes every configured app relay with no supporting Query.
- `fava-router-outbox` declares an explicit kind `10002` Query over every relevant author and configured indexer, then chooses from its ordered typed results.
- `fava-router-hints` contributes normalized reference hints and may use local-only Queries for accepted relay occurrences.
- `fava-router-fallback` contributes relays only while ordinary contributions currently choose none.
These are examples, not the complete set of possible Routers. No Router opens a connection, sees a Subscription handle, judges another Router or depends on upstream Route state.


## `fava-relays`
This crate owns retained autonomous reads, sends, relay-document fetches, Nostr frames, retry/protocol deadlines, authentication orchestration, and operation teardown.

```rust,ignore
pub struct Relays;
pub struct RelayRead;
pub struct RelaySend;
pub struct RelayDocumentRead;
pub struct OperationId(u64);

impl Relays {
    pub fn new(
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventAcceptor>,
    ) -> Self;
    pub fn with_authentication(
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventAcceptor>,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: Arc<dyn AuthenticationSigner>,
    ) -> Self;
    pub fn read(
        &self,
        relay: RelayUrl,
        filters: impl IntoIterator<Item = Filter>,
    ) -> RelayRead;
    pub fn send(&self, relay: RelayUrl, event: Event) -> RelaySend;
    pub fn document(&self, relay: RelayUrl) -> RelayDocumentRead;
    pub fn shutdown(&self);
}

impl RelayRead {
    pub fn id(&self) -> OperationId;
    pub fn snapshot(&self) -> Arc<RelayReadState>;
    pub fn live(&self) -> Live<RelayReadState>;
}
impl RelaySend {
    pub fn id(&self) -> OperationId;
    pub fn snapshot(&self) -> Arc<RelaySendState>;
    pub fn live(&self) -> Live<RelaySendState>;
}
impl RelayDocumentRead {
    pub fn id(&self) -> OperationId;
    pub fn snapshot(&self) -> Arc<RelayDocumentState>;
    pub fn live(&self) -> Live<RelayDocumentState>;
    pub fn refresh(&self);
}
```

A returned handle starts and retains one operation. Handle clones and live views share its identity and work. Snapshot reads do not retain work. Last-view release cancels unfinished work without affecting other retained operations; explicit shutdown or dropping the last `Relays` clone closes all outstanding observations even when operation handles survive and leaves their final immutable snapshots readable.

```rust,ignore
pub struct RelayReadState {
    pub id: OperationId,
    pub relay: RelayUrl,
    pub filters: Arc<[Filter]>,
    pub attempt: u64,
    pub phase: RelayReadPhase,
    pub current_response: RelayReadResponse,
    pub previous_attempt: Option<RelayReadAttemptResponse>,
    pub processed_initial_response: Option<RelayProcessedInitialResponse>,
    pub last_interruption: Option<RelayInterruption>,
}
pub enum RelayReadPhase {
    Connecting,
    Writing,
    Receiving,
    Authenticating,
    Interrupted(RelayInterruption),
    Ended(RelayReadEnd),
}
pub enum RelayOperationStage {
    Connecting,
    Writing,
    Receiving,
    AwaitingReply,
}
pub struct RelayInterruption {
    pub attempt: u64,
    pub stage: RelayOperationStage,
    pub reason: String,
}
pub enum RelayEventAcceptanceFailure {
    Failed { reason: String },
    Indeterminate { reason: String },
}
pub struct RelayReadResponse {
    pub eose_received: bool,
    pub accepted_events: u64,
    pub invalid_events: u64,
    pub acceptance_failure: Option<RelayEventAcceptanceFailure>,
}
pub struct RelayReadAttemptResponse {
    pub attempt: u64,
    pub response: RelayReadResponse,
}
pub enum RelayInitialResponseOutcome {
    Succeeded,
    AcceptanceFailed(RelayEventAcceptanceFailure),
}
pub struct RelayProcessedInitialResponse {
    pub attempt: u64,
    pub response: RelayReadResponse,
    pub outcome: RelayInitialResponseOutcome,
}
pub enum RelayReadEnd {
    Closed { message: String },
    Transport { reason: String },
    Authentication { reason: String },
    AuthenticationRefused { message: Option<String> },
    OwnerShutdown,
    Released,
}

pub struct RelaySendState {
    pub id: OperationId,
    pub relay: RelayUrl,
    pub event_id: EventId,
    pub attempt: u64,
    pub phase: RelaySendPhase,
    pub last_interruption: Option<RelayInterruption>,
}
pub enum RelaySendPhase {
    Connecting,
    Writing,
    AwaitingReply,
    Authenticating,
    Interrupted(RelayInterruption),
    Accepted { message: Option<String> },
    Refused { message: Option<String> },
    Ended(RelaySendEnd),
}
pub enum RelaySendEnd {
    Unconfirmed { reason: String },
    Authentication { reason: String },
    AuthenticationRefused { message: Option<String> },
    OwnerShutdown,
    Released,
}

pub enum RelayDocumentState {
    Loading,
    Present(RelayDocument),
    Missing,
    Failed { reason: String },
}
```

`Receiving` starts when the REQ socket write completes and describes acquisition only. Initial-response processing is an independent result: EOSE is recorded immediately in the current attempt, then its ordered boundary settles after only preceding Events acceptance. The single retained `RelayProcessedInitialResponse` names its attempt and snapshots exact facts through that boundary, including a successful or typed failed/indeterminate outcome; subsequent live events cannot delay or rewrite it. `previous_attempt` preserves one exact superseded response instead of OR-reducing unrelated histories, so EOSE interrupted by pending acceptance remains distinguishable after reconnect. A retryable transport loss first publishes `Interrupted`; `last_interruption` retains one attributable attempt/stage/cause when the next attempt starts. Socket/write/store/signing work runs outside relay locks, so one delayed acceptance does not block an unrelated operation. A completed EVENT write followed by socket loss or the absolute reply deadline is `Unconfirmed`; unrelated frames do not renew that deadline.

`Authenticating` means an authentication-required REQ or EVENT response has suspended ordinary protocol progress. The validated AUTH event ID becomes the current expected acknowledgement before its frame is handed to `TransportWriter`, so an immediately returned `OK` cannot overtake identity registration. AUTH socket-write completion is not relay acceptance. Only the positive `OK` naming the current AUTH event resumes the retained REQ or exact EVENT; superseded acknowledgements are ignored and a negative current acknowledgement is `AuthenticationRefused`, distinct from local policy/signing failure.

Document observations preserve the received JSON and expose a tolerant parsed `self_key`. Present, missing, and failed fetches are distinct. `refresh()` starts another fetch on the same retained operation; there is no periodic refresh.

Frame vocabulary and codecs live here. The injected `Transport` and `TransportWriter` contracts report real connection, socket-write, inbound, close, and document completion. `fava-transport-websocket` implements them and depends on this crate; dependency never points back to the concrete adapter. Separate cancellation-aware socket-writer and incoming-delivery tasks preserve bidirectional progress under backpressure and let close interrupt either blocked direction. Its NIP-11 request uses the async `reqwest` client for HTTP/TLS, redirects, and framing, with a real deadline, streamed bounded response body, and cancellation when the request future is dropped.

Each read or send currently opens its own WebSocket. `R` reads plus `S` sends to one relay therefore cost up to `R + S` connections, versus the previous implementation's potentially shared connection. This packet does not add pooling or multiplexing.

Subscriptions reconciles its own selected read/document set into concrete handles and reads only these public states. The Fava delivery attachment creates a send only after Publications commits the destination and exact signed event, then retains its terminal result until delivery recording commits. Relays receives neither owner, no upstream-demand callback, and no mutable internal-state observer.

Authentication uses an explicitly injected policy and signer. The challenge contains relay, text, attempt, and the exact required author for a send. Accounts signer availability wakes the pending operation without polling. A valid kind 22242 answer is emitted only as an `AUTH` frame, never as a Publication or accepted Event. Late results for cancelled or obsolete attempts are ignored. This API adds no session, consent-memory, signing-admission, or Publication retirement policy.

Production `Fava::new(accounts, events, publications)` injects the WebSocket transport and decline policy. `Fava::with_transport_and_authentication` is the deterministic/platform seam. Ordinary `subscribe` and `to(...).publish(...)` paths retain the needed relay work; direct `relay_read`, `relay_send`, and `relay_document` expose the same operation types. There is no public effect drain, whole-owner relay sync, manual relay clock, or completion-injection API.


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
A protocol package constructs `Query<T>`, typed callbacks, complete `EventBuilder` values and tolerant decoded values. It does not register runtime behavior or add another subscription lifecycle.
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
let selected = Query::live(accounts.live()).filter_map(|level| level.current());
let groups = simple_groups::saved_by(follows::followed_by(selected));
let states: Query<SimpleGroupState> = simple_groups::state_of(groups);
let group_subscription = fava.subscribe(states);
for group in group_subscription.snapshot().accepted().iter() {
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
