> Reconciled with `separate-relay-event-ownership`: implementation uses
> non-generic `Fava`, `Events`, and publication handles and adds no store adapter,
> relay context, or delivery-record compatibility path.

Commands run from the repository root. Planning was revised after tasks 1.1 and 1.2 began; completed code that implements removed policy enums or unneeded generic live-scope machinery must be replaced rather than preserved.

## 1. Prove the Rust API shape

- [ ] 1.1 Add an isolated compile spike for `Fava` and `FavaHandle` covering `scoped(...).subscribe`, chained modifiers, every forwarded operation, a future made from a temporary handle, `Fava: !Clone`, `FavaHandle: Clone`, no handle shutdown, and closed-handle errors. Instrument one private operation per verb and verify ordinary and scoped methods reach it with default and retained attributes respectively.

- [ ] 1.2 Revise `fava-scope`: keep the existing leaf crate, replace `NetworkPolicy`, `VisibilityPolicy`, and `CachePolicy` with ordinary account, relay-use, explicit-relay, and admitted-source attributes, and keep inner-over-outer composition. Support live relay sets only where long-lived subscriptions require them; remove unneeded generic live-scope conversion. Add `fava-scope` as a direct `fava` dependency and define no second attribute type there. Verify with `tools/cargow nextest run -p fava-scope -p fava-live -p fava --offline`, `tools/cargow tree -p fava-scope --offline`, and `tools/check-build-parity.sh`.

## 2. Publish observable pre-signature Events

- [ ] 2.1 In `fava-publications`, retain each observable pre-signature value as an `Event` with the final id and all-zero signature. Add filtered current reads and a change wake, then delete `Publications::unsigned`, `Unsigned`, and public `UnsignedEvent` exposure. Test missing-`created_at` stabilization, filter matching, restart recovery, signing failure removal, and no raw collection access with `tools/cargow nextest run -p fava-publications -p fava-publications-redb --locked --offline`.

- [ ] 2.2 Preserve the successful signing order: `Events::accept` verifies, persists, and wakes before Publications records acceptance and removes its pre-signature Event. Test a crash after accepted-event persistence but before Publications records acceptance, and verify restart converges to one signed Event with the same id.

- [ ] 2.3 Keep empty-signature Events outside `Events::accept`, the event store, relay sends, and deletion application. Add boundary tests proving `Events::accept` still rejects the placeholder and that only its signed form changes accepted-event truth.

## 3. Rebuild subscription observation

- [ ] 3.1 Make `fava-subscriptions` depend on `fava-publications` and read and follow accepted Events and Publications through filtered owner operations; this direction remains acyclic because Publications depends on Events, not subscriptions. Register both wakes before reading either level and drain intervening changes before exposing the initial result. Verify concurrent opening cannot lose accepted, published, signed, or failed-signing changes.

- [ ] 3.2 Replace public `Match::Signed`/`Match::Unsigned` and the unsigned map with raw `Event` payloads. Implement accepted-over-publication precedence for one id and ordinary Nostr ordering across different ids of one coordinate. Test pre-signature then signed without removal, signing failure with accepted fallback, replaceable fallback, and pre-signature deletion with no deletion effect.

- [ ] 3.3 Keep subscription current results and reader queues derived from the two owners, with no authoritative pending rows in `fava-events`. Give Fava operations a filtered snapshot and count of the same merged current level. Verify new observers query complete current levels, existing observers update only after a wake, and snapshot/count agree with watch opening when neither owner changes.

## 4. Put relay progress on the relay demand

- [ ] 4.1 In `fava-relay`, give `Req` the explicit current states WaitingRelay, Asked, Eosed, and Closed(message), plus a change wake that requires rereading current state. Move every state transition into relay ownership, reset Eosed on disconnect, publish Eosed only after prior Events complete accepted-event ingest, and release connection demand after Closed. Replace reply-only observation rather than leaving a second API. Verify every modified `relay-access` scenario with `tools/cargow nextest run -p fava-relay -p fava-relay-pools -p fava-transport-websocket --locked --offline`.

