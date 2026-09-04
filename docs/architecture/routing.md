# Routing

Routing turns one read or publication into a changing set of relay choices. It explains where the work should go; it never connects, sends, opens a `REQ` or stores events.

## Governing rule

An explicit relay list bypasses routing completely for the read expression or publication carrying it.

```text
implicit event selection or publication
→ ask every configured router
→ combine their current choices

explicit event selection or publication
→ use exactly the supplied relays
→ invoke no router for that work
```

A composed Query may contain several event selections. Each retains its own source policy; making one explicit neither rewrites nor merges with another nested selection. Within one selection or publication, the explicit list does not merge with app relays, outbox relays, hints, fallbacks or any other router contribution. Connection-level refusals still apply; bypassing routing does not bypass Relays.

## Owned state

Routing owns each active route projection:

- the read or publication being routed;
- the current relay choices;
- every reason each relay was chosen;
- current state for every router-defined input, including exact supporting-source progress read from Subscriptions;
- supporting read descriptions emitted by routers and consumed by Subscriptions;
- its revision and change signal.

Router configuration is immutable after construction unless a concrete need proves otherwise.

The route projection preserves what each router reports without interpreting router-specific meaning. The router remains responsible for deriving that opinion from public owner state. Events owns accepted events and relay lists, Subscriptions owns source replay projections, Accounts owns the current account, and Relays owns connections and wire work.

## Router contract

A router receives a read or publication description and returns its current opinion:

```text
relay choices
router-input states
supporting read descriptions that may advance them
```

A choice identifies the relay and says why it was selected. Each router-input state has a stable router-defined identity, an optional current value with evidence from its owning state, source progress and an explicit unsettled or settled status. Routing retains those fields generically; it does not learn what an author relay list, hint or protocol concept means.

How heterogeneous router-specific knowledge is represented as public Rust and foreign-language values is unsettled. The common contract requires the information to remain inspectable and composable, but the architecture does not invent opaque placeholders or select an erasure/downcast scheme without a viable end-to-end shape.

A supporting read is one ordinary raw Query whose event selection already carries explicit acquisition relays. It therefore does not recurse through routing and cannot disagree with another relay field. Each supporting Query has a stable identity within its route opinion.

Subscriptions reads the current supporting descriptions across active routes and owns one internal query node for each distinct description. That node, not Routing, exposes semantic read demand to Relays and current accepted matches plus source replay back to the router input. No app handle is created. When no active route retains the description, Subscriptions removes that interest without disturbing equivalent work still shared elsewhere.

A router may change its opinion when its inputs change. It exposes current output plus a change signal; consumers never reconstruct its output from notifications.

A router does not:

- judge another router's choices;
- veto another router;
- open a connection;
- send `REQ`, `EVENT` or `AUTH`;
- own events or relay lists;
- decide when delivery is good enough.

## Composition

For an implicit read or publication, all configured routers run independently. Ordinary choices are unioned. If there are no current ordinary choices, configured fallback choices are unioned instead.

When several routers choose the same relay, routing keeps one relay and every reason. Router order does not determine correctness. No router is asked whether another router was right.

An empty contribution means only that this router currently has no relay to add. It does not say why. Generic router-input state retains the current value, source progress and settlement separately so a router can preserve that distinction without adding its vocabulary to Routing.

Current choices are usable immediately; one router's unresolved input does not delay another router's relay. A route with no current ordinary or fallback choices has no destinations and may gain them later. Routing never invents a relay that no configured router contributed.

The combined route changes whenever any router changes. Subscriptions reread choices and update semantic read demand. Publications rereads choices and commits new destinations; if Events has accepted the current signed event and Publications has consumed that result, the new destination changes semantic send demand. Routing itself produces neither read nor send demand.

## App relay router

The app relay router accepts a small set of relays supplied by the app.

For every implicit read and publication, it contributes all of them. This is what “always used” means: other routers may add relays, but cannot remove app relays.

It performs no discovery and has no dependency on Events.

An explicit relay list bypasses it.

## Outbox router

The outbox router accepts indexer relays at construction.

For a read about an author, it contributes that author's write relays from their current kind `10002`.

For a publication, it may contribute:

- the acting account's write relays;
- the read relays of people the event is intended to reach.

The exact publication-recipient rules belong to the publication description. The outbox router does not infer protocol meaning from arbitrary tags.

### Discovering relay lists

If Events already knows the current kind `10002`, the outbox router uses it immediately.

For each author and routing role, the outbox router maps two facts into the common router-input state:

