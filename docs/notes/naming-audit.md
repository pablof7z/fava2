# Naming and simplification audit

> **Keeping this document current.** It must show what is still open, not what was once proposed.
> An item is settled when it has been done or decided against. Open items stay at the top of the
> document. A settled item moves to the end as a single checkmark line saying which of the two
> happened, and its details move to their own file, `docs/notes/naming-audit-<slug>.md`, linked
> from that line.

2026-10-01. Source revision: `0ab7cce`. **Recommendations, not an approved design or an
implementation plan.**

The user objected to `Core` because it "can mean a million things", then asked for bad and generic
names throughout the codebase and recommendations that include simplifying or removing code.
The exact requests and their sources are in [Product](../specs/product.md); the request is also
recorded in the [ledger](../EXPLICIT_REQUIREMENTS.md).

The aim is to make purpose and ownership visible from the present code. A clearer name can solve
an ambiguous name; an unnecessary wrapper, duplicate path or mixed responsibility needs more than
a rename. This audit recommends both where the source supports them. It changes documentation
only. Observable behavior, APIs, persistence and production code are unchanged.

## Scope and baseline

The review covers first-party library source, tests, fixtures, example apps and repository tooling.
Tracked manifests, build definitions and owner documents establish the package map and boundaries.
Vendored dependencies and generated build outputs are outside the naming review.

| Measure at `0ab7cce` | Result |
|---|---:|
| Tracked files | 554 |
| Rust files / physical lines, including tests and examples | 106 / 52,482 |
| Workspace packages / library crates | 31 / 21 |
| TOML files / files named `Cargo.toml` | 35 / 33 |
| Direct third-party workspace dependencies | 14 |
| Internal normal-dependency edges / cycles | 56 / 0 |
| Test annotations | 613 |

These are static counts, not a coverage percentage or proof of working behavior. Build, test and
lint health were not measured in this audit. Flakiness, runtime performance, unused external API
usage and dependency currency were not measured. [Testing](../testing.md) specifies Bazel as the
gate runner; later implementation slices should use the affected Bazel targets and documented
format and Clippy checks.

## Coverage

| Review area | Owned source and callers | Status |
|---|---|---|
| Subscription selection and observation | `fava-subscriptions`: `lib`, `level`, `reader`, `held`, `request`, `results`; callers and owner specs | Every production Rust body read; selected relevant test bodies |
| Event, account, publication and live owners | `fava-publications`, `fava-accounts`, `fava-signer-local`, `fava-events`, `fava-event-model`, `fava-event-store`, `fava-event-store-sqlite`, `fava-live`, `fava-follows`, `fava-simple-groups` | Every production Rust body read |
| Composition, routing and relay activity | `fava`, `fava-scope`, `fava-routing`, `fava-router-{app,outbox,hints,fallback}`, `fava-relay`, `fava-relay-pools`, `fava-transport-websocket` | Every production Rust body read |
| Examples, fixtures and tooling | All seven E2E apps; `e2e-repl`, `e2e-support`, `event-samples`; ordinary-relay fixture workspace; shell/Python/Bazel/Starlark tooling | Every production Rust body, Python/shell fixture body and ten scenario scripts read; root build/module and both relay BUILD files read |

Every first-party non-test Rust body across all 21 library crates, `e2e-repl`, `event-samples`,
`nip01_wire.rs` and seven app entrypoints was read by at least one pass. All Python/shell fixture
bodies, ten scenario scripts, root build/module files, both relay BUILD files and the Symbol
Gate/.wtg configs were read by the completion pass. Independent review used searches
and spot reads of those bodies. Thirty-seven per-crate/example Cargo/BUILD files received name
inventory only; READMEs were searched, not read in full. Lockfiles, vendored code and the full
relay fixture patches were outside body-review scope.

Test declarations and callers were searched throughout the repository. Selected subscription
fixtures, queue, selection, release, relay-result and stream tests received body review, including
`results_never_read_the_reported_view`; one app's Cargo/Bazel runner pair was diffed. Other test
bodies were not reviewed. Manual users of the runners/scripts/endpoint proposed for removal
below remain unknown; repository reference searches do not prove nobody runs them by hand.

## Recommendations

The strongest gains remove representations or branches that do no useful work. Renames follow
where they expose the actual subject. A broad word alone is not a finding; a longer generic name
such as `Engine` or `Services` does not resolve `Core`'s problem.