- [ ] 4.2 Delete subscription-owned connection, physical REQ id, sharing, retry, forwarding, EOSE, CLOSED, and empty network state, including the existing `run_network` ownership. Retain only event observation, `Route`, `Req`, reader queues, and levels derived from those owners. Verify a source review and grep find no connection or physical-REQ ownership in `fava-subscriptions`.

- [ ] 4.3 Remove relay selection from `Request`; delete `Request::from`, `Request::only_from`, and the private `Where`. For routed subscriptions, retain one `Route` and turn every current `(relay, filters)` into a `Req`. For explicit relays, create `Req` values directly. Add required demands before releasing obsolete ones when needed to avoid a gap.

- [ ] 4.4 Expose relay filters, waiting/asked/EOSE/CLOSED, and whole-subscription completion from retained `Route` and `Req` current levels rather than copied progress maps. Test routing changes, reconnect after EOSE, CLOSED messages, shared demands, and deterministic release with `tools/cargow nextest run -p fava-subscriptions -p fava-routing -p fava-relay -p fava-relay-pools --locked --offline`.

- [ ] 4.5 Prove a relay-disabled subscription opens only the two-source observation: no route computation, relay acquisition, network task, REQ bookkeeping, or empty relay state. Compare it with public `watch(filters)` in API and cost tests.

## 5. Add the scoped Fava value

- [ ] 5.1 In `fava`, remove the current `#[derive(Clone)]` from `Fava`, make it the shutdown owner, and add cloneable `FavaHandle` carrying shared owners plus `fava_scope::Scope`. Give both types thin declarations for every scoped operation, each calling the single implementation proven in task 1.1. Do not implement `Deref` between them and do not pass `FavaHandle` into lower crates. Find and migrate every call site that clones a `Fava`; compile-fail tests prove `Fava: !Clone`.

- [ ] 5.2 Add `scoped`, `account`, `via`, `only`, `no_relays`, and `local_only` on both types. Make each modifier construct the same attributes and return `FavaHandle`; test equivalence with explicit `scoped` construction, including `only([r]).account(bob)`, `only([r]).no_relays()`, and `via([])`.

- [ ] 5.3 Make `watch(filters)` return `Subscription`, call the subscription operation with relay use disabled, and stop re-exporting the raw accepted-event `Watch` as the app result. Make app-facing `query` and `count` read the same merged current Events as watch/subscribe while applying scoped source attributes and taking no source argument. Test query/count/watch/no-relay-subscribe agreement for accepted and pre-signature Events.

- [ ] 5.4 Make shutdown stop every owner despite retained handles; give handles no shutdown method or lifecycle `Drop`. Verify retained handles fail closed, all route and relay demands release, connections close, and the SQLite store can reopen.

## 6. Migrate and delete

- [ ] 6.1 Remove `Fava::with_account`, `ActingAs`, `Fava::to`, `WriteAt`, `Publications::publish_as`, `Request::from`, `Request::only_from`, the private `Where`, the three policy enums, `Publications::unsigned`, unsigned subscription wrappers, and reply-only REQ observation with no compatibility aliases. Migrate routers, protocol crates, tests, examples, benchmarks, and direct Req consumers; verify a legacy-name grep is empty outside change history.

- [ ] 6.2 Update architecture documentation and crate READMEs for the Fava/FavaHandle lifecycle, modifier-to-attribute equivalence, watch/subscribe unity, Publications observation, accepted-event boundaries, and route/relay demand ownership. Verify `tools/cargow test --workspace --doc --locked --offline`.

## 7. Gates

- [ ] 7.1 Run formatting, Clippy, workspace nextest, doctests, Bazel tests, dependency checks, build parity, and every gate in `docs/testing.md`. Run `openspec validate scoped-operations --strict` and record commands and results in the existing verification artifact if implementation proceeds.