```text
accepted list in Events: none | kind 10002(event id, applicable relays)
discovery source replay: indexer and exact request coverage → pending | EOSE
```

`known-empty` is derived only when Events has accepted a real kind `10002` and that event selects no relay for the requested role. No accepted list plus `EOSE` means only that the author was absent from that exact source's stored replay. It does not create an empty list, prove global absence or stop a later live event from becoming the accepted list.

The generic state carries the author-and-role as the router-defined input identity, the accepted event and applicable relays as its optional current value, and exact indexer replay as source progress. These facts pass through the same contract as every other router's input state; `fava-routing` contains no outbox field, type or branch.

If there is no accepted list, the router emits a supporting Query for that author's kind `10002` whose event selection acquires from its configured indexer relays. The read is one internal subscription over the unresolved author set. It retains replay progress per exact indexer source and request coverage, and remains live after `EOSE`. Because source policy is already explicit in that selection, routing is skipped and no recursive outbox lookup occurs.

```text
route alice's events
→ alice's relay list unresolved
→ explicitly ask the indexers for alice's kind 10002
→ Events accepts a relay-list winner
→ outbox route changes
→ dependant read or publication gains alice's relays
```

Indexer relays are discovery inputs. They are not automatically destinations for the original read or publication.

If one indexer reaches `EOSE` while another has not, both facts remain visible. If a live source later produces a valid kind `10002`, Events accepts the winner and the outbox input immediately derives from that list; the earlier `EOSE` remains source progress, not a negative event to retract.

## Staged publication route

Current choices are usable while discovery is unreachable, and later choices extend the current route:

```text
app relay router                                      → r1
acting author's cached kind 10002 write relay         → r2
first recipient's cached kind 10002 read relay         → r3
later recipient, no accepted list; indexer unreachable → unresolved

the indexer later returns that recipient's kind 10002  → r4 is added
```

Routing exposes `r1`, `r2` and `r3` immediately, with their distinct reasons. The unresolved recipient does not delay or erase them. When Events accepts the later recipient list, the route adds `r4` and wakes Publications. Routing neither stores the publication's delivery obligation nor sends the event.

An accepted recipient list that selects no read relay is separately `known-empty`. Another recipient for whom an indexer reaches `EOSE` without a list is only absent from that source's replay. These states never collapse into one empty result.

## Relay hint router

The relay hint router contributes relays carried by normalized hints in the read or publication description.

Hints may come from:

- relay hints in Nostr references;
- relay values in `e` or `p` tags;
- relays that actually delivered a referenced event.

The router receives normalized references and occurrences. It does not decode every protocol or inspect another owner's private state.

Hints are suggestions, not commands. Connection restrictions and fan-out rules remain separate from routing.

## Fallback router

The fallback router accepts relays to use only when every ordinary router currently contributes none. It performs no discovery.

An unresolved ordinary router does not delay fallback work. If an ordinary destination appears later, it replaces the fallback choices for that route. Explicit relays bypass the fallback router with every other router.

App, outbox, hint and fallback routers are examples of the router contract, not an exhaustive list.

## State propagation

```text
new kind 10002 winner in Events
→ outbox router wakes and rereads it
→ active route projection changes
├── for a read, Subscriptions changes semantic read demand
└── for a publication, Publications durably acquires new destinations
    → if Publications has consumed committed Events acceptance, it changes semantic send demand
→ Relays translates semantic demand into wire work
```

No root object advances this sequence. Each owner transitions from a change in its declared dependency.

## App-facing shape

```rust
// Illustrative only.
let fava = Fava::new()
    .router(AppRelays::new([app_relay]))
    .router(Outbox::new([indexer]))
    .router(RelayHints::new())
    .router(Fallback::new([fallback_relay]));

// Routers contribute together.
fava.subscribe(query);
fava.publish(event).await?;

// Explicit relays bypass every router for this event selection or publication.
fava.subscribe(Query::events().kinds([1]).from([relay]));
fava.to([relay]).publish(event).await?;
```

The app can inspect the current route and every contributing reason without performing the read or publication.

## Provisional crates

```text
fava-routing          router contract, active route projections and composition
fava-router-app       configured relays always included in implicit routes
fava-router-outbox    relay-list routing and indexer discovery
fava-router-hints     normalized relay hints and event occurrences
fava-router-fallback  relays used when ordinary routers currently contribute none
```

Each router crate is independently optional. `fava` assembles the chosen routers but owns no routing state or decisions.