### Remove or consolidate

All entries below propose preserving observable behavior. Confidence means confidence in the
source evidence, not successful execution of a future change. Links and line numbers refer to
`0ab7cce`; implementation must recheck current callers.

| Priority | Evidence and actual responsibility | Proposed first change and benefit | Risk / confidence | Future verification |
|---|---|---|---|---|
| 1 | [LevelIndex.merged](../../crates/fava-subscriptions/src/level.rs#L205), lines 205/231/434/481: four uses, no read. `apply`'s `changed.len()` return at 412 is discarded by its only caller (`lib.rs:651`). | Delete the unused retained map and return member. Removes a representation, per-record writes and an unused result. | Low / high | Subscription `tests`, `stream`, `doc`; selection oracle and incremental-work checks |
| 2 | [CoreState.synced_relays/reported](../../crates/fava-subscriptions/src/lib.rs#L398): both are assigned the same `current` at 781/783; no independent production mutation. | Keep one `reported_relays` map. Rewrite/remove the test that hand-corrupts one copy. Keep distinct `synced_routing_pending`. | Low / high | Subscription relay result/delivery and unchanged-read scenarios |
| 3 | [MetadataEdit](../../crates/fava-simple-groups/src/lib.rs#L692) duplicates all 12 fields/types/derives of `SimpleGroupMetadata` at 372. | `edit_metadata` takes `SimpleGroupMetadata`; delete the duplicate public type. Update package tests, app, README and Protocols spec. | Low / high | Simple-groups `tests`, `doc`, example app checks |
| 4 | [main_auth](../../crates/fava-relay/src/relay/auth.rs#L237), lines 237–268: `Auth` is translated into integer states 0–3 before dispatch. | Match the existing enum directly. Deletes a second encoding of authentication state. | Low / high | Relay `tests`, including AUTH decline/reconnect outcomes |
| 5 | [scope](../../crates/fava-simple-groups/src/lib.rs#L755) plus inline copies at 272/314. `ResolvedScope::apply` normalizes the omitted routing flag equivalently. | One `host_scope` helper, used by all three paths. Removes duplicated scope policy and explains which scope. | Low / high | Simple-groups `tests`, `doc`; scoped-read scenarios |
| 6 | [Group constants and kind literals](../../crates/fava-simple-groups/src/lib.rs#L24), literals at 232/578–680; [construction kinds](../../crates/fava-publications/src/construction.rs); app-local `SAVED_GROUPS` | Use pinned nostr's `Kind::Group*`, `SimpleGroups`, `Comment`, `Repost`, `GenericRepost`. Delete redundant constants/literals; retain `GROUP_PINS` (39005) and `GROUP_EDIT_PINS` (9010), which nostr lacks. | Low / high | Simple-groups/Publications `tests`, `doc`; reactive-feed and simple-groups apps |
| 7 | [RoutedPublicationDescription](../../crates/fava-publications/src/lib.rs#L136) copies four fields from the retained event; only `install_route` at 1038 consumes `routed_description`. | Delete the description type/method; read the event fields directly. Preserve the existing `routing && !stopped` condition. Update Publications A23. | Low–medium / high | Publications `tests`, `owner_transition_tests`, `doc`; pinned-body routing scenario |
| 8 | [ReaderQueue.eager_view](../../crates/fava-subscriptions/src/reader.rs#L119): production constructs only `eager()`; four unit tests use the alternate default mode. | Keep the production batch model; remove lazy pop/drain branches and mode flag. Adapt tests to exercise real batching. | Medium / high on unused mode | Subscription `tests`, `stream`; unread coalescing, ephemeral events, removals and stalled-reader shrinking |
| 9 | [AppliedRequest](../../crates/fava-subscriptions/src/request.rs#L97), [SubscriptionReader](../../crates/fava-subscriptions/src/lib.rs#L1068), [ClockOwner](../../crates/fava-subscriptions/src/level.rs#L60) | Replace wrappers with `applied_filters: Vec<Filter>`, `reader_id: Option<usize>`, and a direct private `ExpiryClock` implementation for `C: Clock`. Preserve reader registration/drop and object-safe clock storage. | Low / high | Subscription `tests`, `stream`, `doc`; sharing, live-filter and expiry scenarios |
| 10 | [Events::watch/watch_with_options](../../crates/fava-events/src/lib.rs#L640): one delegates to the other with defaults. | One `watch(filters, options)` door. Callers, including `event-samples/src/lib.rs:486`, supply defaults explicitly; no compatibility alias. | Low / high | Events `tests`, `watch`, `doc`; affected owner and example callers |
| 11 | [Relay.inner/shared](../../crates/fava-relay/src/relay.rs#L306), [routing Work](../../crates/fava-routing/src/lib.rs#L242), [hints References](../../crates/fava-router-hints/src/lib.rs#L22), [websocket Command](../../crates/fava-transport-websocket/src/lib.rs#L17), [Update::setting](../../crates/fava-scope/src/lib.rs#L42), [Condition](../../crates/fava-publications/src/lib.rs#L331) | Relay field `shared`; `Arc<[Box<dyn RouterWork>]>`; plain hints map; `WriteRequest { frame, completion }`; fold the single-caller helper into `normalized`; `closed: Mutex<bool>`. Preserve lifecycle/locking. Each is independently useful. | Low / high | Affected owner `tests`/`doc`; routing retention, transport completion and closure outcomes |
| 12 | [AcceptError](../../crates/fava-events/src/lib.rs#L32) repeats `VerifyEventError`; three consumers translate/match the same invalid-ID/signature facts. | `AcceptError::Invalid(VerifyEventError)`; delete the duplicate variants/translation. Preserve existing conflicting-copy handling and relay forged counts. | Low–medium / high | Events ingestion, Relay tests, Publications acceptance, Fava tests |
| 13 | Duplicate app `fixture_url` and `answer_name`, explorer `fail`, [CommandError::from_error](../../examples/crates/e2e-repl/src/output.rs#L234) taking `&impl Debug` | Shared helpers in `e2e-repl`; `from_debug` takes the error by value and removes forwarding `fail`. | Low / high | REPL `tests`; relevant E2E app targets |
| 14 | [relay_inspection.py](../../examples/crates/e2e-support/live/relay_inspection.py): importers use only WebSocket/error; `sign_auth` ×3 and `challenge` ×2 | Delete unused inspection code; rename file `ws_client.py`, `InspectionError → WebSocketError`; consolidate auth/challenge helpers there. | Low / high on helper usage | `e2e-support:{auth-profiles,ordinary-checks}` and fixture lifetime checks |
| 15 | [encode_store_state](../../crates/fava-publications/src/store.rs#L215), lines 215–255: mapped closure cannot fail | Drop intermediate `Ok(..)` and `collect::<Result<..>>`. Deletes fictitious failure handling while preserving serialization errors. | Low / high | Publications `file_store_tests`, `doc` |
| 16 | Each of seven apps has Cargo `tests/e2e.rs` and [tests/bazel_e2e.rs](../../examples/e2e/replaceable-update/tests/bazel_e2e.rs); account adds an accounts runner pair. Runner difference is fixture path resolution; Bazel is the sole gate. | Pilot one app, then remove duplicate Cargo runners and their `[[test]]` entries. **Keep `autotests = false` and Bazel runner filenames**: Bazel supplies compile-time variables Cargo lacks. | Low / high; manual Cargo users unknown | Affected app Bazel targets, then all seven app targets |
| 17 | [run-supervised.py](../../examples/crates/e2e-support/live/run-supervised.py#L586) copies process labels into nine `required` lists; `groups[label]` repeats `processes[label].pid` at 88; unused `relay_binary` parameter at 225. | Let `monitor_app` use `self.processes`; delete duplicated groups/required collections and unused parameter. Update supervisor-lifetime membership check. Confirm each profile's spawned set before deleting its required list. | Low on groups, medium on required / high on duplicate storage | `e2e-support:ordinary-checks`; all profile app launches |
| 18 | `verify-nip11-profile.py`, `verify-mutable-nip11-profile.py`, `run-e2e.sh` referenced only by BUILD data; `check-local-relay.sh` has no current caller. | Remove each obsolete script and BUILD references in separate bounded changes. With the local check removed, recheck non-zero-port callers before removing `run-local-relay.sh` port validation. | Low / medium-high; hand runs unknown | Relevant fixture/scenario Bazel checks; recheck direct script users |
| 19 | [FAVA_E2E_FAILURE_INDEXER_URL](../../examples/crates/e2e-support/live/run-supervised.py#L591) is set and never read; only README names explorer as a 503 endpoint user, while explorer reads other URLs. | Delete unused 503 endpoint, `run-failure-endpoint.py`, variable, supervisor test branch and obsolete README paragraph together. Keep refusal and post-handshake-close fixtures serving required failures. | Low–medium / medium-high; hand-run explorer use unknown | `e2e-support:ordinary-checks` and routing-explorer app |
| 20 | Three fixture servers duplicate WebSocket upgrade parsing/accept key; GUID occurs in four files. Frame readers differ in masking, PING and return types. | Share only upgrade parse, accept key and frame header after row 14. Retain distinct frame readers; one protocol utility without merging different behavior. | Low / medium | AUTH/post-handshake/publication fixtures and lifetime checks |
| 21 | [check_quotes.py](provenance/check_quotes.py#L11) and [fix_trims.py](provenance/fix_trims.py#L6) duplicate `norm` and `STAMP`. | One local provenance module for those definitions; verify remaining loader duplication before moving it. | Low / high on these definitions | Existing quote-check workflow and transcript parsing samples |
| 22 | [TagValue for Tag](../../crates/fava-publications/src/construction.rs#L141) cannot fail, while fourteen call sites propagate `tag_value` errors. | Use nostr's infallible `builder.tag(..)` after checking each argument type; retain fallible `tag_value` for app-provided typed values. Can accompany row 15. | Low / medium until per-call type confirmation | Publications `tests`, `doc`; event-builder tag behavior |
| 23 | [wire::decode](../../crates/fava-relay/src/wire.rs) repeats one parse pattern six times. | One local `field::<T>(index, what)` helper; preserve parse error text and variant meanings. Low priority. | Low / medium | Relay `tests`, wire codec cases |
| 24 | [GroupSet](../../examples/e2e/reactive-feed/src/main.rs#L20) and group/saved/wanted conversion helpers mirror `SimpleGroup { id, relay }` as tuples. | Compare `BTreeSet<SimpleGroup>` directly; construct IDs at saved-row boundary. Fold into group-kind slice. | Low / medium | Reactive-feed app scenarios |
| 25 | [e2e-support/Cargo.toml](../../examples/crates/e2e-support/Cargo.toml) alone in workspace repeats literal dependency pins and edition. | Inherit workspace declarations; remove duplicate dependency/version policy. | Low / medium | `e2e-support` wire/helper and fixture targets |

### Names that reveal the subject

Public renames require callers,
re-exports, README samples and owning specs to change together; existing names are not protected
by compatibility concerns. These are recommendations, not user-approved vocabulary.

| Current name and source | Actual subject | Candidate replacement / scope |
|---|---|---|
| [Core, cores, core()](../../crates/fava-subscriptions/src/lib.rs#L443) | One observation shared by equivalent subscriptions | `SharedSubscription`, `shared_subscriptions`, `shared()`; internal |
| [CoreState](../../crates/fava-subscriptions/src/lib.rs#L398) | Mutable data of that shared observation, not of each public Subscription handle | `SharedSubscriptionState` |
| [Holder, holders](../../crates/fava-subscriptions/src/lib.rs#L464) | Retention of a shared subscription | `SubscriptionHold`, `holds` |
| [store](../../crates/fava-subscriptions/src/lib.rs#L446) | An `Events` owner, not `EventStore` | `events`; internal field |
| [Held, held.rs](../../crates/fava-subscriptions/src/held.rs) | Retained routed relay work | `RelayWork`, `relay_work.rs`, `held → relay_work`, `run_network → maintain_relay_work` |
| [Network](../../crates/fava-subscriptions/src/lib.rs#L53) | RelayPool plus optional Routing used to obtain relay work | Optional `RelayAccess`, `relay_access`; keep pair struct |
| [LevelIndex, level, level.rs, shown](../../crates/fava-subscriptions/src/level.rs#L205) | Index maintaining current matching records | `MatchIndex`, `match_index`, `match_index.rs`, `matches`. Keep "one event level" as the spec concept. |
| [PublicationLevel, PublicationOwner, LevelClock](../../crates/fava-subscriptions/src/level.rs#L21) | Publication records, retained-publication adapter and expiry clock | `PublicationRecords`, `RetainedPublications`, `ExpiryClock` |
| [caller_watch, support_watch](../../crates/fava-subscriptions/src/lib.rs#L413) | Accepted request candidates and publication-support records | `request_watch`, `publication_support_watch`; `support_filters → publication_support_filters`; rename matching parameters |
| [run_watch, watch_changes, notify_watch_change](../../crates/fava-subscriptions/src/lib.rs#L1195) | Maintain and invalidate current subscription results | `maintain_results`, `results_changed`, `notify_results_changed` |
| [Item, Results](../../crates/fava-subscriptions/src/results.rs) | Initial matching records/changes; subscription snapshot | `SubscriptionItem`, `SubscriptionResults`; public re-exports also change |
| [include_history](../../crates/fava-events/src/lib.rs#L75) in Events/Subscriptions options | Whether this read uses cache, also affecting saving | `cache`; public fields. Keep distinct `relay_work`. |
| [Runtime, State](../../crates/fava-accounts/src/lib.rs#L383) | Signing-worker coordination; known account records | `SigningScheduler`, `KnownAccounts`; internal |
| [SigningControl, Cancellation](../../crates/fava-accounts/src/lib.rs#L229) | Shared signing job; cancellation on last guard drop | `SigningJob`, `CancelOnDrop`; internal |
| [Stream, emit](../../crates/fava-events/src/lib.rs#L439) | Delivery classification/action for accepted events | `Delivery`, `deliver`; internal |
| [Watch::live](../../crates/fava-events/src/lib.rs#L364) | A revision change signal, not event results | `change_signal()`; public |
| [retain_registration](../../crates/fava-live/src/lib.rs#L613) | Keep a guard alive with the view; guards include cancellation | `keep_alive(guard)`; public hidden method |
| [Level<T>, level()](../../crates/fava-live/src/lib.rs#L351) | Current value with revision and closed status | `LiveSnapshot<T>`, `snapshot_with_revision()`; public; update five external callers and doc wording |
| [Value::replace](../../crates/fava-live/src/lib.rs#L274) | Install value immediately, defer notification until caller releases its lock | `set_notify_later`; public. `stage` would falsely imply installation is deferred. |
| [SqliteEventStore::create](../../crates/fava-event-store-sqlite/src/lib.rs#L131) | Open or create the database | `open`; public, eleven caller sites |
| [source_id, source_ids](../../crates/fava-event-store-sqlite/src/lib.rs#L266) | Intern a source, look up existing source IDs | `intern_source`, `lookup_source_ids`; internal |
| [low, high](../../crates/fava-event-store-sqlite/src/lib.rs#L1021) | Newest and oldest stored ranks; `low` comes from `until` | `newest_rank`, `oldest_rank`; internal |
| [Wire* store types](../../crates/fava-publications/src/store.rs#L179) | Encoded publication storage records, not relay frames | `Stored*`; internal codec types |
| [Subscription](../../crates/fava-relay/src/relay.rs#L170), [Reader](../../crates/fava-relay/src/relay.rs#L180) | Logical relay subscription; open wire REQ | `RelaySubscription`, `OpenReq`; `readers → reqs`, `holds → subscriptions`; internal |
| [republish_all, flush](../../crates/fava-relay/src/relay/sharing.rs#L285), [ready](../../crates/fava-relay/src/relay/connection.rs#L46) | Refresh REQ states, write queued REQs, handle connection success | `refresh_req_states`, `write_pending_reqs`, `on_connected` |
| [attempt, sessions, AuthenticationChallenge.attempt](../../crates/fava-relay/src/relay/connection.rs#L46) | Incarnation number assigned on successful connection, not an attempted connection | `connection_number`; internal and public AUTH field |
| [context.rs](../../crates/fava-relay/src/context.rs) | AUTH API plus NIP-11 relay document types | AUTH types to `authentication.rs`; document types beside `relay/document.rs`; existing public re-exports preserved |
| [refresh_epoch](../../crates/fava-routing/src/lib.rs#L248) | Refresh identity | `refresh_number`; internal |
| [Lists::routes](../../crates/fava-router-outbox/src/lib.rs#L687), [CAPACITY, changes](../../crates/fava-router-outbox/src/lib.rs#L24) | A relay-list value, list cache bound and revision | `relay_list`, `RELAY_LIST_CAPACITY`, `lists_revision`; delete stale step-number comments |
| [relay_sources](../../crates/fava/src/lib.rs#L368) | Sources admitted under resolved scope | `admitted_sources`; internal |
| [ReferenceError](../../crates/fava-simple-groups/src/lib.rs) | Decode a simple-group reference | `SimpleGroupReferenceError`; public |
| [Any<C>, line::Command](../../examples/crates/e2e-repl/src/run.rs#L258) | REPL command union; parsed input line | `ReplCommand<C>`, `ParsedLine`; internal |
| [Follows](../../examples/e2e/replaceable-update/src/main.rs#L88), [Desk](../../examples/e2e/relay-auth/src/main.rs#L92) | Follow edits; pending authentication prompts | `FollowEdits`, `PendingPrompts`; app-private |
| [FAVA_E2E_FAILURE_URL](../../examples/crates/e2e-support/live/run-supervised.py#L637), [verify_bin](../../examples/crates/e2e-support/live/nip42_relay.py#L450) | Post-handshake closing fixture URL; wire/signing/key binary | `FAVA_E2E_POST_HANDSHAKE_CLOSE_URL` without alias; `wire_bin` |
| [Auth fixture modes](../../examples/crates/e2e-support/live/run-supervised.py#L572) | Profile-to-mode mapping uses different names for the same outcome | `reject-error`, `reject-restricted`, `audit-no-auth` used consistently in profile/mode/env names; restricted currently uses `auth-refuse`, `accept-refuse`, `RESTRICTED` |

## Deliberately retained and rejected changes

Keep names that already expose a stable domain concept: `Fava`, `FavaHandle`, `Scope`,
`ResolvedScope`, `Sources`, `Update`, `Routing`, `Router`, `RouterWork`, `RouteRequest`,
`Relay`, `RelayPool`, `Req`, `EOSE`, `WebSocketTransport`, `Accounts`, `Signer`, `LocalSigner`,
`Publications`, `PublicationId`, `EventRecord`, `VerifiedEvent`, `Source`, `EventStore`, `Clock`,
`LiveFilter`, `Request`, `Value`, `Live`, `Input`, `follow_lists`, `SimpleGroupState` and the
protocol builders. Crate names generally state their owner clearly; a repo-wide crate rename
is not supported by this review.

- Do not replace `Owner`, `Inner`, `Shared` or `State` mechanically with `Engine`, `Services`,
  `Entry` or `Key`. Many are the sole private body of a clear public handle. Accounts ownership
  wrappers also support weak references and last-clone shutdown; flattening them was not proved
  equivalent.
- Keep distinct `eligible` and `visible` stages, `held_authors` versus `wanted_authors`,
  stop versus release, `ReaderGuard` and mapped-value contribution counts. They have different
  responsibilities; fewer names here would hide the distinctions. `CoreState.shown` is a mirror,
  not independently authoritative; deleting it is lower value than the write-only map.
- Keep `Network`'s RelayPool/optional Routing pair: replacing it with two independent optional
  fields permits routing without a pool and loses a meaningful relationship. Rename optionally.
- Reject new `Change::Updated` or `AcceptError::ConflictingCopy` variants as mechanical naming
  changes: they change consumer cases and existing relay/publication behavior.
- Reject SQLite table/schema renaming as a naming slice. Private SQL `rank` matches its column
  names; generic encoding renames add little clarity.
- Keep `relay_work`; replacing it with `relays` beside `on_relays` makes operation options less
  clear. Do not substitute `&ResolvedScope` without reconciling derived fields and dependencies.
- Do not make `advance_signing`/`advance_event_acceptance` private merely because automated
  progression exists. The public manual hooks are used and designed as library surface.
- Do not replace Accounts' std-thread shutdown coordination with Tokio `TaskTracker` without
  a concurrency design. It adds a dependency and changes blocking lifetime behavior.
- Keep `Scope::merge`: composing two partial scopes differs from applying scope to a resolved
  handle. Keep signing APIs pending the already-open question in Accounts.
- Keep `follows`, `join_request`, `leave_request`, `/event follow`, `Demand`, `REQ_DEBOUNCE`,
  `Conn`, `Auth`, `Id`, `parse_sub`, `Decline` and `PublishError` where their present contexts are
  clear. A prior name ruling is evidence; the reason to retain them is their meaning and lack of
  a clearer proposed replacement, not their mere presence in the specs.
- Reject splitting SQLite `save_event` solely because it is long: the split removes no concept.
  A local helper for its four repeated row-ID lookups is worth considering separately.
- Reject changing vendored relay patches for one readiness-prefix spelling, splitting Launcher
  profiles without deletion, or adding clap to event-samples solely to reshape argument parsing.

## Config files

[Symbol Gate policy](../../.symbol-gate/policy.toml) stays: its 21 roots match the current library
workspace, and the tool exists at `../symbol-gate`. The 2026-09-06 installation request remains in
the ledger; it follows the earlier rejection of falsifier tooling. Directory history shows deleted
crate roots were removed. Whether the tool has been run or names have been signed is unknown.
[.wtg.json](../../.wtg.json) is disabled, has no repository reference and its tool was not found.
The audit makes no deletion recommendation for that config.

## Structural questions, kept separate from renames

1. **Event reduction ownership.** [Boundaries A9](../specs/boundaries.md) already records whether
   subscriptions should own reduction over accepted events and retained publications. Different
   ordering representations (`Version`, `EventRank`, SQLite `rank`) may share policy, but their
   in-memory and persisted representations differ. A shared ordering primitive is a hypothesis,
   not justification for a new owner or an admission change.
2. **Publication observation.** [Subscriptions A17](../specs/subscriptions.md) and
   [Publications](../specs/publications.md) describe retained-event input. `PublicationOwner`
   reconstructs events from retained publications, and `PublicationsSnapshot`/`PublicationStoreState`
   duplicate map/revision structure. A maintained Publications event view could remove repeated
   conversion and simplify observation. Measure/update semantics before choosing a snapshot or
   `Live` contract. Sending placeholder signatures through verified `Events::accept` changes
   admission semantics and is not a naming simplification.
3. **Retention/testing seams.** Driving publication-race tests through real Publications might
   remove `PublicationEvents`; test use alone neither proves necessity nor proves deletion safe.
   Weak background references might remove `Holder`/registry bookkeeping, but release timing and
   sharing must be demonstrated first. Removing `Clock: Clone` could remove `LevelClock`; this
   crosses the shared clock API and is not needed to remove `ClockOwner`.
4. **Snapshot/public API vocabulary.** `AccountsRevision` travels with detached snapshots;
   `Live::revision` belongs to the live reader. Current counters matching is insufficient proof
   that one can go. `Req::forged()` exposes a relay-wide fact on a REQ handle; moving it is an API decision.
   `Sent::message()` could simplify several caller matches, but adds library surface.
5. **Numbered REPL handles.** Counter increment/insert/return repeats eight times across Session
   and apps. A small `Numbered<T>` in existing `e2e-repl` could replace these copies. Preserve the
   shared account-watch/followed-event counter and output key `watch` required by E2E apps A17.
6. **Mounted command sets.** Seven apps declare command enums and forwarding matches. A shared
   command set flattened through clap might remove them; feasibility is untested. Preserve each
   app's visible commands rather than adding a framework to hide the duplication.
7. **Event-samples composition.** The tool builds Events/RelayPool/Relay directly and depends on
   seven Fava crates. Whether an ordinary Fava subscription exposes its printed per-relay outcomes
   remains unproved; demonstrate that before consolidating onto the facade.
8. **SQLite page queries.** Seven hand-copied queries differ in range clauses. A shared query
   table could remove repeated SQL; conformance and benchmark evidence must establish equivalent
   results and query-plan performance before changing this code.

## First three coherent slices

1. **Remove unused subscription representations.** Delete `merged`, its writes, the unused
   `changed.len()` return, and one duplicate relay-report map. One behavior remains, with fewer
   retained copies. Run `//crates/fava-subscriptions:{tests,stream,doc}` using `tools/bazelw`.
2. **Rename the shared subscription and relay work together.** Update `Core`/its collection and
   accessor, accepted-event `store`, `Held`/its module/task, result/support vocabulary and affected
   spec wording together. No ownership or selection algorithm changes.
   Run subscription/Fava/outbox targets and affected doctests.
3. **Remove duplicate simple-group shapes/policy.** Use `SimpleGroupMetadata` directly, one
   `host_scope`, and nostr's `Kind::Group*`/`SimpleGroups` variants, keeping only the two missing
   pin kinds locally. Update protocol spec and apps together.
   Run `//crates/fava-simple-groups:{tests,doc}` and the simple-groups/reactive-feed app targets.

These are independent useful states, not one giant refactor. Queue-mode deletion and the small
relay enum/accessor/module slice follow separately. Before implementing any slice, recheck current
callers and record changed design in its owning spec. Run the affected format/Clippy targets from
[Testing](../testing.md); no compatibility aliases, automatic name bans or new framework are needed.
