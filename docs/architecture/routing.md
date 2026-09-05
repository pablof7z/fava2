# Routing
Routing turns one current read or publication description into a changing set of relay choices. It explains where the work should go; it never connects, sends, opens a `REQ` or stores events.


## Governing rule
An explicit relay list bypasses Routing completely for the event selection or publication carrying it.
```text
implicit event selection or publication
→ ask every configured Router
→ combine their current choices
explicit event selection or publication
→ use exactly the supplied relays
→ invoke no Router for that work
```
A composed Query may contain several event selections. Each carries one `ReadRelays` value: `Routed`, `From(exact relays)` or `OnlyFrom(the same exact relays)`. Only `Routed` creates a Route. Making one selection explicit neither rewrites nor merges with another nested selection. Within one selection or publication, the explicit list does not merge with app relays, outbox relays, hints, fallbacks or any other Router contribution. Connection-level refusals still apply; bypassing Routing does not bypass Relays.


## Route work
One `Route` has one current `RoutingWork` and a stable identity:
```rust
// Illustrative only.
pub struct RoutedRead {
    pub filters: Arc<[Filter]>,
}
pub struct PublicationDescription {
    pub author: PublicKey,
    pub recipients: Arc<[PublicKey]>,
    pub referenced_events: Arc<[EventId]>,
    pub relay_hints: Arc<[RelayUrl]>,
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
```
Subscriptions creates `RoutedRead` only after a reactive Query has materialized one complete `EventSelection` whose `ReadRelays` value is `Routed`. The value contains the event axes Routers need and no source-mode field; constructing it is the proof that explicit work cannot enter Routing. `From` and `OnlyFrom`, including either explicit empty set, never become `RoutingWork`. If the routed selection's reactive values change, Subscriptions replaces its `RoutedRead` on the same Route; mutable selection fields do not mint a new Route identity.
A `PublicationDescription` is fixed when Publications accepts the app intention. It contains the event author plus the recipients, references and relay hints present in that complete input. For an `EventBuilder`, Publications fixes the author through account selection; for an already signed `Event`, the signature fixes it. A protocol update constructor has already preserved or changed every tag before this boundary, so Routing needs no hidden tag provenance. Publication Routes expose no work-replacement operation: no later replaceable winner can mutate their route work or Route identity.


## Owned state
Routing owns each active route projection:
- its current work and work revision;
- the complete current contribution from each configured Router, resolved per work target;
- the ordinary supporting Subscriptions retained for those contributions;
- the Subscription revisions from which each contribution was computed;
- the combined current target-attributed choices and every reason each relay was chosen;
- its current progress, revision and change signal.
The supporting Subscription owns its matches and relay-source state. Routing retains only the complete revision-stamped input used to compute one Route revision. A later Subscription revision wakes Routing; it does not mutate the prior Route revision in place.
Router configuration is immutable after construction unless a concrete need proves otherwise. Events owns accepted events and relay occurrences, Subscriptions owns query results and read demand, Publications owns delivery obligations, and Relays owns connections and wire work.


## Router contract
A Router is a pure two-step projection. It first declares ordinary raw queries and then chooses from their complete current states:
```rust
// Illustrative only.
pub trait Router: Send + Sync {
    fn reads(&self, work: &RoutingWork) -> BTreeSet<Query<EventMatch>>;
    fn choose(
        &self,
        work: &RoutingWork,
        reads: &BTreeMap<Query<EventMatch>, SubscriptionState<EventMatch>>,
    ) -> RouteContribution;
}
pub enum RouteContribution {
    Ordinary(Arc<[RouteTargetState]>),
    Fallback(Arc<[RouteTargetState]>),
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
```
`RoutingWork` supplies a finite set of stable targets such as the author, a recipient, a referenced event or the whole work. A Router cannot mint a competing target identity. Per-target state keeps a chosen relay, a current value that deliberately chooses none, absence after non-empty exact sources settle, and unresolved work distinct. `RouteProgress` remains separate because useful choices may exist while relay sources are still pending.
`reads` depends only on immutable Router configuration and the supplied work. It returns the same normalized set whenever that work is unchanged; zero reads is valid. `choose` performs no I/O, changes no state and receives one complete `SubscriptionState<EventMatch>` keyed by each exact normalized Query it declared. Position and notification arrival order carry no meaning. The Router may decode protocol values, but its output contains only target-attributed relay choices, reasons, resolution and current progress. A Router that does not apply to the work returns an empty `Ordinary` contribution; there is no Router-wide refusal state without a concrete fact that could produce it.
Every acquisition-bearing selection in a supporting Query must carry `ReadRelays::From` or `ReadRelays::OnlyFrom`, including `From([])` for a local-only read. Routing refuses a Router contribution containing `ReadRelays::Routed`. This one structural check prevents recursive routing and deletes any need for a privileged read path.
There is no router-owned lifecycle, input delta, callback, wire id, router-specific extension value or timer. A Router that needs a changing value expresses it as an ordinary Query. A value that cannot be expressed that way is not silently obtained through another door.


