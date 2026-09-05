# Queries
A query is one inert, declarative description of a current result and every value needed to derive it.
Opening only the final query starts work. Intermediate queries and values are nodes in the same dependency graph; the app does not open them, copy their results, diff them or reopen the final subscription.


## Closed reactive plan
A `Query` carries one immutable, acyclic and inspectable plan. The plan contains only the operations required by current app shapes:
1. the current account key as a zero-or-one value;
2. tolerant extraction of typed event fields or several fields from the same tag row;
3. union, intersection and difference over compatible complete values;
4. instantiation of one event-selection template from each complete value;
5. qualification of a bound event author by the current NIP-11 public key of a relay field in that same value.
These operations are structural data. An app callback, protocol callback, runtime registration, `Any` value or serialized extension cannot determine acquisition, source policy or relay demand. The exact Rust names and storage layout remain provisional; the closed operations and their ownership do not.
An event-selection template may bind ids, authors, indexed tag values and `from` or `only_from` sources from its input value. Other selection fields are literals. Construction validates that every binding has the scalar type required by its target.


## Event queries and reactive values
An event query selects accepted events through ordinary Nostr axes. A `ValueSet<T>` derives typed values from event queries, Accounts or other value sets.
```rust
// Illustrative only.
let followed = follows::followed_by(CurrentAccount::key());
let articles = Query::events()
    .kinds([30_023])
    .authors(followed);
let subscription = fava.subscribe(articles);
```
`followed` is not a `Vec<PublicKey>`. It is a reactive expression. When the current account or its accepted kind `3` winner changes, Subscriptions updates that value, the outer author selection, its current result and its semantic read demand. An empty reactive value means match nothing; it never removes the filter axis.
Compatible value sets support union, intersection and difference. Each nested event query retains its own routing, explicit-relay and source-state requirements. The outer query cannot silently broaden or replace them.
Reactive extraction uses the same current `EventMatch` values as the final result. A pending Publication may therefore contribute when the queried kind, author and relevant tags are already materialized. A replaceable update is complete before publication acceptance: a pure protocol constructor has already transformed the app-selected `EventRecord` into an `EventBuilder`, so Publications never waits for a prior version or interprets protocol changes. Signing may add a candidate event id, but the pending Publication remains the visible match until Events accepts the signed event. During the owner-local handoff, Subscriptions correlates both representations by the stable `PublicationId` and current materialized event id, prefers the Events-owned match and retains one logical contribution instead of briefly duplicating or retracting it.
An exclusive relay-source selection excludes a pending Publication until Events records a qualifying relay occurrence. This is result scope, not a special protocol rule.


