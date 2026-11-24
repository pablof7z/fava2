# fava-routing ownership and complexity review

Reviewed at `c64ee034`. `fava-routing` combines the app's ordered router answers into one
retained set of relays for each read or publication. A router picks destinations. A read or
publication decides what to do with the combined result. The evidence below records all
authored operations inside `fava-routing` and the production code paths that use them.
[Routing design and user decisions](../../docs/specs/routing.md#L787-L830) ·
[Ownership rules](../../docs/specs/boundaries.md#L332-L391) ·
[Constitution](../../.specify/memory/constitution.md#ii-one-owner-per-concern)

## Findings from this pass

- [Opening a route scans an index used only during setup](findings/routing/installed-routing-keeps-an-unneeded-route-index.md)
- [Route transitions guard against states the code cannot enter](findings/routing/route-states-no-live-caller-can-enter.md)
- [Router lookup runs the caller's clone code under the routing lock](findings/routing/router-lookup-clones-under-owner-lock.md)
- [A router's last answer can be lost while the route starts](findings/routing/router-close-can-hide-its-last-answer.md)
- [Two router crates implement the same relay list editing procedure](findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md)
- [Routes maintain a second number for each visible change](findings/routing/route-revision-competes-with-live-change-count.md)
- [The weak route handle has no current consumer](findings/routing/weak-route-handle-needs-a-current-job.md)
- [Publication routing copies an event already held as an immutable snapshot](findings/routing/publication-route-copies-its-existing-snapshot.md)

The parent audit already recorded four issues encountered again here. The recipient helper
duplicates raw tag decoding. Fallback claims authors across separate filters as already covered.
The outbox router retains its own installer. And publication treats a routing answer as final while
two router lists can still grow. The first two are duplicate or misplaced decisions. The last two
are ownership and contract problems that cross the crate boundary.
[Tag decoding](../connections-and-delivery/public-key-tag-parsing.md) ·
[Read coverage](../connections-and-delivery/fallback-loses-filters.md) ·
[Ownership loop](../connections-and-delivery/outbox-keeps-fava-alive.md) ·
[Live publication routing](../connections-and-delivery/a-running-publication-can-miss-new-relays.md)

## Source and operation coverage

The crate has two Rust files: `src/lib.rs` and its `#[cfg(test)]` module `src/tests.rs`.
The manifest declares no optional feature and the production source has no feature-gated
implementation. The authored operation inventory reconciles to 31 entries in `src/lib.rs`:
21 public inherent methods (including constructors), one public free function, three public
trait methods, four private registration methods plus its `Drop`, and `FavaRouting`'s `Default`.
The public surface contains 13 types or traits, two enum cases, and five public data fields.
Generated trait methods are excluded from the operation count. I reviewed the declared derives
with their data types. The test module contributes 41 authored functions and methods including
helpers, with 16 named test cases. Build targets exist for the library, unit tests and documentation tests.
[Manifest](../../crates/fava-routing/Cargo.toml) · [Build declarations](../../crates/fava-routing/BUILD.bazel) ·
[Production module](../../crates/fava-routing/src/lib.rs) · [Test module](../../crates/fava-routing/src/tests.rs)

| Source range | Operations and state accounted for | Observed judgment |
| --- | --- | --- |
| [Request and recipient reading](../../crates/fava-routing/src/lib.rs#L11-L75) | `RouteRequest::{read, publication, as_read, as_publication}`, `ReadRouteRequest::filters`, `recipients`. A read stores all filters once; a publication holds an event snapshot. | Keep one unsplit read and one event input. The raw tag parser has a separate existing owner, and publication delivery needlessly copies the event data. `as_publication` is a convenience over matching the public enum and has only test and README consumers here. That alone does not establish whether downstream router authors need it. |
| [Router contract and ordered list](../../crates/fava-routing/src/lib.rs#L77-L143) | `Destination`, `Router::open`, `RouterObservation`, `RouterWork::{routes, changes}`, `Installed`, `Routers::{new, with}`. Both pointers in `Installed` refer to the same router allocation. | `open` owns one request's router-specific work. `routes` answers from memory and `changes` wakes a reread. Keeping destinations with discovery status avoids a separate query. `covers` stays between providers and does not leak into the app's route view. Its current author-only read coverage is insufficient for some filters. |
| [Visible state and handles](../../crates/fava-routing/src/lib.rs#L145-L225) | `RouteRevision::get`, `SelectedDestination::{relay, filters}`, `RouteState::{revision, finished, destinations}`, `Route::{snapshot, live, downgrade}`, `WeakRoute::upgrade`. | One immutable route state serves both handoff and observation. `snapshot` and `live` read the same source. `RouteRevision` duplicates its change count. The weak handle lacks a current caller or demonstrated app job. |
| [Private registration lifetime](../../crates/fava-routing/src/lib.rs#L227-L320) | `Work`, `RouteTransition`, `Registration::{handle, start}`. Tracks work, current live value, wake tasks, setup/close flags. | Cursor before first read and weak wake tasks are justified. The closed cursor shortcut loses an update. Start and close flags have no reachable competing transition. |
| [Refresh through cleanup](../../crates/fava-routing/src/lib.rs#L321-L405) | `Registration::{refresh, close}`, `Drop::drop`. Tracks refresh order, combines current provider answers, accumulates relay-filter union, replaces snapshot, releases work and tasks. | Keep the combination in `fava-routing`. The mutable index and immutable snapshot both serve this one writer. The refresh counter rejects a stale concurrent pass and serves a separate purpose from the visible revision. Running a pass and notifications outside the owner's locks supports reentry. A newer pass still does a full reread of all providers, and changed results rebuild the snapshot. This pass did not measure cost or justify replacing that design. |
| [Routing owner and public entry points](../../crates/fava-routing/src/lib.rs#L407-L548) | `OwnerState`, `Owner`, `Default::default`, `FavaRouting::{new, install, router, route}`. Holds the installed ordered list and weak registrations. | One setup transition is justified by the `fava` startup sequence. Keep first matching router lookup and allow routes during setup. The post-install registry and invoking custom clone under lock have no demonstrated architectural need. |

## Inputs, ownership and callers

Manifest reverse dependencies and a tracked Rust/Swift search produced these direct consumer
paths. `fava-profile`'s dependency is a test fixture that supplies a fixed relay router. The
product operations that use routes are in `fava-subscriptions` and `fava-publications`.
Other examples use their app-facing operations or install prepared routers through `fava`.
[Consumer manifests](../../crates/fava/Cargo.toml) ·
[Profile test dependency](../../crates/fava-profile/Cargo.toml#L27-L36) ·
[Profile test router](../../crates/fava-profile/src/live_tests.rs#L14-L51)

| Boundary | Operation checked | What belongs there |
| --- | --- | --- |
| `fava` | Builds the owner, holds the subscriptions handle, evaluates ordered router recipes, installs the result, starts restored publication delivery, delegates typed router lookup. [Assembly and lookup](../../crates/fava/src/lib.rs#L199-L245) | Assembly owns the steps. The delayed installation state allows a recipe to open a read without calling future routers. The reference cycle comes from giving one recipe/owner a strong copy of the assembler, not from ordering the routers. |
| `fava-subscriptions` and `fava-scope` | With router permission and sendable filters, open a route. Arm its wake before the first read. On filter change open a new route, then refresh relay demand. Explicit relay work is added to the picked relay-filter groups. [Read consumer](../../crates/fava-subscriptions/src/lib.rs#L553-L652) · [Scope rule](../../docs/specs/routing.md#L1037-L1045) | `fava-routing` deduplicates picks from routers. `fava-subscriptions` combines those picks with explicit relay work and keeps actual request handles. These unions have different inputs. Neither duplicates the relay's wire-level request sharing. [Subscription union](../../crates/fava-subscriptions/src/lib.rs#L828-L839) · [Wire planner](../../crates/fava-relay/src/requests.rs#L246-L302) |
| `fava-publications` | Opens a route on the stored event, uses known picks immediately, copies new picks into persisted targets, marks discovery finished. [Startup and route change](../../crates/fava-publications/src/lib.rs#L946-L981) · [Target retention and completion](../../crates/fava-publications/src/lib.rs#L1134-L1165) | Retained send targets actually survive a process restart. That is a different fact from the in-memory route, so the two collections have separate lifetimes. The disagreement over `finished` needs a behavior decision. No end-user route accessor was found in the current Rust publication API despite the routing design mentioning one. [Public API search entry](../../crates/fava-publications/src/lib.rs#L199-L315) · [Older design claim](../../docs/specs/routing.md#L1107-L1111) |
| `fava-router-app` | Saves the full read filters at open, watches its configured relay list, sends every filter everywhere on it, claims no specific coverage. [Provider](../../crates/routers/app/src/lib.rs#L86-L122) | The app's fixed-list selection is its own policy. The mechanics of editing that list duplicate `fava-router-fallback`. |
| `fava-router-fallback` | Saves the request, then reads earlier picks and its own list each pass. Covers remaining authors/recipients or missing authorless filters. [Provider](../../crates/routers/fallback/src/lib.rs#L74-L151) | A normal provider should own fallback policy. An engine-recognized last-router role is unnecessary. The rule that awards read coverage has a concrete cross-filter mismatch. |
| `fava-router-outbox` | Saves the request, tracks unresolved keys, uses ordinary fixed-relay and local subscriptions, reads its relay-list and assignment state, and signals changes. Its picker counts each key's relays across all choices so far. [Opening and retention](../../crates/routers/outbox/src/lib.rs#L162-L245) · [It uses normal subscriptions](../../crates/routers/outbox/src/lib.rs#L347-L363) · [Route answers and picker](../../crates/routers/outbox/src/lib.rs#L491-L679) | Route destinations and outbox key assignments have different responsibilities. The engine holds relay/filter groups while outbox preserves its per-key allocation and cap through future passes. Moving that picker into the engine would teach general routing an outbox rule. The provider mutates its assignments during a pass, even if the engine later discards that pass. This review did not establish an incorrect result from that interaction. |
| `fava-live` | Supplies the current state, retention, revision, deferred notifications and change cursors. [Value replacement](../../crates/fava-live/src/lib.rs#L400-L485) · [Change cursor](../../crates/fava-live/src/lib.rs#L733-L784) · [Lifetime retention](../../crates/fava-live/src/lib.rs#L1083-L1094) | Keep one live-state implementation. The caller owner still decides *when* its own visible facts changed. Route code should not maintain a second count or assume a closed cursor has no unseen values. |

## Decision checks

The user asked for immediate use of each available destination for reads and publications. In
the documented order, earlier routes may gain relays and never lose them. I treated those
requirements separately from the current `Arc` and mutex choices. I also checked why the router
list is installed once, why built-in router policy is outside the routing crate, why scopes can
skip routers, and why the result omits router identities and reasons. These are current contracts
or visibly labeled design choices. The absent relay-hints provider and the proposed connected
relay preference are already documented as incomplete or deferred, and do not by themselves
justify adding machinery to this engine.
[Incremental use](../../docs/specs/routing.md#L675-L690) ·
[Scope rule](../../docs/specs/routing.md#L692-L698) ·
[Retained picks and output](../../docs/specs/routing.md#L818-L833) ·
[Deferred policy](../../docs/specs/routing.md#L899-L928) ·
[Earlier hint finding](../connections-and-delivery/relay-hints-are-unbuilt.md)

## Evidence and limits

- Read all production and test Rust for `fava-routing`; inspected its manifest, build declarations,
  README, routing decisions, relevant sections of the boundary and product guidance, the direct
  call paths above, and the matching tests. Test helpers are deliberately outside production
  ownership. For example `CoverRest` implements a fallback policy as a controlled router in
  routing tests. The real fallback behavior belongs to `fava-router-fallback`. [Controlled test router](../../crates/fava-routing/src/tests.rs#L82-L135)
- Eight existing unit and documentation test targets freshly passed for `//crates/fava-routing/...`
  and `//crates/routers/...` at this revision. This checked existing tested behavior. The startup
  finding has an additional temporary public-contract exercise that used the built libraries and
  produced the reported result. The app-edit and teardown issues were source checks.
  [Exact missed-update case](findings/routing/router-close-can-hide-its-last-answer.md)
- A token clone scan on routing and adjacent providers flagged duplicate source and documentation
  shapes. I read the actual matching code before judging it. The two preparations for replacing
  plain relay lists duplicate a procedure. Observations with the same fields and similar wrappers
  do not merge the app and fallback rules. Manual cross-boundary comparison found the tag decoding
  and revision duplication even without a long clone match.
  [Matched and distinct provider operations](findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md)
- No run measured route-open scaling, the cost of a full refresh, or simultaneous router task
  scheduling. No production case was found for the closed-cursor condition or a reentrant custom
  clone. This pass followed adjacent providers and consumers where they meet `fava-routing`;
  each still needs its own full operation and ownership review.