## Supporting subscriptions
Routing opens every declared Query through the same synchronous `Subscriptions::subscribe` operation used by apps. The resulting `Subscription<EventMatch>` is retained by Routing as long as the Route needs it; the Router itself never receives or owns the handle.
Opening performs no network I/O. Cached accepted events and current relay-source state are therefore available to the first `choose` call. The supporting Query is structurally inspectable and explicit, so the nested subscribe cannot route again.
Equivalent normalized Queries share one Subscriptions node and semantic read demand. Subscriptions retains the exact contributor identities `(Route, Router, Query)` and derives whether the node remains wanted from that set; it does not maintain a naked count that duplicate attach or detach can corrupt. Releasing one Route removes only its contributors, and the Subscription plus any shared `REQ` remain until the last contributor leaves. Teardown has no grace timer. A later equal query attaches to current Events truth and opens whatever wire work it currently needs.
When Routing replaces routed-read work, it computes the new normalized Query set, acquires every new contributor and reads its complete current state before committing one Route revision containing the new `RoutedRead` and contributions. The replacement operation accepts only `RoutedRead`; it cannot accept `PublicationDescription` or `RoutingWork::Publish`. Each configured Router has one stable `RouterId` for the life of the assembled Fava instance. The Route snapshot groups that id, the Router's exact declared Query states and its contribution together; neither array position nor a merged query map supplies attribution. Only after that commit does Routing release obsolete contributors. The old Route state remains current during preparation, so replacement exposes neither a false empty route nor half old and half new input. An effect result is committed only if the expected work revision is still current; a late result for superseded read work is ignored.
A supporting Subscription remains live after `EOSE`. NIP-01 defines `EOSE` as the boundary between stored events and live delivery, not as subscription completion. Its per-relay state therefore becomes `Live`; `Settled` describes the current inputs, not a terminal Route. A later event, connection reset or changed accepted winner may change the same Route again.
When a supporting Subscription signals, Routing rereads all current states declared by that Router, invokes `choose` once and atomically commits the complete next Route revision before signalling. Notifications carry no matches, deltas or routing decisions. Nothing polls, and a running wire `REQ` is never rewritten to edit Router input.
The mutual Rust dependency shows that the provisional crate split may be wrong; it does not justify another query API. The two owners may be colocated or share lower-level value traits, but Routing still owns Route state and Subscriptions still owns Subscription state.


## Composition
Every configured Router evaluates independently from the same work. No Router receives an upstream Route or another Router's contribution.
Routing unions every current target-attributed choice from `Ordinary` contributions. Only while that union is empty does it union `Fallback` choices. When several contributions choose the same relay for the same target, Routing keeps one relay and every reason. Router order does not determine correctness.
A Route is `Unsettled` while any current target in any contribution is unsettled. `Settled` means no current target is awaiting its initial source result; it does not promise that choices cannot change later.
Current choices are usable immediately. One unsettled Router does not delay another Router's relay or a fallback contribution. A Route with no current ordinary or fallback choices has no destinations and may gain them later. Routing never invents a relay that no Router contributed.
The cost is bounded by current demand: one pure `choose` evaluation on Route opening, routed-read replacement and each relevant Subscription revision, plus one retained interest per distinct normalized supporting Query. Equivalent work shares Subscription nodes and wire requests. There is no periodic reconciliation pass.


## App relay Router
The app relay Router has no supporting reads. For every implicit read and publication it returns a settled ordinary contribution containing all configured app relays. Other Routers may add relays but cannot remove them. Explicit work bypasses it.


