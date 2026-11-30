[← Top](../README.md) | [← Core Engine & Runtime](../domains/core-engine-and-runtime.md)

# `nmp` vs `fava` + `fava-scope`

**Verdict:** `fava` + `fava-scope` replace `nmp`'s 6-constructor closed facade, account registry, and mirror-type wrappers with one pluggable `Fava::new`, dogfooded routers, reactive `Filter`/`LiveQuery`, and single-path UniFFI. Port 5 concrete API/hygiene fixes ([Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md), [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)).

- [Structural Map](#structural-map)
- [Verified Learnings](#verified-learnings)
- [Deferred Notes](#deferred-notes)
- [Rejected / Superseded](#rejected--superseded)
- [Where `fava2` Wins](#where-fava2-wins)

## Structural Map

| Concern | `nmp` | `fava` + `fava-scope` |
|---|---|---|
| **Construction** | 6 telescoping `Engine::new*` over `EngineConfig` | 1 `Fava::new(publication_store, event_cache, pool, routers)` (`crates/fava/src/lib.rs:178-228`) |
| **Storage** | Hardcoded `RedbStore` via `store_path` | Pluggable `PublicationStore`, `Arc<dyn EventCache>`, optional `EncryptionStore` |
| **Routing** | Static `app_relays`/`fallback_relays` + 1 `AuthorRouteProvider` | Ordered `PreparedRouter` pipeline + `Fava::router::<R>()` |
| **Lifecycle** | Non-`Clone` `Engine`, `shutdown()`, `EngineError::EngineClosed` | `Clone` `Fava`, zero shutdown machinery |
| **Identity** | In-engine account/signer registry + `SessionPayload` | 230-LOC `fava-scope::Session`, `log_in`/`log_out`, `current_pubkey()`, `can_sign()`, `sign`/`encrypt`/`decrypt` |
| **Reads** | Blocking `observe(LiveQuery, Window)` + hidden `observe_async` | `query()`, `subscribe()`, live mutable `Filter`, `LiveQuery<V>`, `SortedQuery<V>`, `SubscriptionSet<K>` |
| **Writes** | `publish(WriteIntent)` -> `ReceiptStream`, `publish_queue`, `cancel` | `publish(impl Into<Publishable>)` -> `PublicationId`, `publication(id)`, `stop_publication(id)` |
| **Inspection & NIP-11** | `observe_diagnostics()` god-struct + `Engine::relay_information` | Owner-scoped reads (`cache.count()`, `subscriptions_open()`, `pool().relays()`, `relay.nip11()`, `sub.requests()`) |

## Verified Learnings

| Finding | Live `fava2` Location | Gap & Minimal Fix | Plan |
|---|---|---|---|
| **Missing `publications()` enumeration** | `crates/fava-publications/src/lib.rs:410-1199`; `crates/fava/src/lib.rs:467-473` | Callers have `publication(id)` and `stop_publication(id)` but cannot discover restored or in-flight `PublicationId`s after restart. Previously existed at `e7cbfd6b:crates/fava-publications/src/lib.rs:335`; tracked open in `docs/specs/publications.md:1667-1671` (A16). Add one `publications()` door (no paged cursors or second `publications_of`). | [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) |
| **Dead `Result<(), StoreFailure>` signatures** | `crates/fava-publications/src/lib.rs:727-788, 1080-1165`; `crates/fava/src/lib.rs:471-473`; `crates/fava/src/uniffi.rs:157-159` | `change()` discards `store.save(...)` errors and always returns `Ok(())`. Remove dead `Result` across `stop`, `answer`, `change`, `record_relay_answer`, `add_targets`, `apply_route`, `Fava::stop_publication`, and UniFFI (expanded from initial audit per [Verification #19](../verification.md)), keeping `Result` only on `open` and `publish` (`publications.md` A17). | [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) |
| **Post-construction state split outside `Arc<Inner>`** | `crates/fava/src/lib.rs:152-157, 220-222, 234-237, 377-380`; `crates/fava-subscriptions/src/lib.rs:527-530` | `subscriptions`, `publications`, and `encryption_store` sit beside `Arc<Inner>`, so `with_recent_check_capacity` and `with_encryption_store` silently diverge from existing `fava.clone()` handles and installed routers (`docs/specs/fava.md:1475` A5). Move them inside `Arc<Inner>` (also enabling `WeakFava` for Plan `006`). | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |
| **Missing public re-exports** | `crates/fava/src/lib.rs:23-34, 183, 363, 467, 471, 587` | `EventBuilder`, `PublicationId`, `PublicationState`, `PublishError`, and `StoreFailure` appear in `Fava`'s public signatures yet are privately imported (`docs/specs/fava.md:1506` A11). Re-export them from `fava`. | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |
| **Missing `#[must_use]` & 2 doc typos** | `crates/fava/src/lib.rs:134, 320`; `crates/fava/src/live_query.rs:152, 395`; `live_query/subscription_set.rs:5` | Add `#[must_use]` to lazy `LiveQuery`, `SortedQuery`, `SubscriptionSet`. Fix `PreparedRouter::new` doc (says `router::<R>()` panics; it returns `None`) and `Fava::subscriptions_open` broken rustdoc link ``[`relays`](Self::relays)`` -> `Self::pool`. | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |

## Deferred Notes

- **NIP-42 AUTH wiring** ([Decisions §C](../decisions.md#c-deferred-future-notes)): Keep per-challenge async prompting via `AuthenticationPolicy::decide` (`docs/specs/authentication.md:703-789`), and consider keeping refusal source (`policy` vs `signer` vs `relay`) distinguishable instead of flattening into one raw `String` (`authentication.md:675-679` A14). Do not copy per-pubkey `add_auth_policy` or `transport_generation`.

## Rejected / Superseded

| Mechanism in `nmp` | Why Rejected in `fava2` |
|---|---|
| `Engine::shutdown`, non-`Clone` `Engine`, `EngineClosed` | Banned as YAGNI (`docs/specs/fava.md:291`, `docs/EXPLICIT_REQUIREMENTS.md:3184-3191`). |
| Account/signer registry & `SessionPayload` persistence | App owns key storage (`1166/transcript^31, ^127`, `fava.md:457-466`, `scope.md:857-868`). |
| Hardcoded `RedbStore`, schema-epoch refusal, `reset_persistent_store` | Pluggable stores; zero schema-migration ceremony (`fava.md:69-83, 349`, `1232/transcript^1115`). |
| `Engine::relay_information` on top-level facade | Lives on `Relay::nip11()` (`fava.md:186-192`). |
| `EngineConfig::{app_relays, fallback_relays}`, single `AuthorRouteProvider` | Job of `AppRouter` / `FallbackRouter` / `PreparedRouter` (`scope.md:865`, `EXPLICIT_REQUIREMENTS.md:3151-3173`). |
| Startup `ReplaceableMaterializerSpec` registration | Rejected (`boundaries.md:481, 495`, `EXPLICIT_REQUIREMENTS.md:2551-2553`). |
| Global caps (`max_relays`, `max_auth_capabilities`, `max_publish_attempts`) | Rejected (`boundaries.md:449-466`). |
| Windowed `observe(Window::Expandable)` & `DiagnosticsSnapshot` god-struct | Pagination moved to `fava-feed` (`48872/transcript^9`); inspection lives on owners (`fava.md:795-832` A50). |
| `Engine::cancel`, per-pubkey AUTH, dual sync/async APIs, `EngineClock`, mirror wrappers | Superseded by `stop_publication`, engine-level AUTH, single async UniFFI surface, `tokio::time::pause()`, direct owner types (`794/transcript^9954`, `fava.md:63-67, 151-161`, `boundaries.md:334, 348`). |

## Where `fava2` Wins

- **One constructor, zero hidden state:** `Fava::new` takes pluggable stores, pool, and ordered routers instead of 6 telescoping constructors and hardcoded `RedbStore`.
- **Dogfooded routers:** `PreparedRouter` builds routers against `&Fava` using the exact same `fava.subscribe(...)` surface apps use.
- **Glitch-free reactive queries:** Mutable `Filter`, typed `LiveQuery<V>`, `SubscriptionSet<K>`, and `meet::gated()` diamond consistency.
- **First-class encryption & minimal scope:** 230-LOC `fava-scope`, `Fava::sign`/`encrypt`/`decrypt`, and `EncryptionStore` with zero mirror-type boilerplate (~600 LOC eliminated).
- **Single-path UniFFI:** Direct `#[cfg(feature = "uniffi")]` projection eliminates `nmp`'s parallel `#[doc(hidden)]` FFI methods.
