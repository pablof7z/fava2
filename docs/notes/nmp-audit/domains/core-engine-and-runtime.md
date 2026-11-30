[← Top](../README.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Core Engine & Runtime

**Verdict:** `fava2` replaces `nmp-engine` (21,659 LOC), `nmp-runtime` (8,748 LOC), and `nmp`'s 6-constructor closed facade with narrow single-owner crates (`fava-events`, `fava-event-store`, `fava-observations`, `fava-subscriptions`, `fava-publications`, `fava-relay`, `fava-scope`, `fava`, `fava-uniffi`) totaling ~3× less core code, zero central reducer thread, and RAII drop teardown. Actionable fixes land primarily in [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) and [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) (plus relay/router spillovers in [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) and [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md)).

- [Crates in This Domain](#crates-in-this-domain)
- [Actionable Plans](#actionable-plans)
- [Owner Decisions](#owner-decisions)
- [Permanently Rejected Patterns](#permanently-rejected-patterns)

## Crates in This Domain

| NMP Crate | `fava2` Counterpart(s) | Key Takeaways | Drill-Down |
|---|---|---|---|
| **`nmp-engine`** | `fava-events`, `fava-event-store`, `fava-observations`, `fava-subscriptions`, `fava-publications`, `fava-relay` | Restore 30 s `Send` reply timeout (`005`); make 20-attempt give-up terminal (`008`); hold `OK false` prefixes & monotonic `created_at` floor for owner calls. | [crates/nmp-engine.md](../crates/nmp-engine.md) |
| **`nmp-runtime`** | `fava`, `fava-events`, `fava-relay`, `fava-uniffi` | Break `OutboxRouter::Shared.fava` strong `Arc` cycle (`006`); make `deliver()` panic-safe (`008`); name OS worker threads & review `fava-uniffi` worker count (`009`); skip 100 ms sleep on `!has_demand` (`005`). | [crates/nmp-runtime.md](../crates/nmp-runtime.md) |
| **`nmp`** | `fava`, `fava-scope` | Add `publications()` enumeration & strip dead `Result<(), StoreFailure>` (`008`); unify post-construction state in `Arc<Inner>`, add missing re-exports / `#[must_use]` / doc fixes (`009`). | [crates/nmp.md](../crates/nmp.md) |

## Actionable Plans

| Plan | Items Originating Here |
|---|---|
| **[Plan 008 — Publications Terminal & Durability](../../../../specs/008-publications-terminal-and-durability/plan.md)** | 20-attempt give-up terminality (`fava-publications`); `publications()` enumeration (`fava-publications`, `fava`); remove dead `Result<(), StoreFailure>` across `stop`/`answer`/helpers (`fava-publications`, `fava`); panic-safe `Drop` guard on `deliver()` (`fava-publications`). |
| **[Plan 009 — `fava` Reactivity & Facade Hygiene](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)** | Move `subscriptions`/`publications`/`encryption_store` into `Arc<Inner>` (`fava`); public re-exports, `#[must_use]` on lazy queries, 2 doc fixes (`fava`); named OS worker threads & `fava-uniffi` worker review (`fava-events`, `fava-event-store`, `fava-uniffi`). |
| **[Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) & [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md)** | 30 s `Send` reply timeout & `!has_demand` 100 ms sleep fix (`005`); `OutboxRouter::Shared.fava` strong `Arc` cycle fix (`006`, paired with `Arc<Inner>` unification in `009`). |

## Owner Decisions

- **`OK false` prefix policy (`duplicate:`, `rate-limited:`, `error:`)** → [Decisions §B.2](../decisions.md#b-spec--policy-decisions)
- **Monotonic `created_at` floor for replaceable/addressable drafts** → [Decisions §B.4](../decisions.md#b-spec--policy-decisions)
- **NIP-42 AUTH wiring & denial-source notes (deferred)** → [Decisions §C](../decisions.md#c-deferred-future-notes)

## Permanently Rejected Patterns

- Monolithic `!Send` reducer + `Cmd`/`Effect` interpreter + mirrored-index consistency checker (`boundaries.md:89-91`).
- Explicit `shutdown()`, admission-stop drain gates, `catch_unwind` callback protection, per-op OS completion threads (`2716/transcript^6074`, `17736/transcript^40918`).
- Disk-fault recovery (`StalledWriteCensus`, `PersistenceFailed`), receipts/7-variant `RelayState`, durable semantic-op rebasing & startup `.materializers`, host-injectable `EngineClock`, global caps, in-engine account/signer registries, `DiagnosticsSnapshot` god-struct, dual sync/async APIs.
