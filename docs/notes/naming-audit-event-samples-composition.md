# `event-samples` consolidated onto the fava facade

Historical record of the 2026-10-15 repair for structural-questions item 7. The sample tools
were removed on 2026-12-02 in `5f65906a`. The original audit had rejected adding `clap` solely
to reshape their argument parsing.

At the audit's `0ab7cce` baseline, `event-samples` built `Events`, a hand-rolled `RelayPool` and
`Relay` directly and depended on seven fava crates (`fava-accounts`, `fava-events`,
`fava-event-store-sqlite`, `fava-relay`, `fava-relay-pools`, `fava-signer-local`,
`fava-transport-websocket`). By the time this change started, `fava-relay-pools` had already been
removed from the workspace and `fava-events`, `fava-relay` and `fava-accounts` had moved past the
APIs the tool called (`RelayPool`, `ReqPhase`, `Events::watch`, `SqliteEventStore`, and a
`Signer::sign` that returned a full `Event` rather than a signature). The crate was also not a
Cargo workspace member and not reachable from any Bazel root target, so none of this drift was
caught by either gate.

`fetch-events` opened one ordinary `Fava::scoped(..).subscribe(filter)` read with
`exclusive_relays` set to its relay list, in place of a hand-built `Events` + `RelayPool` + per-relay
`JoinSet`. `Subscription::requests()` and each `RelayRequest.progress: Live<ReqProgress>` carried the
per-relay `ReqState`/EOSE facts the tool already printed, proving the open question: an ordinary
subscription exposes the same per-relay outcomes without a bespoke pool. `sign-events` continued
signing directly through `fava_accounts::Signer`/`LocalSigner`, assembling the finalized `Event`
from the returned signature itself, as `Accounts::sign` did.

CLOSED was the only per-relay signal that stopped the read. EOSE marked that the relay had caught
up, and accepted events could still be pending in the observation. Collection otherwise ran to the
CLI's documented `--limit` or timeout. The CLI and JSONL output were preserved.

The repair made `event-samples` a Cargo workspace member with dependencies on `fava`, `fava-accounts`,
`fava-event-model`, `fava-publications`, `fava-relay`, `fava-signer-local` and
`fava-transport-websocket` (`fava-transport-websocket` only from the `fetch-events` binary).
Cargo (`-p event-samples`, build/test/clippy/fmt) and Bazel
(`//examples/crates/event-samples:{lib,sign-events,fetch-events,tests}`, including
`--config=clippy`/`--config=fmt-check`) both passed. A small real proof ran outside both gates:
`sign-events` produced five verified signed events, published to a local `nostr-rs-relay` fixture
with `nak`, and `fetch-events`'s library path (real `WebSocketTransport`, not a test double) fetched
back the same five events byte-for-byte.

The [verification record](../specs/verification.md#benchmark-sample-tooling) captures the removal decision.
