# Event observations, relay demand, and feeds

Reviewed at `c64ee034`. `fava-observations` owns which events each observation selects.
`fava-subscriptions` owns the relay requests that can supply those observations. `fava-feed`
owns merging several observations into an ordered list and deciding when and where to page.
Their neighbors retain different facts. `fava-events` resolves event changes and supplies the
cache query, `fava-routing` combines router picks, and `fava-relay` owns the conversation on one
connection. This review follows the calling paths and asks which facts are repeated and which
operations justify their machinery. [Constitution](../../../.specify/memory/constitution.md) ·
[Boundary guide](../../../docs/specs/boundaries.md#L1410-L1456)

## Findings from this pass

- [One observation edit forgets matching work for every relay scope](../findings/reading/observation-edit-erases-all-matching-work.md)
- [Closing an observation can mark an undelivered filter change as ready](../findings/reading/observation-can-mark-undelivered-filters-ready.md)
- [Observation backfill repeats the cache's filter decision](../findings/reading/observation-matches-cache-confirmed-events-again.md)
- [Mapped observations compute event counts and times in two places](../findings/reading/mapped-values-compute-the-same-counts-two-ways.md)
- [A subscription can combine new filters with an old route](../findings/reading/subscription-can-mix-a-route-with-new-filters.md)
- [An unchanged subscription demand still wakes feed readers](../findings/reading/unchanged-demand-still-reenters-relay.md)
- [The feed checks for an active page separately from reserving one](../findings/reading/feed-can-start-overlapping-pages.md)
- [A feed can use a previous connection's last event for a new answer](../findings/reading/feed-reuses-head-answer-for-a-new-request.md)
- [A feed can keep offering a boundary its next page cannot cross](../findings/reading/feed-can-keep-a-boundary-no-relay-can-page.md)
- [A refused page can move the next request's starting point](../findings/reading/feed-cursor-can-use-partial-refused-page.md)
- [The feed publishes a boundary from a separate read of the same paging state](../findings/reading/feed-boundary-is-published-from-a-separate-scan.md)
- [Merging feed sources can replace a signed event with an unsigned copy](../findings/reading/feed-can-replace-a-signed-event-with-an-unsigned-copy.md)

The first pass also identified issues that still occur in the paths examined here. Exact-ID
backfill can carry an older version into a wider observation. The feed looks for older history
only in currently held requests and cannot page a request containing several filters. It
rebuilds pages across filter changes and copies every filter field to construct fresh handles.
A feed listener keeps each undelivered step. Those observations link to their original pages
rather than being counted again. [Older version after widening](../../events-and-reading/observations-can-keep-an-old-version-after-widening.md) ·
[Paging after request removal](../../events-and-reading/feed-looks-for-history-in-active-requests.md) ·
[Multi-filter paging](../../events-and-reading/paging-drops-relays-that-get-several-filters.md) ·
[Page replacement](../../events-and-reading/feed-rebuilds-what-an-existing-page-knows.md) ·
[Duplicated filter conversion](../../events-and-reading/feed-copies-every-filter-field.md) ·
[Undelivered list steps](../../events-and-reading/feed-change-listener-retains-all-unread-steps.md)

## What was accounted for

| Crate | Rust files and authored operations | Build variants |
| --- | --- | --- |
| `fava-observations` | 13 files. Five production modules, 61 authored functions or methods. Eight test modules, 157 operations including helpers and 49 test declarations. | Normal library, test and documentation targets. |
| `fava-subscriptions` | One file. 22 production operations above its test module. The inline module has 47 operations including helpers and 24 test declarations. | Normal library, test and documentation targets. |
| `fava-feed` | Eight Rust files. Two ordinary production modules with 99 operations and seven more in the optional Swift bridge. Five test files with 85 operations including helpers and 50 test declarations. One authored Swift source file with five method or initializer bodies. | Normal library, tests and docs, plus the `uniffi` feature. |

The authored counts are from the tracked Rust syntax inventory, reconciled by source line
against the ranges below. They include trait declarations, implementations, constructors and
explicit `Drop` methods. They exclude generated methods, closure bodies as separate functions,
and compiler-export reachability. Closure logic was reviewed with its enclosing operation. Test
declarations are counted by attribute. Test code establishes what a test checks and is not part
of the production ownership count. [Repository inventory](../inventory.md) ·
[fava-observations build](../../../crates/fava-observations/BUILD.bazel) ·
[fava-subscriptions build](../../../crates/fava-subscriptions/BUILD.bazel) ·
[fava-feed build](../../../crates/fava-feed/BUILD.bazel) ·
[fava-feed feature](../../../crates/fava-feed/Cargo.toml#L18-L29)

## fava-observations

The registry owns view IDs, indexes weak references to active views, and finds which views are
affected by a change. A view owns the selected IDs and committed filters. It serializes
delivery for that view. Registrations, refilters, incoming resolved events and close are the
write paths. `fava` creates the registry while assembling its event owner, hands out plain
event queries, and pairs each view with network demand. `Fava::subscriptions_open` reads the
registry count. Live query composition consumes the mapped outputs.
[Assembly](../../../crates/fava/src/lib.rs#L178-L218) ·
[Count and query callers](../../../crates/fava/src/lib.rs#L315-L329) ·
[One-shot caller](../../../crates/fava/src/lib.rs#L513-L529) ·
[Live observation caller](../../../crates/fava/src/lib.rs#L873-L904) ·
[Mapped output caller](../../../crates/fava/src/live_query.rs#L211-L237)

| Source and operation range | What belongs there | Judgment |
| --- | --- | --- |
| [`items.rs`, 8](../../../crates/fava-observations/src/items.rs#L1-L55) | Default, push, length and empty checks, borrowed iteration, owned iteration, borrowed `IntoIterator`, collection. Inline storage for the first value of either callback list. | Same data structure handles both added events and removed IDs. Iteration and owned traversal need distinct types. The collection leaks its storage choice into the public API, but an ergonomic replacement and its allocation effect were not established. |
| [`lib.rs`, 17](../../../crates/fava-observations/src/lib.rs#L23-L426) | Delta emptiness/touched IDs, registry `new`, `observe`, `open`, `query`, `deliver`, observation `filters`, `delivered`, `close` and drop, view `refilter`, `apply`, `emit`, `close`, registry `memberships`, and `unregister`. | The weak event-worker callback separates source lifetime and active views. Delivery takes the registry lock for candidate discovery and releases it before invoking a view. Committed versus delivered filters distinguish work accepted from work the callback saw, but close can misreport that distinction. Backfill ownership repeats the already completed query decision. |
| [`mapped.rs`, 9](../../../crates/fava-observations/src/mapped.rs#L12-L246) | `seen_from_witnesses`, `By::order`, `mapped`, held-state default, insert/remove, membership flip, `seen`, `witnesses`. The callback owns event-to-values and per-value counts, and sends separate wakes for value membership and witness changes. | Keep deduplication at event ID and the two signals. An unchanged set need not wake membership readers. Both statistics outputs repeat the count and extrema rule. |
| [`routing.rs`, 12](../../../crates/fava-observations/src/routing.rs#L1-L293) | Anchor choice and default, index insertion/removal and generation lookup, pending/forget/complete/matching, posting edits/candidates and generic posting update. `Registry` owns mutation under its lock. | The posting index identifies candidates; `PreparedEvent` owns exact matching. A view already holding an ID takes a different update path. Global invalidation treats other relay scopes as if their registrations changed. |
| [`selection.rs`, 15](../../../crates/fava-observations/src/selection.rs#L1-L233) | Missed IDs, backfill and diff, generation access and increment, index matching/membership/contains, incremental apply, add/replace/remove, admission helpers and exact-ID check. Holds selected, superseded, unsigned and confirmed IDs. | Keep observer-local membership history and the generation that detects stale matches. `fava-events` owns replacement and deletion resolution. Selection obeys resolved IDs and limits live filtering to matching predicates. The cache query and observation differ on retained items, but the fresh answer need not be selected twice. |

`items.rs` and `mapped.rs` are re-exported by the crate. The normal `lib.rs` also exposes
`FavaObservations`, `Observation`, and the observation delta and callback types. `routing` and
`selection` are internal modules. `fava` re-exports the app-facing observation delta and helper
types. Test modules were enumerated individually: `mod` declares them, `support` drives the
matching oracles and fixtures, `routing` compares the index to a full scan, `observations`
checks lifecycle, filtering, relay admission and held events, `mapped` checks aggregation,
and `burst`, `ingestion`, and `match_cost` measure delivery workloads.
[Module and export declarations](../../../crates/fava-observations/src/lib.rs#L14-L21) ·
[Facade exports](../../../crates/fava/src/lib.rs#L22-L31) ·
[Test modules](../../../crates/fava-observations/src/tests/mod.rs)

## fava-subscriptions

Each subscription owns its wanted filters as applied to one route, active per-relay request
handles, and the answers that release one relay under `close_on_eose`. It also owns the
option to reuse recent checks. The shared cache of checks is per `FavaSubscriptions` clone
family, keyed by relay and event address. `fava` provides the observation's committed filters,
the fixed scope, a relay-pool lookup and the event worker. `fava-subscriptions` never sees the
observation's held set. Its `RelayRequest` gives the app the request and connection facts it can
inspect without holding an independent network request. [Assembly](../../../crates/fava/src/lib.rs#L185-L217) ·
[Demand caller](../../../crates/fava/src/lib.rs#L981-L993) ·
[App's request handle](../../../crates/fava/src/lib.rs#L1036-L1079)

| Source and operation range | What belongs there | Judgment |
| --- | --- | --- |
| [Public input and recent checks, 6](../../../crates/fava-subscriptions/src/lib.rs#L20-L232) | `SubscribeInput::new`, `addresses`, `holds`, check constructor, record and narrow. Only whole replaceable addresses can justify skipping; partial kind coverage preserves the whole filter. | The relay owns EOSE and the wire planner owns filter coverage. Deciding if a caller can accept a previously checked address is a separate subscription policy. `checks.narrow` repeatedly derives addresses for existing held filters within its loop. Complexity is a lead until measured with real sizes. |
| [Request views, callbacks and release, 6](../../../crates/fava-subscriptions/src/lib.rs#L234-L442) | `Requests::{publish,finish,eose_heard}`, `Callbacks::{with_handle,options}`, `release`. Owns published requests, the exact open request's completion token, callback reachability and the recent check write on release. | The token is justified by late callbacks across request replacement. Event worker ordering belongs upstairs in `fava-events` and on the relay handoff, while the subscription adds its handle. Recording a relay check on release is the agreed policy. It does not independently claim when the relay last sent EOSE. |
| [Shared construction, 2](../../../crates/fava-subscriptions/src/lib.rs#L444-L492) | `FavaSubscriptions::new` and capacity setting. | Shared demand services need assembly without holding each subscription. Capacity replacement can create two settings after a clone, which the original report already covers. |
| [Network intake, 2](../../../crates/fava-subscriptions/src/lib.rs#L553-L627) | `subscribe` constructs true callback handles, opens the initial route, watches filter and router changes, and calls `sendable` to remove filters that match nothing. | The scope owns whether routers participate. The observation supplies the committed filters. Taking a fresh filter snapshot for a prior route wake violates the pairing between those facts. |
| [Demand reconciliation, 2](../../../crates/fava-subscriptions/src/lib.rs#L629-L839) | `refresh` combines exact explicit and routed work per relay, remembers completed questions, narrows by recent checks, plans moves and opens, performs work unlocked, then installs requests and queues skipped hooks. `add_filters` removes equal filters per relay. | The 199-line operation includes several transitions, but its map and completion checks are one demand owner's concern. Releasing the lock before starting relay work is justified by inline late-join callbacks. The needless equal moves and republishing are separate from that synchronization. |
| [Close and handles, 4](../../../crates/fava-subscriptions/src/lib.rs#L840-L915) | Owner close and drop; public `RelayRequests::close` and `requests`. Marks callback gate, aborts watcher, releases map, empties/closes the view. | Keeping the request view alive can keep its owner alive. Closing relay demand alone does not close observation selection, which is required for the corresponding app-level subscriptions and feed pages. |

The inline test module covers no-runtime local scope, request rebinding, empty queries, callback
order and reentry, recent checks and limits, then per-relay EOSE under filter changes,
route changes, sharing, and reconnect. Test-only mock routing is evidence about caller behavior.
[Inline module start](../../../crates/fava-subscriptions/src/lib.rs#L917-L955) ·
[Callback cases](../../../crates/fava-subscriptions/src/lib.rs#L1133-L1316) ·
[Recent-check cases](../../../crates/fava-subscriptions/src/lib.rs#L1372-L1568) ·
[Completion cases](../../../crates/fava-subscriptions/src/lib.rs#L1664-L2202) ·
[Capacity finding](../../connections-and-delivery/setup-splits-shared-owners.md)

## fava-feed

The feed owns a source registry, one head per filter handle, pages pinned to the relay that
answered that head, the page cursor and wait count, and a single ordered event list with
membership by source and page. It owns paging policy and list positions, while the underlying
subscriptions still own which events each observation selects and how each relay request
lives. The Rust terminal uses all three live readouts. Swift's non-benchmark consumers use
`FeedRows` as a copy of the feed's order and call back for row appearances. Neither deals in
relay frames. [Terminal callers](../../../examples/fava-repl/modules/fava_feed/mod.rs#L25-L178) ·
[iPhone group caller](../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L11-L48) ·
[Swift fixture caller](../../../fixtures/swift-fava/Tests/SwiftFavaTests/FeedScreen.swift)

| Source and operation range | What belongs there | Judgment |
| --- | --- | --- |
| [Public values and feed creation](../../../crates/fava-feed/src/lib.rs#L25-L350) | Status rank, change application and queue `next`, `Feed::{new,create,relays,boundary,events,changes,load_older,close,stop,row_appeared}`. Starts source registry and boundary wake, retains views and distinguishes closed demand from stopped selection. | Keep the two lifecycle meanings and feed-local order. The queue contract is explicit and can grow while a listener stalls. A separate mutable boundary is itself duplicated projection work. |
| [Builder and watcher setup](../../../crates/fava-feed/src/lib.rs#L352-L528) | `open`, `bounded`, `replacement`, `handles`, `collector`, inner drop, `RequestWatch::of` and drop. | Feed may prescribe only a page's relay and window, and can opt out of relay sharing for a measured answer. The converted filter fields are known duplication. Progress and connection watches read owners' current facts and have distinct lifetimes. |
| [Head and lane assessment](../../../crates/fava-feed/src/lib.rs#L530-L885) | `OpenSource::{open_head,request_of,head_event_seen,head_eose,head_subscription,load_older,cursor,relay_rows,cursors,lane_facts}`. | Keep the last matching event of the actual answer rather than recomputing from cached event history. The record survives its original request, and the row/boundary paths recompute many of the same facts independently. |
| [New page, answer, retry and source changes](../../../crates/fava-feed/src/lib.rs#L887-L1315) | `page_relay`, `attach`, `page_answered`, `retry`, `reconcile`, `reconcile_closed`, `replace`, `discard`, `drop_page_key`, source close/stop/remove/drop, `Answer::{belongs_to,restart_unless}`. | Page observation stays after EOSE to hear later changes. Reserve and launch are separate because callbacks may run inline, but checking for an earlier page needs to be part of reservation. Cursor calculation and next-window feasibility are currently separate judgments. |
| [Page tables and lifetimes](../../../crates/fava-feed/src/lib.rs#L1317-L1667) | `Done::is_set`; `Pages::{answered,record,facts,holds,add,retain,take_stale,take_changed_filters,swap,asked,count_of,in_flight,want,take_wanted,wanted_lanes,stop_all,close_all,keys}`. Owns pages, answers, waiting counts and pending setup slots. | Waiting counts and completed page totals represent different facts. Active versus locally retained page state is justified. A refused answer can advance the cursor without completing the window. |
| [Feed-wide policies and signals](../../../crates/fava-feed/src/lib.rs#L1669-L1769) | `Shared::{sources,is_open,is_stopped,load_older,page_waiting,bump,bump_relays,boundary_now}`. | One source registry is sufficient. Rows and boundary have legitimate distinct reductions of lane state. The second scan and independent boundary publication do not enforce a coherent shared view. |
| [Merged list and positional steps](../../../crates/fava-feed/src/lib.rs#L1771-L2018) | `Step::is_empty`; `State::{apply,open,release,finish,positions,listen,held_by,drop_key,held_at,list}`. One indexed list plus memberships and listeners. | Feed owns whether any source still selects an event, not whether the cache still holds it. The order tree and ID map allow different real operations. `held_by` scans the entire list even to remove one sparse page; measure page churn before adding another reverse index. Same-ID pointer replacement does not respect the event owner's signed-copy rule across sources. |
| [Source input registry, 15](../../../crates/fava-feed/src/sources.rs#L12-L222) | Input trait and both entry implementations, fixed and dynamic source interface/implementations, dynamic open/reconcile/drop. Tracks the live input, stable source indexes, head owners and watcher. | Fixed and dynamic paths have one feed constructor and one runtime owner per source. Fixed storage need not subscribe to changing source keys. The dynamic path asks only for the builders it needs and leaves general query/discovery work with `fava`. |
| [Rust-to-Swift bridge, 7](../../../crates/fava-feed/src/uniffi.rs#L17-L117) · [Swift rows, 5](../../../crates/fava-feed/swift/FeedRows.swift#L21-L77) | Event placement, step conversion, listener callback, constructor, paging entry points and listen. Swift row equality, initializer, row appearance, apply and listener forwarding. | The bridge needs indexes and distinct changed-row data. Swift consumes the native order and keeps UI state. Its array insertion/removal costs depend on location despite comments. The previous report already covers that claim. |

The normal Rust crate exports the feed, change/output types and the hidden input trait used by
its constructor. The `uniffi` build adds the generated Swift object, listener and records. Unit
tests in `tests.rs` cover source setup, relay histories, cursors, refusal, retention and
progress. `boundary`, `changes` and `dynamic` cover paging on row appearances, replaying list
steps and live source composition. The bridge's `uniffi/tests.rs` covers projection and listener
lifetime. [Crate exports and feature gate](../../../crates/fava-feed/src/lib.rs#L17-L25) ·
[Test modules](../../../crates/fava-feed/src/tests.rs#L1-L31) ·
[Bridge tests](../../../crates/fava-feed/src/uniffi/tests.rs) ·
[Prior Swift cost finding](../../events-and-reading/swift-feed-cost-claim-counts-operations-only.md)

## Checks across crate boundaries

| Possible duplication | Conclusion |
| --- | --- |
| Cache queries versus live observation selection | The same exact filter matcher belongs in `fava-primitives`. The cache makes the stored limit, expiry and version selection decisions; observation selection handles new live events and still-held history. Fresh backfill results need no second exact match. See the backfill finding. [Cache final selection](../../../crates/fava-event-store/src/lib.rs#L401-L475) · [Observation matcher](../../../crates/fava-observations/src/selection.rs#L39-L98) |
| Relay admission across stored and live reads | Both need the same association rule. Only the observation needs to remember that a held event was already confirmed. The storage review owns the shared-predicate finding. [Stored and live relay admission](../findings/storage/stored-and-live-reads-repeat-relay-admission.md) |
| Routing picks, subscription demand and relay request sharing | Routing picks destination/filter pairs, demand combines those with explicit scope and freshness, and the relay shares or emits actual wire requests. These unions have different inputs. Subscription refresh must pair filters with the route that produced its picks and avoid sending the same target operation again. [Routing refresh](../../../crates/fava-routing/src/lib.rs#L321-L378) · [Demand refresh](../../../crates/fava-subscriptions/src/lib.rs#L629-L752) · [Wire planner](../../../crates/fava-relay/src/requests.rs#L245-L295) |
| Feed observation holds versus event storage and observation output | The cache owns admitted stored events, an observation owns its selected IDs, and the feed combines simultaneous membership per source and page. An event in one of these places is a different fact from that event in another. The feed has no reason to infer one request's cursor from the cache. [Resolved changes](../../../crates/fava-events/src/lib.rs#L158-L176) · [Observation membership state](../../../crates/fava-observations/src/selection.rs#L18-L32) · [Feed membership state](../../../crates/fava-feed/src/lib.rs#L1779-L1827) |
| Keyword or clone matches in similar code | Both observation transition paths check closure and lock selection under a delivery gate. That small repeated sequence protects different transitions. Feed head/page setup repeats key registration and callback installation. It also has different request and handoff needs. The mechanical matches were leads. The genuine redundant scanning and request-wake issues are listed separately. [Observation lock paths](../../../crates/fava-observations/src/lib.rs#L256-L274) · [Delivery path](../../../crates/fava-observations/src/lib.rs#L327-L345) · [Head setup](../../../crates/fava-feed/src/lib.rs#L557-L604) · [Page setup](../../../crates/fava-feed/src/lib.rs#L951-L1035) |

## Verification and remaining questions

- Fresh default Bazel run at `c64ee034` passed all six unit and documentation targets for
  `//crates/fava-observations/...`, `//crates/fava-subscriptions/...` and `//crates/fava-feed/...`.
  The run is narrower than the first pass's failing full-suite run. It does not explain that
  failure or reproduce the additional interleavings recorded here.
- A separate program linked to the default Bazel-built libraries reproduced the feed's stuck
  boundary in three in-process relay runs. The individual finding records the mock history,
  filters, calls and observed request sequence.
- The optional bridge's two Bazel unit and documentation targets passed freshly with
  `--//:uniffi`. The authored Swift code was read. No device timing or generated Swift package
  execution was used as evidence for the ownership conclusions. Array-update cost and
  slow-listener memory remain separate questions already documented. [Swift cost](../../events-and-reading/swift-feed-cost-claim-counts-operations-only.md) ·
  [Listener retention](../../events-and-reading/feed-change-listener-retains-all-unread-steps.md)
- The complexities to measure before adding machinery are observation registration churn across
  scopes, watcher rebuilds after unchanged route replies, and whole-feed scans during rapid
  source removal. The question of using partially returned history or retained head history
  across a reconnect needs a behavior decision before a production change.