## Read relays
Each event selection carries one closed three-way value:
```rust
// Illustrative only.
pub enum ReadRelays<R> {
    Routed,
    From(R),
    OnlyFrom(R),
}
```
Its complete semantics are:
```text
Routed            → ask the current Route; use every matching accepted local event
From(relays)       → ask exactly those relays; use every matching accepted local event
OnlyFrom(relays)   → ask exactly those relays; require an occurrence from that same set
```
`From` and `OnlyFrom` bypass Routing for that selection. A composed Query may contain several selections, and each keeps its own value; no outer override rewrites them. Ordinary implicit routing never restricts which accepted local event can match. This is why an event discovered for one Subscription can immediately enter another compatible Subscription.
The three modes are one sum rather than independent acquisition and occurrence fields. Fava supports no routed read with an unrelated fixed occurrence restriction and no pair of exact relay sets that can disagree. `OnlyFrom` uses the same set for acquisition and qualification.
Empty cases remain exact:
```text
no current reactive binding → no materialized selection and no result
Routed with no choices      → local matches remain; the live Route may add relays
From([])                    → local-only; no Route and no relay demand
OnlyFrom([])                → no Route, no relay demand and no possible match
```
Selection-result normalization includes the mode and exact relay set, so these states never share one result node accidentally. Acquisition is a lower derived key: `From(R)` and `OnlyFrom(R)` over the same filters may share exact relay demand and one wire `REQ`, while their matcher nodes and results remain distinct. `Routed` never shares that explicit acquisition identity.
A materialized selection uses concrete relays. A reactive selection template carries the same three modes but represents its relay set as either fixed relays or a closed binding to the complete input value. Materialization resolves that expression; no callback, protocol registration or hidden flag chooses acquisition or result qualification.
The public construction shape is:
```rust
// Illustrative spellings; structural field tokens are required.
pub struct ValueField<V, T>;
pub struct EventSelectionTemplate<V>;
impl<V> ValueSet<V> {
    fn select(self, selection: EventSelectionTemplate<V>) -> SelectionFamily<V>;
}
impl<V> EventSelectionTemplate<V> {
    fn tag_value<T>(self, name: &str, field: ValueField<V, T>) -> Self;
    fn from(self, relay: ValueField<V, RelayUrl>) -> Self;
    fn only_from(self, relay: ValueField<V, RelayUrl>) -> Self;
    fn authored_by_relay(self, relay: ValueField<V, RelayUrl>) -> Self;
}
```
A `ValueField<V, T>` names one typed scalar already present in the value's inspectable structural schema. It cannot run code or derive a new scalar. A protocol package creates and retains these tokens while constructing the value from tolerant field or same-row extraction, then uses them to bind filter axes and one relay in a selection template. For example, `simple_groups::state_of` binds `d` from the group-id field, `OnlyFrom` from the paired relay field and relay-author qualification from that same field. The complete `V` still reaches `BoundMatch<V>`; its field tokens exist only to build the generic plan.
`authored_by_relay` is a closed generic predicate, not a protocol callback. Subscriptions keeps the broader raw match, asks Relays for the current NIP-11 document, and supplies the bound match to the typed projection only when its author equals the document's usable `self` key. Missing relay identity therefore yields no authoritative typed value without discarding the event. A Relay revision changing that key changes the same query graph and retracts or admits stored contributions.
The exact Rust spelling remains provisional. The three modes, one value per selection, structural field tokens, relay-author qualification and distinct empty states are settled.


## Correlated values
Some protocols produce values that must remain paired. They are not represented as independent sets whose Cartesian product changes their meaning.
A NIP-29 simple-group reference is one group id paired with the relay that hosts it:
```text
(group id, relay)
```
A kind `10009` row derives one `SimpleGroup` identity containing exactly that id and relay. A later state query uses the id as its `d` value and the paired relay as its exclusive source. Flattening all ids and relays into two sets would allow one relay's group to be attributed to another relay.
Two relays using the same group id are two groups. `state_of` produces one typed current value per `(group id, relay)` and never merges their metadata, admins or members. A higher-level merge would be app policy, not NIP-29 fact.
Correlation survives union, difference, deduplication and routing changes. Removing one pair removes only the dependent query work for that pair.
Instantiating an event-selection template from `ValueSet<V>` produces a typed selection family whose binding value is the complete `V`. A final projection over that family receives one `BoundMatch<V>` for every binding value and matching event. If one accepted event satisfies two distinct group values, the projection receives two bound matches even though `SubscriptionState.matches` exposes the raw event only once.
The bound match contains the complete binding value, not an internal query-node id. It never contains a materialized `EventSelection`, NIP-01 filter, wire subscription id or subscription-relay record as correlation context. Its value type must be the same `V` used to instantiate the family, so a projection cannot silently flatten `photos@r1` and `photos@r2` or reconstruct a bound match from generic source state.


## Contributions and retraction
Subscriptions tracks which current authoritative facts contribute each complete value. The value is current while at least one contributor remains:
```text
first contributor enters   → value and dependent selection enter
another contributor enters → no duplicate value or work
one contributor leaves     → value remains
last contributor leaves    → value and uniquely dependent work retract
```
Contributor identity comes from the owner of the fact: an Events event identity and revision, a Publications publication identity, or an Accounts revision. The membership and dependency edges derived from those facts belong only to Subscriptions and can be rebuilt from owner snapshots. Protocol packages do not retain contributors, and source owners do not learn query nodes.


