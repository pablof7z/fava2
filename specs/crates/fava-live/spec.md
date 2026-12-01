# Feature Specification: `fava-live`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-live`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/specs/live-values.md` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-live` is the shared reactive-value primitive that every changing state owner in fava2 exposes (`fava`, `fava-subscriptions`, `fava-relay`, `fava-routing`, `fava-follows`, `fava-simple-groups`, `fava-profile`) so apps and downstream crates observe current accounts, relay connection/NIP-11 state, demand progress, and query results through one uniform mechanism.

- **Owns**:
  - One current immutable value per producer (`Value<T>`) with shared read views (`Live<T>`) and plain never-changing views (`Live::fixed` / `From<T>`).
  - Synchronous current-value reads via `snapshot()` (and coherent value+revision+closed reads via `capture()`). Note: `fava-live` exposes `snapshot()`, not a `get()` alias.
  - Wake-only change signals (`changed().await`, `Changes`) with no polling: signals announce only that a value may have changed so readers reread fresh.
  - Derived values (`map`, `zip`, `all`, `derived`) computed lazily on read, memoized until an input changes, reading consistent snapshots across shared upstream inputs, with shared-dependency deduplication for diamond graphs.
  - Producer closure (`Value::close()` or dropping the last `Value` clone) and drop-driven resource retention (`keep_alive` + derived input retention) so held views keep upstream resources alive while open and tear them down on drop or closure.
- **Does NOT own**:
  - Nostr events, filters, subscriptions, relay connections, routing, or incremental event streams (`fava-observations` owns incremental event delivery; `fava-subscriptions` and `fava` own reactive queries and `LiveQuery`).
  - Waiting or stream combinators (`wait_until`, `wait_true`, `stream`) or domain-specific accessors (`eosed()`/`relays()`): explicitly kept out by Pablo.
  - Live relay sets in scopes or requests: explicitly removed by Pablo (`fava-scope` takes plain relay sets).
  - Ambient compiler-driven reactivity or UI effect loops: belongs in host applications or UI frameworks.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-12 09:35 | `digdig` `17599/transcript^288` (`019ff524-d366-7402-9195-71d530f8ebb8`) | `nmp` | A feed whose authors come from another live result automatically recomputes when that result changes; the capability lives in the underlying primitives, not special-cased per protocol. |
