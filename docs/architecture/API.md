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
    .authentication(authentication);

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

    fn destinations_for(&self, work: impl Into<RoutingWork>) -> Route;
}
```

The one-call wrappers only bind one publication choice and delegate to the same primitive:

```rust
fava.subscribe(Query::events().kinds([1]).from([relay])); // explicit read
fava.to([relay]).publish(note).await?;      // bypasses every publication router
fava.with_account(alice).publish(note).await?;
```

An account override does not change the current account. Explicit relays do not merge with routed relays. Read source policy lives only in Query; there is no second `Fava::from` representation that could disagree with nested selection source policies.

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
    pub relay_set: RelaySetState,
    pub replays: Arc<[RelayReplay]>,
}

pub enum RelaySetState {
    Unsettled,
    Settled,
}

pub struct RelayReplay {
    pub relay: RelayUrl,
    pub replay: ReplayProgress,
}

pub enum ReplayProgress {
    Pending,
    Eose,
}

pub struct BoundMatch<V> {
    pub value: V,
    pub event_match: EventMatch,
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
        event: EventRecord,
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

A raw event selection with no source policy routes normally. Before composition or typed projection, `from(relays)` asks exactly those relays for that selection while retaining all matching accepted local events. `only_from(relays)` also requires an occurrence from that set. Either method bypasses routing for that selection, and an empty set uses no relay. Nested selections keep their own policies; there is no outer override that can rewrite correlated group relays. This distinction lets an explicitly acquired event benefit another compatible Subscription without weakening exclusive relay queries.

`SubscriptionState` keeps generic current matches, the complete current typed result and source state separate. Each `SubscriptionSource` names one materialized semantic event selection, whether its relay set may still grow, and replay progress already derived for that selection at each current relay. A correlated `(group id, relay)` therefore has its own source entry without exposing wire filters or an internal query-node id. Source entries describe availability; a projector does not parse them to recover a bound match. `Settled` describes the current acquisition scope, not permanence; a reactive input or route change may make the selection unsettled again. No events plus `Unsettled` is distinct from no events after every current source reached `Eose`; neither claims global absence.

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

`ValueSet<T>` is a reactive expression, not a collection captured when the Query is built. `Query` carries a closed, immutable and acyclic structural plan consisting only of current-account roots, tolerant field or same-tag-row extraction, compatible set algebra, and event-selection instantiation from each complete value:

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
pub struct Events;
pub struct EventRecord {
    event: Event,
    relays: Arc<[RelayUrl]>,
}

pub enum EventArrival {
    Local,
    Relay(RelayUrl),
}

pub struct EventRevision(u64);

pub struct EventSelection {
    pub filters: Arc<[SourcedFilter]>,
}

pub struct SourcedFilter {
    pub filter: Filter,
    pub source: EventSource,
}

pub enum EventSource {
    Any,
    Only(Arc<[RelayUrl]>),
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
    async fn accept(
        &self,
        event: Event,
        arrival: EventArrival,
    ) -> Result<EventRecord, EventError>;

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

`accept` is the only event-validity door. It verifies a new id and signature once. A locally signed Publication enters through this operation before it can become send demand; local acceptance records no relay occurrence. Events returns committed acceptance as an effect result to Publications without storing the publication id or lifecycle. A relay arrival records an occurrence. A new occurrence for an already accepted id still changes Events state because an exclusive source query may begin matching it.

`select` returns accepted current truth and the revision it came from. `changes_since` returns affected ids and coordinates through a newer revision, or requires a new snapshot when that history is no longer retained. `changed()` only wakes Subscriptions to call one of those level reads; it is never the change record itself.

Apps ordinarily reach Events through a `Subscription`. Direct reads exist for other owners that need a specific accepted event or current winner, not as a competing subscription API.

## `fava-publications`

This crate owns durable app intentions, signing progress, materialized event ids, destinations and per-relay outcomes.

```rust
pub struct Publications;
pub struct Publication;
pub struct PublicationId;
pub struct EventEdit;
pub enum PublicationInput {
    Draft(EventBuilder),
    Edit(EventEdit),
}

impl Publications {
    async fn publish(
        &self,
        publication: PublicationInput,
        account: Option<PublicKey>,
        explicit_relays: Option<Vec<RelayUrl>>,
    ) -> Result<Publication, PublishError>;
}

