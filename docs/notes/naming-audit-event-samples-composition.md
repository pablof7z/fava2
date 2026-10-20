# Event-samples consolidated onto the fava facade

2026-10-15. Settles structural-questions item 7 of the naming audit.

At the audit's `0ab7cce` baseline, `event-samples` built `Events`, a hand-rolled `RelayPool` and
`Relay` directly and depended on seven fava crates (`fava-accounts`, `fava-events`,
`fava-event-store-sqlite`, `fava-relay`, `fava-relay-pools`, `fava-signer-local`,
`fava-transport-websocket`). By the time this change started, `fava-relay-pools` had already been
removed from the workspace and `fava-events`, `fava-relay` and `fava-accounts` had moved past the
APIs the tool called (`RelayPool`, `ReqPhase`, `Events::watch`, `SqliteEventStore`, and a
`Signer::sign` that returned a full `Event` rather than a signature). The crate was also not a
Cargo workspace member and not reachable from any Bazel root target, so none of this drift was
caught by either gate.

`fetch-events` now opens one ordinary `Fava::scoped(..).subscribe(filter)` read with
`exclusive_relays` set to its relay list, in place of a hand-built `Events` + `RelayPool` + per-relay
`JoinSet`. `Subscription::requests()` and each `RelayRequest.progress: Live<ReqProgress>` carry the
per-relay `ReqState`/EOSE facts the tool already printed, proving the open question: an ordinary
subscription exposes the same per-relay outcomes without a bespoke pool. `sign-events` keeps
signing directly through `fava_accounts::Signer`/`LocalSigner`, now assembling the finalized `Event`
from the returned signature itself, matching how `Accounts::sign` does the same assembly.

Stopping the read still uses no cache-completion or general EOSE barrier: CLOSED is the one
per-relay signal treated as final, since EOSE only means a relay has caught up, not that a later
accepted occurrence has reached the observation (the same distinction `wait_for_records` documents
in `e2e-repl`). Collection otherwise runs to the CLI's documented `--limit`/timeout, matching
existing CLI and JSONL output.

`event-samples` is now a Cargo workspace member and depends only on `fava`, `fava-accounts`,
`fava-event-model`, `fava-publications`, `fava-relay`, `fava-signer-local` and
`fava-transport-websocket` (`fava-transport-websocket` only from the `fetch-events` binary).
Cargo (`-p event-samples`, build/test/clippy/fmt) and Bazel
(`//examples/crates/event-samples:{lib,sign-events,fetch-events,tests}`, including
`--config=clippy`/`--config=fmt-check`) both pass. A small real proof ran outside both gates:
`sign-events` produced five verified signed events, published to a local `nostr-rs-relay` fixture
with `nak`, and `fetch-events`'s library path (real `WebSocketTransport`, not a test double) fetched
back the same five events byte-for-byte.

The design is in [Verification](../specs/verification.md#benchmarks) and
[E2E apps A1](../specs/e2e-apps.md#assumptions).