| 2026-08-12 15:52 | `digdig` `17541/transcript^10872` (`019ff067-4650-7720-9526-4a9bb2c3e9b7`) | `nmp` | Output fed from one reactive query into another needs map/reduce-style transformation (e.g., filtering malformed `p` tags from kind `3`). |
| 2026-08-12 16:18–16:21 | `digdig` `17541/transcript^11161`, `^11195` (`019ff067-4650-7720-9526-4a9bb2c3e9b7`) | `nmp` | Confirmed non-closure query reduction for NMP due to Swift/Kotlin FFI constraints (superseded in Rust-native `fava2`, where `fava-live` uses closures). |
| 2026-08-13 09:52–10:10 | Codex `019ffa33-a831-78c3-8d4f-f49ae73ddbfd` (`docs/specs/live-values.md` L77–89) | `nmp` | Values derived from `$currentPubkey` automatically follow account switches and compose in chains (`active pubkey -> follows -> muted -> bookmarked events`). |
| 2026-09-01 06:11–06:13 | `digdig` `1220/transcript^7398`, `^7408`, `^7418` (`034e23e7-a971-407d-9e19-00326637f8f9`) | `fava-old` | Confirmed signal-based waiting over sleep loops, per-resource rather than coarse global wake. (Carrying payload in the signal was later superseded 2026-09-10.) |
| 2026-09-03 07:45 & 08:03 | `digdig` `1284/transcript^1573`, `^1909` (`6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`) | `fava-old` | Architectural rules: `"favour signals over cross-domain knowledge"` and `strict "nothing should poll"`. |
| 2026-09-04 12:25 | `digdig` `893/transcript^568` (`01a06c15-d2ba-7101-8760-294407e415b6`) | `fava-new` | Current account is just another reactive `"I can change"` value like a subscription result — read and reacted to through the same primitive. |
| 2026-09-06 21:23–21:24 | `digdig` `1165/transcript^209`, `^211`, `^213` (`01a07702-4d7e-749b-8a2d-d4933d976e56`) | `fava-new` | Named `.snapshot()` (read once) vs `.live()` (follow changes); confirmed shared dependency retention and releasing unshared work when the last handle drops. |
| 2026-09-10 21:02–21:09 | `digdig` `794/transcript^3593`, `^3611` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | **Supersedes 2026-09-01 payload-carrying signal**: confirmed `"Signals only say 'changed'; values are read fresh"` and lazy derived reads so two branches from one source (follows minus mutes) never mix old and new state. |
| 2026-09-15 09:40–09:57 | `digdig` `1187/transcript^954`, `^957`, `^960`, `^970`, `^973`, `^976` (`01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`) | `fava-new` | Questioned `Live` boilerplate vs Svelte; explicitly rejected adding waiting/stream combinators (`"no, we can keep the combinators thing out"`). |
| 2026-09-17 15:01–15:06 | `digdig` `1193/transcript^336`, `^360` (`01a0af10-907f-765a-af35-b12fc1d4da15`) | `fava-new` | **Supersedes 2026-09-17 11:21 live-relays idea**: explicitly removed live changing relay sets (`"no live relays can be specified"`). |
| 2026-10-28 12:53–12:55 | `digdig` `48804/transcript^105`, `^136`, `^164`, `^179` | `fava-new` | Confirmed drop-based resource teardown while also requiring explicit `close()` so an owner can close work even while views remain referenced in memory. |
| 2026-11-03 19:19 | `digdig` `49094/transcript^10`, `^92` (`8e21731b-60c2-40e5-b578-f0480060d412`) | `fava-new` | Reactive composition where one live result feeds another must be built at the primitive level, with protocol crates (`fava-follows`) providing a DSL on top. |
| 2026-11-09 19:34 | `digdig` `50739/transcript^4401` (`01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`) | `fava-new` | Reported 299.7% CPU in `fava-repl` under composed queries (`"it's killing my ocmputer"`), driving shared-dependency deduplication for diamond graphs in `fava-live`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors grounded in Pablo's verified requirements and `fava-live`'s core contract are encoded in the executable BDD suite (`crates/fava-live/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Shared immutable live values, synchronous snapshots, and wake-only signals (Priority: P1)

A producer publishes changing state through a `Value<T>` while any number of consumers hold `Live<T>` views, read the current immutable snapshot synchronously via `snapshot()`, accept plain fixed values through the same `Live<T>` type, and await wake-only change signals (`changed().await` / `Changes`) without polling.

**Why this priority**: Unified `Live<T>` observation with synchronous `snapshot()` and wake-only signals is the foundational primitive used across every state owner in fava2.

**Independent Test**: Create a `Value<String>` and attached `Live<String>` views, retain an earlier `Arc<String>` snapshot across updates, verify fixed views read as closed, and verify single wakes, coalesced multi-update wakes, and independent per-view cursors without polling.

**Acceptance Scenarios** (`crates/fava-live/tests/features/live_values_and_signals.feature`):

1. **Given** a live value initialized with `"alice"` and an attached view, **When** a snapshot is retained before the producer updates the value to `"bob"`, **Then** the retained snapshot still reads `"alice"` while reading a fresh snapshot from both the producer and the view returns `"bob"`. *(Maps to `FR-001`, `FR-002`)*
2. **Given** a fixed live view created from `"wss://relay.example"`, **When** a snapshot is read from the fixed view and a reader checks closure and awaits a change, **Then** the snapshot reads `"wss://relay.example"`, the view reports closed, and awaiting a change immediately returns closed. *(Maps to `FR-001`, `FR-002`)*
3. **Given** a live value initialized with `"alice"` and a change cursor armed on an attached view, **When** the producer updates the value to `"bob"`, `"carol"`, and `"dave"` before the cursor reads, **Then** awaiting the cursor wakes once without polling and a fresh snapshot reads `"dave"`. *(Maps to `FR-002`, `FR-003`)*
4. **Given** a live value initialized with `"alice"` and two independent views attached to it, **When** the producer updates the value to `"bob"`, the first view consumes its wake and clones a third view, **Then** the second view still receives its own wake for `"bob"`, the third cloned view does not wake retroactively for `"bob"`, and a subsequent update to `"carol"` wakes all views. *(Maps to `FR-003`)*

---

### User Story 2 - Lazy, consistent derived values and reactive composition (Priority: P1)

A caller derives new live values from one or more upstream live views using `map`, `zip`, `all`, and `derived`. Derivations compute lazily on read, reuse cached results until inputs change, wake when any upstream input or dynamic list member changes, never mix old and new values from a shared source, and handle shared diamond graphs cleanly.

**Why this priority**: Reactive queries, account switching, and protocol-crate compositions (`follows -> mutes -> visible`, `current_pubkey -> follows -> posts`, followed groups) all depend on lazy, consistent derived `Live<T>` graphs.

**Independent Test**: Derive `map`, `zip`, `all`, `derived`, and diamond graphs; assert zero recomputations while unread, memoized reads, consistent follows-minus-mutes snapshots across an account switch, dynamic list and element wakes in `all()`, and diamond recomputation on shared producer updates.

**Acceptance Scenarios** (`crates/fava-live/tests/features/derived_values.feature`):

1. **Given** a numeric live value initialized with `1` and a `map` view that doubles it while counting computations, **When** the producer updates the value to `2`, `3`, and `4` while nobody reads the derived view, **Then** zero computations have run; **When** a snapshot is read twice, **Then** both snapshots return `8` with exactly `1` computation; **When** the producer updates to `5`, **Then** the derived view wakes and reading its snapshot returns `10` with `2` computations. *(Maps to `FR-004`, `FR-005`)*
2. **Given** an account live value initialized with `"alice"`, a `follows` view mapped from it, a `mutes` view mapped from it, and a `visible` view combining both via `zip` and `map` (follows minus mutes), **When** the account switches to `"bob"`, **Then** `visible` wakes and its fresh snapshot contains `"bob-friend"` and excludes muted entries, never mixing `"alice"` and `"bob"`. *(Maps to `FR-004`, `FR-005`)*
3. **Given** two numeric live values `alice` (`1`) and `carol` (`10`), a live list initially holding `[alice]`, and a collected `all()` view over that list, **When** `carol` is added to the list, **Then** the collected view wakes and reads `[1, 10]`; **When** `carol` updates to `11`, **Then** the collected view wakes again and reads `[1, 11]`. *(Maps to `FR-004`)*
4. **Given** two numeric live values `left` (`2`) and `right` (`3`) combined with `Live::derived`, and a multi-layer diamond derived from a shared numeric value initialized with `1`, **When** `left` updates to `10` and the shared diamond value updates to `2`, **Then** the `derived` view wakes and reads `13`, and the diamond view wakes and reflects the updated shared value consistently. *(Maps to `FR-004`, `FR-005`)*

---

### User Story 3 - Producer closure and drop-driven resource teardown (Priority: P1)

When the last producer handle drops or `close()` is called, attached views report closed, deliver any pre-close update once before returning `Closed`, keep reading the final snapshot, and immediately release source-attached `keep_alive` resources even while views remain held. Derived views retain their upstream inputs and `keep_alive` registrations until the last derived view is dropped, and close only once all their inputs have closed.

**Why this priority**: Subscriptions, relay demands, and protocol handles rely on `fava-live`'s drop retention and explicit closure semantics so background work stays alive while observed and tears down deterministically when dropped or closed.

**Independent Test**: Exercise dropping the last `Value` clone after an update, retaining a resource via `keep_alive` through a derived view chain until final drop, releasing a source `keep_alive` resource on explicit `Value::close()` while view clones remain alive, and closing inputs of a multi-input derived view one by one.

**Acceptance Scenarios** (`crates/fava-live/tests/features/lifetime_and_teardown.feature`):

1. **Given** a live value initialized with `"alice"` and an attached view, **When** the producer updates the value to `"bob"` and the last producer handle is dropped, **Then** the view reports closed, awaiting a change once succeeds for the pre-close update, its snapshot reads `"bob"`, and awaiting a change again returns closed. *(Maps to `FR-006`)*
2. **Given** a derived input view holding a tracked resource via `keep_alive` and a downstream `map` view derived from it, **When** the original input view is dropped, **Then** the tracked resource remains alive; **When** the downstream derived view is dropped, **Then** the tracked resource is released. *(Maps to `FR-006`)*
3. **Given** a source view holding a tracked resource via `keep_alive` and a clone of that view, **When** the producer updates the value to `"final"` and explicitly closes while both view clones remain held, **Then** the tracked resource is released immediately and both view clones still read `"final"`. *(Maps to `FR-006`)*
4. **Given** two open live values `left` (`1`) and `right` (`2`) combined with `zip`, **When** `left` closes while `right` stays open, **Then** the zipped view is still open and still wakes when `right` updates to `3`; **When** `right` also closes, **Then** the zipped view reports closed and awaiting a change returns closed. *(Maps to `FR-006`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (One uniform reactive value primitive for changing and plain values)**: Any changing state (`Value<T>` -> `Live<T>`) and any fixed plain value (`Live::fixed` / `From<T>`) MUST be observable through the same `Live<T>` view type without domain-specific coupling.
  - Verbatim quotes:
    > "this sounds like it's coupling a specific reactive value (account) inside a subscription -- how is that not just another reactive value like the result of a subscription? i.e. how is current_account() being reactive not exactly the same \"I can change\" value as \<kinds:[3], authors:[1]> --> both can change, both need its consumer to be able to react to it?"
    *(2026-09-04 12:25 UTC, `digdig` `893/transcript^568`, `docs/specs/live-values.md` L182–185)*
    > "(obviously there's nothing SPECIAL about the kind:3, all this functionality must be provided by the underlying primitives, the follow/unfollow stuff just inherits it for free)."
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`, `docs/specs/live-values.md` L42–43)*
    > "this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!"
    *(2026-11-03 19:19 UTC, `digdig` `49094/transcript^92`, `docs/specs/live-values.md` L392)*