impl Publication {
    fn id(&self) -> PublicationId;
    fn current(&self) -> PublicationState;
    fn route(&self) -> Option<Route>;
    async fn changed(&self);
}
```

Draft publication and portable edit are different `PublicationInput` variants because an edit may need a prior event and may be rebased. One `publish` operation accepts both and returns the same `Publication` lifecycle.

```rust
pub struct PublicationState {
    pub signing: SigningState,
    pub event_ids: Arc<[EventId]>,
    pub destinations: Arc<[DestinationState]>,
    pub activity: PublicationActivity,
}

pub enum PublicationActivity {
    Active,
    Finished,
}

pub enum SigningState {
    Waiting,
    Signing,
    Signed { event_id: EventId },
    Refused,
}

pub struct DestinationState {
    pub relay: RelayUrl,
    pub reasons: Arc<[DestinationReason]>,
    pub answer: RelayAnswer,
}

pub enum DestinationReason {
    Explicit,
    Routed(RouteReason),
}

pub enum RelayAnswer {
    Waiting,
    Accepted,
    Rejected { message: String },
}
```

Connection state is not copied into `PublicationState`; the app reads the corresponding `Relay`. A missing answer remains `Waiting` rather than becoming failure.

`Waiting` does not imply that a send exists. An acquired destination remains `Waiting` while the publication is unsigned or while its signed candidate awaits Events acceptance. No `RelaySend` is created until Events has committed that signed event and Publications has consumed the acceptance result in its next owner-local transition.

`route()` returns the live route for implicit work and `None` for explicit work. Its current state exposes unresolved outbox knowledge separately from the publication's durable destinations and relay outcomes.

For implicit work, `Publications` atomically unions current route choices and reasons into the durable destination ledger. It exposes semantic send demand only for the conjunction of a current Events-accepted signed event and a committed unfinished destination. Later route revisions can add destinations or reasons but cannot remove a destination, erase its outcome or create another publication. A later destination receives the same signed event id.

Signing and Events acceptance remain separate transitions. Publications keeps the pending projection eligible after recording a signed candidate. Events independently verifies and commits it. During the possible overlap, Subscriptions correlates the candidate using Publications' stable `PublicationId` and current event id, exposes the Events-owned match and suppresses the pending projection. Only after Events returns committed acceptance does Publications retire that projection in its next transition and expose the signed event as send demand. Rejection leaves the pending projection eligible. A crash in the overlap is recovered by reading both current owner states and replaying Events acceptance idempotently; no cross-owner transaction or repair poll is used.

For explicit work, acceptance records exactly `explicit_relays`, including an empty list. No `Route` exists, no supporting discovery runs and later router changes cannot add destinations.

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

This crate owns active route projections and combines independently supplied router opinions.

```rust
pub struct Routing;
pub struct Route;

pub struct RelayChoice {
    pub relay: RelayUrl,
    pub reasons: Arc<[RouteReason]>,
}

pub struct SupportingRead {
    pub query: Query<EventMatch>,
}

pub trait Router: Send + Sync {
    fn route(&self, work: RoutingWork) -> RouterOpinion;
}

pub enum RoutingWork {
    Read(Query),
    Publish(PublicationDescription),
}

impl RouterOpinion {
    fn current(&self) -> RouterOpinionState;
    async fn changed(&self);
}