## Outbox Router
The outbox Router accepts indexer relays at construction.
For a read about an author, it contributes that author's NIP-65 write relays. For a publication, it may contribute the event author's write relays and the read relays of people named by the complete publication description. NIP-65 assigns those directions. The Router does not inspect raw tags or distinguish newly added fields from fields preserved by a protocol constructor; Publications fixed that description at acceptance.
For every relevant author, the Router always declares an ordinary kind `10002` Query with `from(indexers)`. An empty indexer set is an explicit local-only read. This single path provides both any current winner already in Events and exact per-relay source state from the configured indexers; the Router never checks Events through another API before deciding whether to subscribe.
`from`, rather than `only_from`, is deliberate. The explicit indexers determine acquisition, while any matching accepted local winner may determine the current route. Each query remains live after `EOSE` and may receive a newer winner later.
For each author and routing role, `choose` reads two orthogonal parts of the ordinary `SubscriptionState`:
```text
current Events-owned match: none | kind 10002(event id, applicable relays)
configured indexer relay: each exact source and coverage → SubscriptionRelayState::{Pending, Live, Stopped}
```
A pending Publication match is visible in the raw state but cannot choose relays; Events acceptance remains the single boundary at which a relay-list event becomes routing input.
`choose` maps these combinations without inventing another input type:
```text
accepted list with applicable relays → Chosen
accepted list with no applicable relay → KnownEmpty
no accepted list and any required source Pending → Unresolved / Unsettled
no accepted list and every source Live → AbsentFromSources / Settled
no accepted list, no Pending source and at least one Stopped → Unresolved / Settled
no accepted list and no configured source → Unresolved / Unsettled
```
A current accepted list contributes its choices immediately. Progress remains `Unsettled` while any required configured source is `Pending`, whether or not a current list already supplies choices. Once no configured source is pending, the target is `Settled`. `AbsentFromSources` requires a non-empty source set in which every source became `Live`; a stopped source never establishes absence. With no accepted list, no pending source and at least one `Stopped` source, the target is therefore `Unresolved` and `Settled`, with the exact `RelayReadEnd` still inspectable in its supporting Subscription. An accepted list with no configured source is `Settled`, as `Chosen` or `KnownEmpty`; that current value is enough to choose now, and settlement remains nonterminal. With no accepted list and no configured source, the target remains `Unresolved` and `Unsettled`: no source established absence, even though another Subscription may later add an accepted list to Events. `AbsentFromSources` is not an empty relay-list event or global absence. A later live event may replace any current result without making earlier source states untrue.
The Route exposes the exact supporting Query and its ordinary `SubscriptionState` beside the Router's choices and progress. It needs no heterogeneous extension value, `Any` payload or outbox branch in Routing.
Indexer relays are discovery inputs. They are not automatically destinations for the original read or publication.


## Staged publication route
Current choices are usable while discovery is unreachable, and later choices extend the current Route:
```text
app relay Router                                      → r1
event author's cached kind 10002 write relay          → r2
first recipient's cached kind 10002 read relay         → r3
later recipient, no accepted list; indexer unreachable → unresolved
the indexer later returns that recipient's kind 10002  → r4 is added
```
Routing exposes `r1`, `r2` and `r3` immediately, with their distinct reasons. The unresolved recipient does not delay or erase them, but its `Pending` indexer relay keeps the Route unsettled. When Events accepts the later recipient list, the same support Subscription changes; the Route adds `r4` and wakes Publications. Routing neither stores the publication's delivery obligation nor sends the event.
An accepted recipient list that selects no read relay is known-empty. Another recipient for whom every configured indexer becomes `Live` without a list is only absent from those relays' stored-event phases. Both may be settled current inputs, but they remain different states.


## Relay-hint Router
The relay-hint Router contributes normalized relay hints already present in the current work. When it needs current occurrences for a referenced event, it declares a local-only raw Query using `from([])` and chooses from the accepted event's recorded relays. It does not inspect Events privately or decode every protocol.
Hints are suggestions, not commands. Connection restrictions and fan-out rules remain separate from Routing.


## Fallback Router
The fallback Router has no supporting reads and returns a settled `Fallback` contribution containing its configured relays. An unsettled ordinary Router does not delay fallback work. If an ordinary choice appears later, it replaces fallback choices in the current Route. Publications keeps any fallback destination it already acquired, because its delivery ledger is monotonic.
App, outbox, hint and fallback Routers are examples of the contract, not an exhaustive list.