- **FR-002 (Synchronous immutable `snapshot()` reads distinct from `.live()` observation)**: Reading the current value via `snapshot()` MUST return an immutable `Arc<T>` synchronously without consuming a change wake and without blocking or being mutated by later producer updates; `.live()` attaches an observable view following changes.
  - Verbatim quotes:
    > ".snapshot() vs .live() is pretty clear"
    *(2026-09-06 21:23 UTC, `digdig` `1165/transcript^209`, `docs/specs/live-values.md` L202)*
    > "ok, I guess that's good -- so.... now what?"
    *(2026-09-06 21:24 UTC, `digdig` `1165/transcript^211`, confirming "`snapshot()` reads once; `live()` follows changes")*

- **FR-003 (Changed-then-reread wake signals with no polling)**: State transitions MUST propagate via async wake signals (`changed().await` / `Changes`) with zero polling loops; wakes carry no value payload and instruct the reader to reread `snapshot()` fresh, coalescing multiple updates before a read into a single wake to the latest value, with independent cursors per view.
  - Verbatim quotes:
    > "* favour signals over cross-domain knowledge"
    *(2026-09-03 07:45 UTC, `digdig` `1284/transcript^1573`, `docs/specs/live-values.md` L137)*
    > "strict \"nothing should poll\", if something polls or would be better if it polls, 99% of the time there's a better design to be had"
    *(2026-09-03 08:03 UTC, `digdig` `1284/transcript^1909`, `docs/specs/live-values.md` L143–144)*
    > "that sounds good, /opsx:propose"
    *(2026-09-10 21:09 UTC, `digdig` `794/transcript^3611`, confirming "Signals only say 'changed'; values are read fresh")*

