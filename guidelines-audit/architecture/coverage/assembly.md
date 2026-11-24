# Assembly, scope, and built-in router ownership review

Reviewed at `c64ee034`. `fava` is the app-facing assembly and composition owner. `fava-scope`
holds the session and the resolved relay policy for one operation. The three built-in router
crates each choose different destinations. The decision to compose those answers remains with
`fava-routing`. The inventories and range checks below distinguish these jobs from extra work
inside or between them.
[Product boundaries](../../../docs/specs/boundaries.md#L1439-L1484) ·
[App entry and composition](../../../docs/specs/fava.md#L1549-L1670) ·
[Resolved relay scope](../../../docs/specs/scope.md#L1463-L1558) ·
[Router decisions](../../../docs/specs/routing.md#L1037-L1135)

## Findings

The [ten new findings](../findings/assembly/README.md) cover work retained by the wrong owner,
duplicated query startup, unnecessary evaluation, consistency across owner transitions, and
extra work on an outbox lookup. They are source findings. The earlier routing pilot independently
reproduced its distinct missed-last-wake defect.
[Routing pilot](../routing-pilot.md)

The review reconfirmed four earlier findings. A router and its installer can keep each other
alive. Post-construction options can split a handle from earlier clones. The two simple relay
list owners use the same edit procedure. The fallback router's author-only coverage can lose
per-filter demand. The providers' purpose and their edits are separate judgments.
[Outbox lifetime](../../connections-and-delivery/outbox-keeps-fava-alive.md) ·
[Split settings](../../connections-and-delivery/setup-splits-shared-owners.md) ·
[Shared edit procedure](../findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md) ·
[Fallback coverage](../../connections-and-delivery/fallback-loses-filters.md)

## Review coverage

The authored syntax inventory has **280 production functions and methods in 17 Rust files**
and **287 test functions and methods** across 11 test-only files and six inline test modules,
plus the test-only `NestedQueries::subscriptions` helper.
The production totals are 196 in `fava`, 25 in `fava-scope`, 12 in `fava-router-app`, 11 in
`fava-router-fallback`, and 36 in `fava-router-outbox`. The ranges account for those operations,
including the feature-gated Rust projections. `Filter` also declares 11 setters through local
macros. `Values` declares collections of tuples and supported scalar conversions through local
macros. Four live-source types use the shared binding macro. Those expansions are reviewed at
their declarations and are outside the authored syntax denominator. The three Swift files are
reviewed separately below. The tests supply behavior evidence where relevant, without a claim
that every test helper received a separate ownership review.
[Inventory and build coverage](../inventory.md#rust-source-checklist)

### fava

| Source range and count | Operations and state checked | Ownership and complexity judgment |
| --- | --- | --- |
| [Defaults and settings](../../../crates/fava/src/lib.rs#L49-L110), 3 | `Settings::{resolve,session_now,scope_as}` reads the live default session and applies builder options to a `Scope`. | Late binding belongs at operation start. Work eligibility, router suppression and read admission still use `fava-scope`. Nested inheritance has the separate empty-set issue. |
| [Assembly and router recipes](../../../crates/fava/src/lib.rs#L111-L249), 5 | Both `new` methods, recent-check capacity, typed router lookup, relay pool. Startup wires event and stop callbacks, waits for restored cache entries, installs routers, then starts delivery. | The wait orders startup effects owned by others. The relay pool, event store and publication rollout retain their own state. Post-construction capacity already splits the assembled graph. |
| [Session state](../../../crates/fava/src/lib.rs#L250-L314), 6 | `log_in`, `log_out`, `current_pubkey`, `can_sign`, `set_session`, `ops`. One mutex serializes the session and key writes. Publication receives the signer after the session change. | App default ownership belongs here. Key-only notifications serve a separate contract from signer changes. Two immediate writes leave views temporarily inconsistent and admit reentry. The common `Ops` bundle retains unrelated owners. |
| [App operations](../../../crates/fava/src/lib.rs#L315-L490), 12 | Query, observe, count, sign, encrypt and decrypt, publication start description and progress, stop, plus the draft `Encryptor` implementation. | Query and publish delegate. Signing and peer/algorithm decisions stay with `fava-signer`; `fava` orchestrates the selected signer and cache, and shares the encrypt path with draft encryption. Store misses can repeat an in-flight decrypt under the earlier finding. |
| [One read and publication builder](../../../crates/fava/src/lib.rs#L491-L591), 7 | `QueryBuilder::{only_on_relays,get}` and five `PublishBuilder` methods. A one-shot read starts nested local-only fields before asking the ordinary observation query. | No request or alternate cache lookup. A publication takes the shared context, then delegates. Similar setting vocabulary names the same app-facing concept and should continue resolving through one rule. |
| [Subscription description](../../../crates/fava/src/lib.rs#L592-L829), 18 | Scope, filter, hook and delivery options; `start` and `start_closed`. | The description chooses the operation's policy. Skipping cache overrides sharing and recent checks so a relay is asked directly. Lower owners apply observation and wire decisions. |
| [Subscription assembly and handles](../../../crates/fava/src/lib.rs#L830-L1086), 8 | `start_inner`, `entered`, `of`, `current`, `requests`, `filters`, `close`, `stop`. Wires one observation to one demand owner, matches delivered and wanted filters, adapts hook handles, retains both and nested demand. | App-level lifetime composition belongs here. Cache visibility and network demand stay separate. The earlier callback-thread finding still applies. Repeated hook adapters have distinct inputs and use the same runtime-entry helper. |
| [Filter graph and setters](../../../crates/fava/src/filter.rs#L11-L429), 16 | Conversions, `fold`, plain snapshot, slot identity and apply, `Slot::{new,started}`, filter construction, shared setter, plain and operation folds. Eight generated set setters and three generated scalar setters join `custom_tags` at `set`. | App-facing live field binding belongs here. Matching and filter encoding stay lower. Plain snapshot deliberately opens no query. An eager value read to discover a static field identity is extra work. Updating a filter uses the same immediate notification pattern as the session, under its own setter lock. |
| [Query context](../../../crates/fava/src/live_query.rs#L1-L185), 6 | `Config::{over,is_empty}`, `Bindings::{combine,get}`, identity clone and conversion. The lookup holds weak node identity, a retained result and its namespace; competing sibling bindings become ambiguous. | Context determines which work belongs to a query. Competing sibling routes need isolation, so this is separate from deduplication of live signals in `fava-live`. Empty additive relays currently collapse intent. |
| [Query description and start](../../../crates/fava/src/live_query.rs#L186-L463), 20 | Event `flat_map`, empty/new/edit, five setting setters, difference/intersection and shared `operate`, ordinary and sorted starts, result access and lifecycle. | Mapping delegates event membership and witnesses to `fava-observations`. Keeping a quieter set next to a ranked list has app-facing value. Retaining the query description is intentional for drop and dedup identity. |
| [Nested-query registry](../../../crates/fava/src/live_query.rs#L464-L761) · [Request view](../../../crates/fava/src/live_query.rs#L764-L833), 16 | Stop control, registry construction, start/check/insert, sweep, signal, capture/held, child creation/removal, close/stop, requests/request view and pieces. `subscriptions` is test-only. | Namespace identity and captured upstream lifetime belong to composition. The registry owns which query starts. It currently starts work before claiming that job. The request view intentionally keeps no strong owner in the cached graph. |
| [Set and coherence operations](../../../crates/fava/src/meet.rs#L1-L303), 16 | `Piece` cloning and empty/plain/event-backed conversion, `Moving` count and merge, fold, current checks, union, gated reads, difference/intersection support. | This is app composition above an ordinary live view. A coherent input snapshot in `fava-live` does not know whether a nested observation has applied a new filter. Keeping the last whole result needs this distinction. Several views compute a related set from their own notification inputs. There is a live policy distinction to preserve. No right-sized replacement or cost was established here. |
| [Set composition](../../../crates/fava/src/live_query/compose.rs#L1-L251), 4 | `composed`, `union`, value `flat_map`, `intersect_by`. Own projected membership, supporting event deduplication, scoped context and per-value mapping memo. | Witness identity is still owned by the observation. Merging or selecting it for a composed answer is app-facing policy. A richer view and quiet membership view should share results only while preserving their distinct wakes. |
| [Bound child queries](../../../crates/fava/src/live_query/bind.rs#L1-L305), 4 | `stop`, `drop`, `reconcile`, `bind_first`. Creates children for newly selected values, removes dropped children, tracks current inputs, projects first sorted value and retains combined witnesses. | Parent-to-child demand and teardown belong to composition. Sorting full child results to select one and reranking after parent-only evidence changes adds work. |
| [Keyed subscription descriptions](../../../crates/fava/src/live_query/subscription_set.rs#L1-L85), 8 | Clone, factory description, start key discovery, read keys, make bound builder, read requests, close/stop discovery. | This owns discovery and context capture. `fava-feed` owns starting and replacing its page/head children. The split prevents a second page planner here. |
| [Accepted field inputs](../../../crates/fava/src/values.rs#L1-L121), 8 | Trait, `Live`, fixed, `Option`, set, array, vector and borrowed string. Macro tuple and scalar conversions. | One coercion into `FieldValue` and one path from there. The scalar macro exists because the blanket implementation would overlap with `Live`. No extra filter matching rule here. |
| [Rust Swift projection](../../../crates/fava/src/uniffi.rs#L1-L314), 39 | `PublicKeyQuery::new`, `PublicKeyValues::into_field`, ten `Fava` members, twelve `Filter` members, ten subscribe and five publish members. Four `live!` declarations. | Plain projected values, trait erasure, and Swift's object ownership adapt the same builders. No separate query/filter evaluation. The Swift API may intentionally expose fewer entry points. |

### fava-scope and the built-in router providers

| Source range and count | Operations and state checked | Ownership and complexity judgment |
| --- | --- | --- |
| [Session](../../../crates/fava-scope/src/lib.rs#L11-L82), 7 | Key, optional signer, equality, formatting, three caller conversions. | A read-only key and a signer object have different identity. Signer stays open to other crates. The session asks the signer for its own public key. |
| [Resolved context](../../../crates/fava-scope/src/lib.rs#L84-L229), 15 | Default, four setters, eight selection/getter operations, equality and formatting. | One owner for the exclusive/additive rule across reads and writes. `Scope::signer` can use `Session::signer` rather than matching the same variants itself. Setting additive relays after exclusivity retains an ignored set as noted earlier. |
| [Scope's Swift projection](../../../crates/fava-scope/src/uniffi.rs#L1-L33), 3 | Two constructors and key read. | Reuses Rust session behavior. The foreign signer marker erases the type without requiring a signer registry in scope. |
| [App router](../../../crates/routers/app/src/lib.rs#L1-L122) · [Swift](../../../crates/routers/app/src/uniffi.rs#L1-L15), 12 | Recipe, constructor, formatting, live list, three edits and shared edit path; captures read filters, assigns them to each relay, listens; one projection. | Its unconditional assignment differs from the fallback decision. List writing is serialized, and the two simple routers duplicate that write procedure. |
| [Fallback router](../../../crates/routers/fallback/src/lib.rs#L1-L151) · [Swift](../../../crates/routers/fallback/src/uniffi.rs#L1-L25), 11 | Recipe, empty default, live list, edits, request opening and observation. Swift starts from its supplied list because typed router lookup is unavailable. | Fallback policy belongs here and consumes prior answers. Its author-only summary can suppress another filter. A common lower list edit can keep the policies separate. |
| [Outbox setup](../../../crates/routers/outbox/src/lib.rs#L1-L112) · [Swift](../../../crates/routers/outbox/src/uniffi.rs#L1-L15), 9 | Recipe, construction, capacity, indexer edits, publication author relay cap, Swift entry. | The router owns its own settings. Reuses ordinary `PreparedRouter` for installation. The constructor's strong assembly handle is a separate lifetime problem. |
| [Outbox edit, open and shared state](../../../crates/routers/outbox/src/lib.rs#L113-L332), 9 | Change and list view, `open_for`, `open`, eviction, shared drop, change wake, selected event and empty-answer writes. | One selected list owner in the router and one event winner selected upstream. Starting remote work before synchronous local fill and postponing idle trim add unnecessary work. Runtime list edits can outrun their own applied work. |
| [Outbox lookup and held changes](../../../crates/routers/outbox/src/lib.rs#L333-L497), 7 | Search, forget, completion, lookup drop, event change application, held observation loop, answer callback. | Ordinary app subscriptions only. The held observation's continued interest and the search's remote completion are separate facts. Generic check evidence already exists in `fava-subscriptions`; the earlier design leaves its reuse open. |
| [Outbox routing rules](../../../crates/routers/outbox/src/lib.rs#L498-L741), 11 | `routes`, `changes`, list and writes, request keys and selection basis, narrowing, relay picks, indexer kinds, relay list parsing and tag interpretation. | Keep protocol interpretation and per-key relay selection here. Destination combination belongs to `fava-routing`; replacement ranking belongs to the event and observation path. `pubkeys` and the route branches decode request details in different passes, a cost lead without measured amplification. |

### Swift support owned by fava

| Source | What it does | Judgment |
| --- | --- | --- |
| [HeldProperty.swift](../../../crates/fava/swift/HeldProperty.swift) | Environment access, view identity slot, `Held` input/update/read. | Holding one native object per view and input combination has a SwiftUI lifetime job. The app selects the environment object. No domain state. |
| [LiveProperty.swift](../../../crates/fava/swift/LiveProperty.swift) | Live slot and two sources, observed read and update for a SwiftUI identity. | Native observations already own wake and value delivery. The direct-source form unnecessarily needs the library environment. The common slot can serve both inputs. |
| [LiveSources.swift](../../../crates/fava/swift/LiveSources.swift) | Four external live types opt into the local Swift `LiveSource` protocol. | Marker conformances only. No second observation or conversion policy. |

## Actual boundary callers

| Caller or owner | Relationship followed |
| --- | --- |
| `fava-feed` | Starts ordinary `SubscribeBuilder`s, changes their filters, uses captured `StartedSubscriptionSet` keys, and owns page/head creation and cleanup. `fava` owns the underlying observation/demand pairing. [Dynamic feed](../../../crates/fava-feed/src/sources.rs#L141-L171) · [Head startup](../../../crates/fava-feed/src/lib.rs#L559-L651) |
| `fava-simple-groups`, `fava-profile`, `fava-follows` | Select protocol filters and compose ordinary subscription descriptions. Group composition uses `intersect_by`, `bind_first` and keyed subscriptions. The library performs generic composition without reading group rules. [Group composition](../../../crates/fava-simple-groups/src/composition.rs#L1-L105) · [Profile entry](../../../crates/fava-profile/src/lib.rs) · [Follows entry](../../../crates/fava-follows/src/lib.rs) |
| `fava-subscriptions`, `fava-publications`, `fava-observations` | Subscription applies the resolved work scope; publishing checks delivery policy and follows a route; observations apply the resolved read admission and cache choice. [Relay demand](../../../crates/fava-subscriptions/src/lib.rs#L553-L652) · [Publication](../../../crates/fava-publications/src/lib.rs#L790-L881) · [Observation](../../../crates/fava-observations/src/lib.rs#L96-L130) |
| `fava-routing` | Builds route results from app-ordered providers. The app/fallback edit procedure is duplicated, while fixed assignment, earlier-answer fallback and outbox discovery remain different decisions. [Installation and combination](../../../crates/fava-routing/src/lib.rs#L321-L381) · [Pilot and providers](../routing-pilot.md#inputs-ownership-and-callers) |
| `fava-repl`, Swift fixtures and examples | Rust terminal calls the ordinary builders and router API. Swift app and fixture hold generated feeds and publications through the app-facing wrappers. [Terminal bindings](../../../examples/fava-repl/modules/fava/mod.rs) · [Swift wrapper fixture](../../../fixtures/swift-fava/Tests/SwiftFavaTests/HeldLiveTests.swift) · [Swift group view](../../../examples/fava-groups/ios/Sources/GroupScreen.swift) |

## Run evidence and remaining questions

- Fresh Bazel tests selected `//crates/fava/...`, `//crates/fava-scope/...` and `//crates/routers/...`.
  Twelve of 13 targets passed. `//crates/fava:close-on-eose` failed after the demand view had
  removed the relay but the mock's wire record had no `CLOSE` for it at the assertion. An isolated
  fresh rerun passed. That is one observed failure and one pass. Its cause and app impact remain
  open.
  [Exact assertion](../../../crates/fava/tests/close_on_eose.rs#L112-L135)
- All five library targets built with `--//:uniffi`. This covers the projected Rust features.
  The review did not execute SwiftUI view mounting or a real relay.
- Counts include the operation descriptions in 11 separate test files and six inline test modules,
  as well as the test-only helper in the nested registry.
  `fava` integration tests cover scoped SDK calls, relay close and list change work. Router tests
  exercise configured additions, fallback and outbox lookup and retention. They do not prove the
  reported reentrant and concurrent orderings. No benchmarks were added or used to assign
  costs to the hypothesis about composition or cache retention.
  [Integration build targets](../../../crates/fava/BUILD.bazel#L16-L96) ·
  [Outbox tests](../../../crates/routers/outbox/src/lib.rs#L742-L1180)
