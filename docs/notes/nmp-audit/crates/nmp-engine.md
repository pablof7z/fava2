[← Top](../README.md) | [← Core Engine & Runtime](../domains/core-engine-and-runtime.md)

# `nmp-engine` vs `fava2`

**Verdict:** `fava2` splits `nmp-engine` (21,659 prod LOC) into 6 narrow single-owner crates (7,456 prod LOC, ~3× smaller) with zero god-object reducer. Port **only** 2 verified bug fixes ([Plan 005](../../../../specs/005-relay-transport-reliability/plan.md), [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md)); hold 2 policy calls in [Decisions](../decisions.md).

- [Responsibility Map](#responsibility-map)
- [Verified Learnings](#verified-learnings)
- [Owner Decisions & Future Notes](#owner-decisions--future-notes)
- [Rejected / Superseded](#rejected--superseded)
- [Where `fava2` Wins](#where-fava2-wins)

## Responsibility Map

| Concern | `nmp-engine` | Prod LOC | `fava2` Counterpart(s) | Prod LOC |
|---|---|---:|---|---:|
| Reducer / mirrored-index checker | `core/{mod,cell,diagnostics,semantic_delivery}.rs` | 3,347 | Eliminated | 0 |
| Verification, replacement, deletion, expiry | `core/{query,write/publish_accept}.rs` + `nmp-store` | *(mixed)* | `fava-events` + `fava-event-store` | 1,127 |
| Reactive observations & diffs | `core/{observation,evidence,attribution*}.rs` | 1,640 | `fava-observations` | 1,253 |
| Subscriptions & staleness | `core/{query,wire_ownership,request_attempt,coordinate_coverage}.rs` | 4,064 | `fava-subscriptions` | 984 |
| Durable publish queue & retries | `core/write/*.rs`, `pending_writes.rs`, `stalled_write_census.rs`, `publish_queue/` | 6,966 | `fava-publications` (+ `fava-publications-store-json`) | 1,338 (+67) |
| Relay connections, REQ folding, `EVENT`/`OK`, AUTH | `core/auth_transport.rs` (+ external crates) | 1,661 | `fava-relay` | 2,754 |
| History sessions & NIP-77 | `core/history_lifecycle.rs`, `negentropy*` | 3,981 | `fava-feed` (outside core); NIP-77 unbuilt | *(sep.)* |
| **Total** | **`nmp-engine/src`** | **21,659** | **6 core crates** | **7,456** |

## Verified Learnings

| Finding | Live `fava2` Location | Bug & Minimal Fix | Plan |
|---|---|---|---|
| **Missing 30 s `Send` reply timeout** | `crates/fava-relay/src/relay.rs:412-417, 1019-1046, 1207-1220` | `Pending` stores no write timestamp and `Relay::run` has no reply timer; a silent connected relay hangs `SendHandle` forever. Required by `docs/specs/relays.md:1256-1263` (A15/A16); previously built at `c11cde96~1:crates/fava-relay/src/relay/sends.rs:58-137`. *A16 note:* `relay.rs:54-67` defines `SendProgress.attempts` as *connection* attempts — decide and record in A16 whether 30 s same-connection rewrites increment `attempts` so `fava-publications`'s 20-attempt give-up fires on a silent connected relay. | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) |
| **20-attempt give-up never terminal** | `crates/fava-publications/src/lib.rs:123-127, 164-169, 202-206, 571-580, 860-873, 1061-1075, 1201-1210`; `crates/publications-store/json/src/lib.rs:51-58` | `SendResult::GaveUp` never updates `answers` when `reply.await` resolves to `None`. `unanswered_relays()` stays non-empty, `is_terminal()` stays `false`, `<id>.json` leaks forever, restarts retry dead relays 20×, UI stays `"waiting"`, and `intended_relays` leaks the dead relay. Track `gave_up` so `is_terminal()` flips `true` while still allowing late factual `Accepted`/`Refused` overwrites (`docs/specs/publications.md:161, 968`, `2716/transcript^3157`; reconcile A12). | [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) |

## Owner Decisions & Future Notes

- **`OK false` prefix policy (`duplicate:`, `rate-limited:`, `error:`)** → [Decisions §B.2](../decisions.md#b-spec--policy-decisions). Reclassified from "bug" after verification caught mis-cited `9060/transcript^47`, agent-authored `17538/transcript^122`/`17546/transcript^8`, and May FYI `9149/transcript^7-8` ([Verification #1](../verification.md)). Current code matches `relays.md` A16/A21 and `publications.md` A9/A12.
- **Monotonic `created_at` floor for replaceable/addressable drafts** → [Decisions §B.4](../decisions.md#b-spec--policy-decisions). Same-second edits lose ~50% on `EventId` tie-break (`fava-event-model/src/lib.rs:119-122`); positive clock skew loses 100%. User floated `best-known + 1` in `17539/transcript^12930` (NOT `^13196`, which was agent-spoken; [Verification #17](../verification.md)); `docs/specs/protocols.md:1009-1012` (A5) withdrew the `fava-follows`-only stamp. Guard any `From<&Event>` floor on `source.pubkey == author` and replaceable/addressable finalized kind.
- **NIP-42 AUTH notes (deferred)** → [Decisions §C](../decisions.md#c-deferred-future-notes): same-second challenge nonce bump (`+1`, ≤ 600 s window), buffer early `OK` before write-completion, `CLOSED auth-required:` is AUTH demand not denial.
- **HTTP 401/403 handshake denial:** `fava-transport-websocket/src/connection.rs:276-278` flattens errors to `TransportError(String)`. Backoff caps at **5 min** (`CAP_MS = 5 * 60 * 1000` at `fava-relay/src/relay.rs:1089`, A4 — not 60 s; [Verification #3](../verification.md)).
- **Offline multi-edit of unsigned replaceable coordinate:** `fava-publications` keeps both records; retiring older unsigned drafts is optional (user rejected identical-ID dedup at `docs/specs/publications.md:738`).

## Rejected / Superseded

| Mechanism in `nmp-engine` | Why Rejected in `fava2` |
|---|---|
| Monolithic `!Send` `EngineCore` reducer & `assert_owner_consistency` | Split into single-owner crates (`docs/specs/boundaries.md:89-91`, `publications.md:235-238, 301-305`). |
| Disk-fault recovery (`StalledWriteCensus`, `PersistenceFailed`, `CoveragePoison`) | Cache/persistence faults are disposable (`docs/specs/publications.md:978-996`, `product.md:289-291`). |
| Receipts, 7-variant `RelayState`, `Sent`/`BackingOff`, `ReceiptReplayCursor` | Rejected (`1220/transcript^7766-7784`, `1284/transcript^2369`, `publications.md:177-230, 1025`). |
| Replaceable semantic-op / rebase engine (~2,300 LOC) | Killed as premature (`publications.md:1122-1148`, `subscriptions.md:392`, `boundaries.md:481`). |
| Global caps (`MAX_GLOBAL_ATTEMPTS = 32`, `DEADLINE_READ_BATCH = 1024`), re-verifying own sig | Rejected (`product.md:465-470`, `relays.md:63, 123, 275`, `events.md:593`, `publications.md:1167`). |
| `AcquisitionEvidence`, `Loading`/`Ready`/`Incomplete`, durable `CoverageInterval` | Rejected (`subscriptions.md:345`, `product.md:382, 449`); replaced by relay hooks + in-memory `Checks` LRU. |
| Deletion-triggered top-N backfill & enforced live `limit` window | Rejected (`docs/specs/observations.md:45, 105`). |
| `HistorySessions` in core engine | Moved out of core into `fava-feed` (`docs/specs/subscriptions.md:400-405`). |
| Sentinel zero-signatures & NMP vocabulary (`Atom`/`Lane`/`Generation`/`Evidence`/`Receipt`) | Replaced by `Event.sig: Option<Signature>` and plain Nostr terms (`product.md:308, 382`). |

## Where `fava2` Wins

- **Zero god-object:** 6 crates (7,456 LOC) replace 21,659 LOC in `nmp-engine` plus external router/runtime/transport glue.
- **One `Arc<Event>` path + weak interning:** `fava-events/src/lib.rs:36-74` interns events once; `verify.rs:15-33` skips local sig checks and fast-paths verified repeats; `stop()` restores prior versions in ~45 lines without a displaced stash.
- **Incremental observations:** `fava-observations` stores `EventId`s behind an inverted index and emits `ObservationChange` deltas directly without full-recompute fallbacks.
- **Causal `EOSE`/`CLOSED` ordering:** `fava-events::EventInput::settled` (`fava-relay/src/relay.rs:1467-1475`) orders `EOSE`/`CLOSED` strictly after preceding `EVENT`s without merging crates.
- **Pluggable persistence:** 2-method `PublicationStore` + 6-method `StoreBackend` vs hardcoded multi-table `redb` transactions.