impl Route {
    fn current(&self) -> RouteState;
    async fn changed(&self);
}
```

`RouterOpinion` exposes current choices, staged router-specific knowledge, supporting read descriptions and a change signal. `RouteState` preserves the combined current choices and each opinion's staged knowledge. A supporting read carries only one ordinary raw Query whose event selection already has explicit acquisition relays. It therefore cannot recurse through routing or disagree with a second relay field. Subscriptions reads those descriptions across active routes, owns their internal query nodes and exposes the resulting semantic read demand and source replay state. No app Subscription handle or second relay-read path is created.

The exact Rust representation of router-specific knowledge in `RouterOpinionState` and `RouteState` is deliberately omitted. The contract requires that it remain inspectable and survive composition without Routing interpreting it, but no viable heterogeneous representation has been selected. This sketch does not approve opaque empty marker types, a closed core enum, stringly or serialized blobs, `Any` downcasts, or a trait-object design whose composition and foreign-language shape have not been demonstrated.

Through that same common contract, the outbox router must preserve the author and routing role, whether Events has an accepted kind `10002`, its event id and applicable choices when present, exact indexer source replay, and whether the input remains unsettled. An accepted list with no applicable choices derives known-empty. No accepted list with a source at `Eose` records only absence from that exact indexer and request coverage; it is not a synthetic empty list or global absence. A live source may still yield a later accepted list. No outbox-specific field or branch exists in Routing's generic API or ownership.

Routing unions ordinary choices and uses fallback choices only while no ordinary choice exists. Duplicate relays collapse while every reason remains visible.

Explicit relay calls never create a `Route`; they go directly to the read or publication owner with the supplied relays.

## Router crates

Each router is independently imported and satisfies the same `Router` contract:

```rust
AppRelays::new([relay]);
Outbox::new([indexer]);
RelayHints::new();
Fallback::new([relay]);
```

- `fava-router-app` contributes every configured app relay to implicit work.
- `fava-router-outbox` reads current kind `10002` relay lists and emits one explicit supporting subscription over unresolved authors and configured indexers.
- `fava-router-hints` contributes normalized reference hints and relays that delivered referenced events.
- `fava-router-fallback` contributes relays only while ordinary routers contribute none.

These are examples, not the complete set of possible routers. No router opens a connection or judges another router.

## `fava-relays`

This crate owns connections, authentication state, `REQ`s, sent events and relay answers. It consumes semantic read demand from Subscriptions and signed send demand from Publications; Routing never supplies wire demand.

```rust
pub struct Relays;
pub struct Relay;
pub struct RelayRead;
pub struct RelaySend;

impl Relays {
    fn relay(&self, relay: RelayUrl) -> Relay;
    fn relays(&self) -> Vec<Relay>;

    fn read(&self, relay: RelayUrl, filters: Vec<Filter>) -> RelayRead;
    fn send(&self, relay: RelayUrl, event: Event) -> RelaySend;
}

impl Relay {
    fn url(&self) -> &RelayUrl;
    fn current(&self) -> RelayState;
    async fn changed(&self);
}
```

```rust
pub struct RelayState {
    pub connectivity: Connectivity,
    pub authentication: Authentication,
    pub last_reset: Option<ConnectionReset>,
}

pub enum Connectivity {
    Disconnected,
    Connecting,
    Connected,
}

pub enum Authentication {
    Unauthenticated,
    Requested,
    Authenticating { account: PublicKey },
    Authenticated { account: PublicKey },
    Rejected,
}
```

Connection identity remains stable while connectivity and authentication change.

`RelayRead` and `RelaySend` expose current wire state and a change signal. Equivalent reads on one relay may share one `REQ`; dropping one `RelayRead` removes only its own demand.

```rust
impl RelayRead {
    fn current(&self) -> RelayReadState;
    async fn changed(&self);
}

impl RelaySend {
    fn current(&self) -> RelaySendState;
    async fn changed(&self);
}
```

An authentication challenge asks the configured app policy. Refusal ends only the read or send that required it. Connectivity failures remain relay state; they do not erase Publications or Subscription results.

## Persistence implementations

The persistence contracts belong to the owners whose invariants they commit:

- `fava-events` defines the event-store operations needed to atomically accept an event, its occurrence and lifecycle changes.
- `fava-publications` defines the publication-store operations needed to atomically accept and resume an app intention.
- storage implementation crates satisfy one or both contracts without deciding event, publication or routing semantics.

The app may choose memory or durable implementations for Events and Publications independently.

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
let groups = simple_groups::bookmarked_by(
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
- the Rust and foreign-language representation of heterogeneous, inspectable router-specific knowledge carried through the common router contract;
- exact Rust spellings and storage layout for the settled closed query plan, typed selection families and bound-match projection input;
- future query operations beyond the current account root, tolerant field or same-row extraction, compatible set algebra and per-value selection instantiation;
- every refusal and protocol failure type;
- foreign-language bindings;
- the final crate count.

Those details should change when exercising this shape exposes awkwardness. The ownership boundaries, explicit-relay bypass, current-state handles and single app verbs `subscribe` and `publish` are the constraints the next revision must preserve.