- **FR-004 (Derived views and reactive combinators)**: `Live<T>` MUST support composing derived live views (`map`, `zip`, `all`, `derived`) so transforming one live value, pairing two live views, collecting a dynamic list of live views, or combining arbitrary `Input`s produces another `Live<U>` that automatically reflects upstream changes and wakes when any active input changes.
  - Verbatim quotes:
    > "yeah, I think the output of a live query that gets fed into another reactive query needs more richness than just \"extra tag x\" -- more like a map/reduce style? for example kinds:[3], authors:[$currentPubkey] might come (and does come) with broken pubkeys like [ \"p\", \"_@f7z.io\" ] from broken clients"
    *(2026-08-12 15:52 UTC, `digdig` `17541/transcript^10872`, `docs/specs/live-values.md` L52–55)*
    > "lgtm. how would an app say \"show me all bookmarked events by all people who the people I follow have muted\" (so active pubkey -> follows -> muted -> bookmarked events)"
    *(2026-08-13 10:10 UTC, Codex `019ffa33-a831-78c3-8d4f-f49ae73ddbfd`, `docs/specs/live-values.md` L84–85)*

- **FR-005 (Lazy on-read evaluation, consistent shared-source reads, and bounded shared-diamond traversal)**: Derived views MUST compute lazily when read (doing no work while unread and reusing memoized results until an input moves), MUST never mix old and new snapshots from a shared upstream source within one read, and MUST deduplicate shared producer paths in diamond graphs so composed reactive queries do not multiply traversal work.
  - Verbatim quotes:
    > "I don't understand what you mean by  Derived values are computed on read, with signals meaning \"reread\"."
    > ...
    > "that sounds good, /opsx:propose"
    *(2026-09-10 21:02 & 21:09 UTC, `digdig` `794/transcript^3593`, `^3611`, `docs/specs/live-values.md` L259–276)*
    > "71792  fava-repl    299.7
    >
    > it's killing my ocmputer"
    *(2026-11-09 19:34 UTC, `digdig` `50739/transcript^4401`, `docs/specs/live-values.md` L400–402)*