## State propagation
```text
Routing accepts current work
→ every Router declares ordinary explicit Queries
→ Routing opens ordinary Subscriptions and reads current states
→ every Router chooses from those complete states
→ Routing commits one current target-attributed Route revision
new kind 10002 winner in Events
→ its supporting Subscription commits and signals
→ Routing rereads complete current Subscription states
→ outbox choose returns another complete contribution
→ Routing commits and signals the next Route revision
├── Subscriptions updates semantic read demand
└── Publications durably acquires added destinations
    → accepted signed work may gain semantic send demand
→ Relays translates semantic demand into wire work
```
No root object advances this sequence. No notification is the source of truth.


## Executable app proof
One unchanged implicit author query and its inspectable Route must satisfy this sequence:
```rust
// Illustrative only.
let query = Query::events().kinds([1]).authors([alice]);
let subscription = fava.subscribe(query);
let route = subscription.current().sources[0]
    .route
    .clone()
    .expect("a Routed selection exposes its Route");
render(route.current(), subscription.current());
loop {
    tokio::select! {
        _ = route.changed() => render_route(route.current()),
        _ = subscription.changed() => render_events(subscription.current()),
    }
}
```
The fixture begins with Alice's accepted kind `10002` naming `r1`. Both handles open synchronously; the first Route state already contains `r1` and the raw supporting Subscription state. The indexer has not answered yet.
A second identical app query and one pending publication for Alice share the same normalized kind `10002` supporting node and one relay `REQ`. Dropping either app handle leaves the work alive for the remaining contributors; dropping the last Route interest sends `CLOSE` only when no other semantic demand retains that request.
For Bob, no accepted list exists. The outbox contribution is unsettled while the explicit indexer relay is `Pending`, so current app and fallback choices remain usable. `EOSE` changes that relay to `Live` and Bob to source-scoped settled absence without creating a kind `10002`. A later Bob list naming `r2` changes the same Route to include `r2`.
Changing the implicit selection from Alice to Bob replaces work on the same Route. New supporting contributors are current before the Route revision changes, and old contributors remain until after that commit; the app never observes an empty relay set caused only by rewiring.
An otherwise identical selection carrying `from([r9])` creates no Route and invokes no Router, but a matching event already accepted from `r8` remains in its result. Changing only that selection to `only_from([r9])` excludes the event until Events records an `r9` occurrence. `from([])` remains fixed local-only, `only_from([])` matches nothing, and a routed selection with no current choices remains live and distinguishable from both. A `reads` invocation counter therefore remains unchanged for every explicit case and increases only once per implicit Route work revision, never recursively for kind `10002` support.
The proof fails if these modes normalize together, cached `r1` is unavailable at open, `EOSE` closes support, one dropped contributor tears down shared work, an old signal is treated as current state, a running `REQ` is rewritten, an explicit query invokes a Router, or a zero-input Router is reevaluated on a timer.


## App-facing shape
```rust
// Illustrative only.
let fava = Fava::new()
    .router(AppRelays::new([app_relay]))
    .router(Outbox::new([indexer]))
    .router(RelayHints::new())
    .router(Fallback::new([fallback_relay]));
fava.subscribe(query);
fava.publish(event).await?;
fava.subscribe(Query::events().kinds([1]).from([relay]));
fava.to([relay]).publish(event).await?;
```
A routed `SubscriptionSource` exposes the exact Route already retained for that materialized selection; `From` and `OnlyFrom` sources expose none. An implicit Publication exposes its one Route through `Publication::route`. There is no separate app operation that creates a second Route merely to inspect destinations. Through those handles the app can inspect current combined choices and one `RouterState` per configured `RouterId`, containing that Router's contribution and exact supporting Query states.


## Provisional crates
```text
fava-routing          Router contract, active Route projections and composition
fava-router-app       configured relays always included in implicit routes
fava-router-outbox    relay-list routing and indexer discovery
fava-router-hints     normalized relay hints and event occurrences
fava-router-fallback  relays used when ordinary Routers currently contribute none
```
Each Router crate is independently optional. `fava` assembles the chosen Routers but owns no Routing state or decisions.