## Protocol packages
Protocol packages build ordinary queries and reactive values in words used by that protocol. They may also attach a pure typed projection to the final query.
```rust
// Illustrative names and Rust shapes.
let groups: ValueSet<SimpleGroup> = simple_groups::saved_by(
    follows::followed_by(CurrentAccount::key()),
);
let states = simple_groups::state_of(groups);
let subscription = fava.subscribe(states);
for group in subscription.current().result.iter() {
    println!("{} at {}", group.id(), group.relay());
    if let Some(metadata) = group.metadata() {
        println!("{}", metadata.name().unwrap_or("unnamed"));
    }
    for admin in group.admins() {
        println!("admin: {}", admin.public_key());
    }
    for member in group.members() {
        println!("member: {}", member.public_key());
    }
}
```
`followed_by` lowers to a kind `3` query and tolerant public-key extraction from usable `p` rows. `saved_by` lowers to kind `10009` queries and correlated extraction of one `SimpleGroup` per usable group-id and relay row. `state_of` lowers each current group to kinds `39000`–`39005`, its `d` value, its exclusive relay source and relay-author qualification against the host's current NIP-11 key. These are generic query operations represented in the graph, not protocol callbacks hidden from Subscriptions. A follow change, bookmark change or group-state event updates this same Subscription.
The example names are provisional. The settled shape is:
```text
protocol combinator → Query<T> or ValueSet<T>
Fava.subscribe(Query<T>) → Subscription<T>
Subscription<T>.current() → complete typed current result plus source state
```
There is no protocol-specific subscribe operation and no runtime registration. `Query<T>` retains an inspectable generic event expression for Subscriptions and a pure result projection supplied by the protocol package. A correlated projection receives typed bound matches from its selection family; it does not recover binding values from raw matches or source entries. A projection may decode or group its inputs. It cannot interpret wire coverage, add relay demand, accept an event or change source scope.
Per-relay source state remains generic beside the typed result. Each materialized semantic event selection has one `SubscriptionSource`, so a correlated group has attributable relay-set and `SubscriptionRelayState`. That availability view is not projection input and is never parsed to recover a bound match. A typed group value does not copy source state; the app reads the source entry when availability matters.
A raw event query remains `Query<EventMatch>`. Every typed `SubscriptionState<T>` also exposes the generic matches underlying its bound-match projection inputs. Typed output therefore cannot hide an unrecognized or partly readable event, and typed protocol values retain their source `EventRecord` when they represent one accepted record.


## Reactive simple-groups proof
A viable end-to-end app shape must satisfy this sequence with one unchanged Subscription handle:
```rust
// Illustrative names; one final app-owned lifecycle is required.
let groups = simple_groups::saved_by(
    follows::followed_by(CurrentAccount::key()),
);
let states: Query<SimpleGroupState> = simple_groups::state_of(groups);
let subscription = fava.subscribe(states);
render(subscription.current());
loop {
    subscription.changed().await;
    render(subscription.current());
}
```
```text
current account follows alice
→ alice's current kind 10009 names photos at r1
→ the final query asks r1 for photos kinds 39000–39005
→ raw cached accepted records appear immediately
→ records authored by r1's current NIP-11 key update typed metadata, admins, members, roles, participants and pins
current account then follows bob
→ only bob's kind 10009 dependency is added
→ bob's groups and their relay-scoped state join the same current result
alice is then unfollowed
→ alice's bookmark dependency, group-state demand and typed groups retract
→ work still required by another query remains shared
```
No intermediate Subscription is app-visible. `EOSE` remains attached to each exact relay request and does not mean that every nested source is complete. A kind `39000` discovered through this work also enters any broader compatible Subscription after Events accepts it.


## Tolerant projection
Events has already verified every `EventMatch::Event` before a protocol projection reads it. A projection does not verify the id or signature again. An `EventMatch::Publication` remains an explicitly pending local projection and exposes only fields Publications has materialized.
A projection reads fields it understands and ignores unrelated or malformed fields. One malformed tag does not invalidate an event or discard usable siblings. It does not manufacture a parallel list of tag failures: malformed data is not a protocol failure merely because this package cannot use it. The generic match remains available when an app needs the raw row.
A record that lacks the identity needed to join it, such as a NIP-29 state event without a usable `d` value, remains in `SubscriptionState.matches` but cannot appear as invented typed group state. This lossless raw path is deliberate; the typed result contains what the protocol package understands, not diagnostics for everything it ignored.
Typed results are derived state. If they are cached, the cache records the source Subscription revision and is rebuilt from the current bound matches whenever that revision changes. The deduplicated raw matches remain available beside it, but are not sufficient correlation input. The accepted event remains owned by Events and wins if a derived value disagrees.


## Does not own
- accepted events;
- open subscriptions or their current results;
- relay connections or wire requests;
- protocol runtime registration;
- app presentation.