- **FR-006 (Producer closure and drop-driven resource teardown via `keep_alive`)**: Explicit `Value::close()` or dropping the last `Value<T>` clone MUST close the producer so attached views report closed, deliver any in-flight pre-close wake once, preserve the final snapshot, and immediately release source-attached `keep_alive` registrations even while view clones stay held. Derived views MUST retain their inputs (and any resources those inputs retain via `keep_alive`) until the last derived view drops, and MUST report closed only once all their inputs have closed.
  - Verbatim quotes:
    > "ok"
    *(2026-09-06 21:24 UTC, `digdig` `1165/transcript^213`, confirming "dropping one subscription preserves dependencies the other still needs" and "dropping the last subscription handle releases its unshared work")*
    > "I think subscriptions need a close() to be explicit, so that a demand on a subscription can close at any point, even if the thing is still refed in memory"
    *(2026-10-28 12:54 UTC, `digdig` `48804/transcript^164`)*

### Key Entities

- **`Value<T>`**: Cloneable producer owning one current immutable `Arc<T>`, a monotonic revision, and open/closed state. Updates via `set()` (or `set_notify_later()`), closes via `close()` or dropping the last clone, and creates views via `live()`.
- **`Live<T>`**: Cloneable read view — either a source view attached to a `Value<T>` (or fixed closed view via `Live::fixed` / `From<T>`) or a derived view (`map`, `zip`, `all`, `derived`). Exposes `snapshot()`, `capture()`, `revision()`, `is_closed()`, `changed()`, `changes()`, `ptr_eq()`, and crate-author hook `keep_alive()`.
- **`Changes`**: Cloneable, type-erased, wake-only async cursor created by `Live::changes()`.
- **`Capture<T>`**: Coherent instant reading value (`value()` / `value_arc()`), `revision()`, and `is_closed()` together.
- **`Input`**: Type-erased dependency handle (`From<&Live<T>>` / `From<Live<T>>`) passed to `Live::derived`, keeping upstream views and their retained resources alive.
- **`Closed`**: Error returned by `Value::set()` and `changed().await` once no further update can arrive.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-live` or encoded in its BDD suite:

- **Waiting/stream combinators and convenience accessors (`wait_until`, `wait_true`, `stream`, `eosed()`/`relays()` sugar)**: Explicitly declined on 2026-09-15 (`1187/transcript^976`: `"no, we can keep the combinators thing out"`). Callers wait with `changed().await` and read `snapshot()`.
- **Live relay sets in scopes or requests**: Floated 2026-09-17 (`1193/transcript^101`), explicitly rejected and removed the same day (`1193/transcript^336`, `^360`: `"no live relays can be specified"`).
- **Signals carrying state payloads**: Agreed in old `fava` on 2026-09-01 (`1220/transcript^7418`) for per-relay auth; superseded on 2026-09-10 (`794/transcript^3611`) by wake-only signals plus fresh `snapshot()` reads.
- **Polling / sleep loops**: Explicitly banned on 2026-09-03 (`1284/transcript^1909`: `strict "nothing should poll"`).
- **Complete-snapshot event lists / `changes_since` diff APIs for observations**: Rejected on 2026-09-10 and 2026-10-22 (`01a14f98`); incremental event delivery belongs in `fava-observations`, not `fava-live`.
- **Non-closure FFI reduction DSL**: Accepted for NMP on 2026-08-12 (`17541/transcript^11161`, `^11195`) for Swift/Kotlin FFI; superseded in Rust-native `fava2`, where `fava-live` uses ordinary Rust closures.
- **Ambient reactive compiler runtime / Svelte-style implicit effect tracking**: Discussed 2026-09-15 (`1187/transcript^954-976`); kept out of `fava-live` so host frameworks own their own event loops.

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-live/src/` and are covered by unit tests (`crates/fava-live/src/lib.rs`, `crates/fava-live/src/derived.rs`), **not** by BDD, because they were designed by agents or remain unsettled with Pablo:

1. **Method & type naming (`snapshot()` vs no `get()`, plus `Value`, `Changes`, `Capture`, `Notification`, `Input`, `Closed`, `ptr_eq`, `set_notify_later`, `keep_alive`)**:
   - *Current code*: Synchronous reads use `snapshot() -> Arc<T>` (and `capture() -> Capture<T>`); there is no `get()` method. Only `.snapshot()` and `.live()` were chosen by Pablo (2026-09-06 `1165/transcript^209`); every other symbol name is agent-chosen (`docs/specs/live-values.md` A1, A6, A9).
2. **Deferred wake/drop via `Value::set_notify_later` and `Notification<T>` (`docs/specs/live-values.md` A9)**:
   - *Current code*: Installs a new value immediately while deferring waker dispatch and retired-payload drop until `Notification::notify()`, holds only a weak reference to the producer so a pending notification does not keep `Value` open, and returns `Err(value)` if already closed. Agent-designed lock-ordering mechanism for outer crate owners.
3. **Wake on equal-value `set` & spurious wakes on derived views (`docs/specs/live-values.md` A2)**:
   - *Current code*: `Value::set` wakes even when the replacement equals the prior value (no `PartialEq` bound), and derived views wake whenever any input wakes even if their computed output would not change. Agent choice.
4. **Pending-wake inheritance on `Changes::clone()` vs fresh `Live::changes()` / `Live::clone()` (`docs/specs/live-values.md` A13 & A15)**:
   - *Current code*: A fresh `live.changes()` or `live.clone()` starts caught up to the current value, while cloning an existing `Changes` preserves any unconsumed pending wake. Agent-chosen cursor detail.
5. **Reentrancy outside locks & close ordering (`crates/fava-live/src/lib.rs` unit tests)**:
   - *Current code*: Wakers, retired-payload destructors, and released `keep_alive` destructors run without holding internal locks so callbacks can reenter `snapshot()`/`live()`/`close()`, and readable closure plus registration release finish before `changed()` yields `Closed`. Agent-designed concurrency discipline.
6. **`Live::ptr_eq` handle identity (`docs/specs/live-values.md` A6)**:
   - *Current code*: Compares whether two `Live<T>` handles refer to the same producer or derivation node (`Arc::ptr_eq`), replacing an earlier agent-designed `Live::id` (2026-09-14 `794/transcript^14999`).
7. **Weak dynamic-descriptor retention in `Changes` (`docs/specs/live-values.md` A15)**:
   - *Current code*: `Changes` holds weak references to `all()`'s dynamic dependency descriptors with a private descriptor-drop wake so holding a `Changes` cursor after dropping a dynamic view does not keep the view's `keep_alive` owner alive, and descriptor cleanup stays silent while surviving branches remain open. Agent-designed memory/lifecycle detail.
8. **Open product questions**:
   - *`live-wait-for` pad item (`docs/specs/live-values.md` A12)*: An agent proposed adding a wait-for-predicate helper; conflicts with Pablo's 2026-09-15 rejection of combinators (`"no, we can keep the combinators thing out"`) and remains unapproved.
   - *Reactivity inference / `Live` ergonomics (`1187/transcript^960`, `^970`)*: Pablo questioned whether callers must name `Live` explicitly or whether reactivity could be inferred; left unsettled (`docs/specs/live-values.md` A10).
   - *`keep_alive` visibility*: Currently `#[doc(hidden)] pub fn keep_alive` (crate-author hook never named by Pablo); its drop-driven and close-driven lifecycle behavior is exercised by BDD, while the exact hook spelling remains an internal crate boundary detail.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-006`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-live/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented internal mechanics (`set_notify_later`, `ptr_eq`, lock-reentrancy internals), excluded combinators (`wait_until`/`stream`), or out-of-crate Nostr protocol responsibilities.
- **SC-003**: `fava-live` retains zero dependencies on Nostr protocol or storage crates (only `tokio` in `[dependencies]` and `cucumber` in `[dev-dependencies]`), with `Cargo.lock` and `src/` untouched.
- **SC-004**: `cargo test -p fava-live --test bdd`, `rustfmt --edition 2024 --check crates/fava-live/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-live --test bdd -- -D warnings` all pass cleanly.
