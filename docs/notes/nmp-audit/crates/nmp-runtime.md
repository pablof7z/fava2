[← Top](../README.md) | [← Core Engine & Runtime](../domains/core-engine-and-runtime.md)

# `nmp-runtime` vs `fava2`

**Verdict:** `fava2` eliminates all 8,748 LOC of `nmp-runtime` reducer/effect-interpreter glue via decentralized async owners and RAII drops. Port 4 surgical fixes ([Plan 005](../../../../specs/005-relay-transport-reliability/plan.md), [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md), [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md), [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)); keep shutdown, `catch_unwind`, and injected clocks deleted.

- [Side-by-Side Architecture](#side-by-side-architecture)
- [Verified Learnings](#verified-learnings)
- [Watch Items (Deferred)](#watch-items-deferred)
- [Rejected / Superseded](#rejected--superseded)
- [Where `fava2` Wins](#where-fava2-wins)

## Side-by-Side Architecture

| Dimension | `nmp-runtime` (8,748 LOC) | `fava2` (`fava`, `fava-events`, `fava-relay`, `fava-uniffi`) |
|---|---|---|
| **Topology** | 2 OS threads (`nmp-engine`, `nmp-engine-pool-bridge`) + 2-worker Tokio runtime + pool mio threads + transient sign-event/shutdown threads | 2 OS threads (`fava-events`, `fava-event-store`) + caller's Tokio runtime (or `fava-uniffi` `OnceLock<Runtime>`) |
| **Execution** | Single-threaded synchronous reducer over 42-variant `Cmd` + 20-arm `dispatch_effect` | Decentralized async tasks + `fava-live::Live<T>` + FIFO `fava-events` worker |
| **Delivery channels** | ~1,490 LOC of 4 custom `Mutex+Condvar+Waker` sync/async families | `fava-live::Live<T>` (`tokio::sync::watch`), `oneshot`, `CancellationToken`, `fava-uniffi::listen` |
| **Teardown** | `Handle::shutdown()`, 140-LOC drain mode, `EngineThread::join()` | RAII `Drop` on `Req`, `SendHandle`, `Observation`, `Route`, `Listening`, `Enrichment` |
| **Timers** | `EngineClock` for reducer wall-time; raw `Instant`/`SystemTime` in transport | `Timestamp::now()` for NIP-40; `tokio::time::Instant` for debounce/backoff/staleness |
| **Panics** | `catch_unwind`, `AuthReleaseGuard`, `RouteProviderSlot::poisoned` | No `catch_unwind`; Swift builds set `panic = "abort"` (`fava-cli/src/swift.rs:149-161`) |

## Verified Learnings

| Finding | Live `fava2` Location | Bug & Minimal Fix | Plan |
|---|---|---|---|
| **`OutboxRouter::Shared.fava` strong `Arc` cycle** | `crates/fava/src/lib.rs:50-54, 152-157, 220-223`; `crates/fava-routing/src/lib.rs:124-127, 408, 488`; `crates/routers/outbox/src/lib.rs:25-27, 55-66, 247-254` | Closed cycle `Fava -> Arc<Inner> -> FavaRouting -> OutboxRouter -> Shared -> Fava` leaks `fava-events` and `fava-event-store` OS threads plus `Relay::run` tasks forever on drop (`1185/transcript^4`, `docs/specs/fava.md:870-871`). Hold a `Weak`-backed `Fava` handle inside `OutboxRouter` (moving `subscriptions`/`publications` into `Arc<Inner>` per Plan `009`). | [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) |
| **`deliver()` panic wedges `running`** | `crates/fava-publications/src/lib.rs:901-910` | Under Rust's default `panic = "unwind"`, a panic inside `deliver()` skips `finish_delivery(id)`, wedging `id` in `running` so `resume(id)` always returns early. Clean up `running`/`signers` in a `Drop` guard — skipping `resume(id)` when `std::thread::panicking()`. | [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) |
| **Unnamed OS threads & uncapped `fava-uniffi` workers** | `crates/fava-events/src/lib.rs:109`; `crates/fava-event-store/src/lib.rs:273`; `crates/fava-uniffi/src/lib.rs:81-89` | Both OS worker threads are unnamed in Instruments/crash logs; `fava-uniffi` spawns `available_parallelism()` Tokio workers (6–16 on Apple Silicon). Name both threads (`"fava-events"`, `"fava-event-store"`) and benchmark/cap `fava-uniffi` workers (e.g., 2–4). | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |
| **100 ms stall on clean idle disconnect** | `crates/fava-relay/src/relay.rs:1047-1064, 1095-1109` | `Relay::run` sleeps `RECONNECT_AFTER_DROP = 100ms` (ignoring demand wakes) even when `!has_demand(&strong)`. Skip the sleep when demand is gone and wake on new demand. | [Plan 005](../../../../specs/005-relay-transport-reliability/plan.md) |

## Watch Items (Deferred)

- **End-to-end ingress backpressure:** `fava-transport-websocket` bounds channels at 32 (`connection.rs:280-281`), but `fava-relay` drains into unbounded `std::sync::mpsc` in `fava-events` (`lib.rs:94`) and `fava-event-store` (`lib.rs:271`). Deferred per `docs/specs/events.md:1594-1601` (A55) until `fava-delivery-bench` measures burst saturation.
- **Unwind panic visibility in Rust binaries:** Swift builds abort on panic (`fava-cli/src/swift.rs:161`), whereas detached `tokio::spawn` tasks under Rust `unwind` swallow panics silently. Recommend `panic = "abort"` in binary crates if fail-loud behavior is wanted; do not add `catch_unwind`.
- **Non-shrinking `FavaRelayPools`:** Idle `Relay` tasks hold zero sockets (`fava-relay-pools/src/lib.rs:84`). Revisit only if long-running outbox apps show measurable parked-task memory growth.

## Rejected / Superseded

| Mechanism in `nmp-runtime` | Why Rejected in `fava2` |
|---|---|
| `Handle::shutdown()`, drain gates, `EngineThread::join()` | Explicitly banned as YAGNI (`2716/transcript^6074`, `docs/EXPLICIT_REQUIREMENTS.md:3184-3191`). *(Note: earlier scratch audit mis-cited SHA `88d5bf6`; [Verification #18](../verification.md).)* |
| Blocking-callback protection, `catch_unwind`, per-op sign-event OS threads | Explicitly banned (`17736/transcript^40918-40941`, `docs/specs/boundaries.md:424-428`). |
| 2-thread `!Send` reducer + `Cmd`/`Effect` interpreter | Rejected in favor of independent owners wired in 50 lines (`docs/specs/boundaries.md:89-91`, `48277/transcript^6-55`). |
| Host-injectable `EngineClock` / `ManualClock` | Deleted on user order (`48276/transcript^367`, `docs/specs/event-store.md:737, 1180-1183`). |
| Arbitrary caps (`DEFAULT_MAX_AUTH_CAPABILITIES = 64`, `max_relays`, `FACT_CHANNEL_CAPACITY = 32`) | Rejected (`17545/transcript^8`, `19549/transcript^43`, `docs/specs/boundaries.md:449-459`). |
| Hand-rolled sync/async mailboxes (~1,490 LOC) | Replaced by `fava-live::Live<T>`, `oneshot`, `JoinSet`, `fava-uniffi::live!`. |
| Runtime-owned session codec (`NMPSESS\0`), signer registry, 250 ms NIP-11 grace timer | App owns key storage (`swift-bindings.md:577-580`); `Relay::nip11()` is lazy; 5 ms REQ debounce lives in `fava-relay`. |

## Where `fava2` Wins

- **~10× less runtime glue:** 50-line assembly in `fava/src/lib.rs:178-228` + 234-LOC `fava-uniffi` vs 8,748 LOC in `nmp-runtime`.
- **True concurrency:** Per-relay tasks (`fava-relay`), concurrent cache `query()`, and independent `JoinSet` publications never serialize behind one reducer thread.
- **RAII teardown:** Dropping handles releases demand immediately instead of inert integer IDs leaking until explicit `Unsubscribe`.
- **Single-runtime UniFFI:** `#[fava_uniffi::export]` enters one `OnceLock<Runtime>` automatically, eliminating UniFFI's second Tokio runtime and per-op OS completion threads.
- **Virtual-time testing on transport timers:** `tokio::time::advance()` tests debounce, backoff, and staleness directly (`EngineClock` could not drive transport timers).
