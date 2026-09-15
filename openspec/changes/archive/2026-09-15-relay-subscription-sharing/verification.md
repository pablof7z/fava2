
## Coverage pass (task 5.1)

Machine: Apple M3 Max, Darwin arm64
Build: release, rustc 1.90.0 (1159e78c4 2025-09-14)
Command: `tools/cargow test -p fava-relay --lib --release --locked --offline -- --ignored --nocapture add_reader_cost`

| open relay subscriptions | p50 | p99 |
|---|---|---|
| 10 | 2.959 µs | 3.792 µs |
| 100 | 20.25 µs | 26.125 µs |
| 1,000 | 210.833 µs | 269.083 µs |

No threshold; recorded for reference (design decision 2).

## Groups 5-7 gate run (Sep 15)

Tree: HEAD=207a5a579860cc1f717dcf649c3badf221876889, status shasum=cfee0a2f1b178761763d61f55b37d82f44284ff3

**`tools/cargow nextest run --workspace --all-targets --locked --offline`**
336 tests run: 317 passed, 19 failed, 2 skipped (add_reader_cost ignored).
All 19 failures are pre-existing sandbox network restrictions (not regressions):
- 3 e2e-support: fixture binaries missing (Bazel cannot start — see Bazel note below)
- 3 fava::resource_demand: `Operation not permitted` on network socket bind
- 6 fava-transport-websocket: WebSocket operations blocked by sandbox
- 7 fava2-*::e2e: fixture binaries missing

Fixtures require `tools/bazelw build //:nostr-rs-relay //:verse-groups-relay //examples/crates/e2e-support:nip01-wire` per testing.md lines 18-27. Bazel is blocked below.

**`tools/cargow test --workspace --doc --locked --offline`**
PASS — 4 doctests passed, 0 failed.

**`tools/cargow fmt --all -- --check`**
PASS — clean.

**`tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings`**
PASS — clean. (Required fixing two pre-existing issues exposed by the ReqItem::Event removal: `never_loop` in event-samples and `while_let_loop` in the new benchmark test.)

**`tools/check-build-parity.sh`**
PASS — "Cargo/Bazel source parity: 23 production crates + 9 e2e apps + fixture inputs"

**`tools/bazelw test ... --nocache_test_results --repository_disable_download`**
BLOCKED — Bazel server cannot bind gRPC on localhost (sandbox `Operation not permitted` on socket bind). This is a sandbox environment constraint, not a code issue. The verse-fixture cc 1.2.55 pre-existing issue (event-cache-stores task 8.2) would affect ~9 targets were Bazel able to run.

**`openspec validate relay-subscription-sharing --strict`**
PASS — "Change 'relay-subscription-sharing' is valid" (run from main checkout).

## Group 1-3 gate run (Sep 14)

Before records (captured by the implementer):
- 2.1 stale replies (pre-group-3): 0/2 fail — both because EOSE was yielded early ('the REQ yielded an item'); after group 3: 2/2 pass.
- 2.2 never-replace regression: 1/1 passes immediately (merge already deleted at master ac31741).
- 2.3 coverage: 0/2 fail — partial: expected [D], current writes [B, D] (the retained growable path reuses the [C] subscription — not the task text's whole-filter claim); entirely-covered: writes an unexpected REQ instead of yielding EOSE without writing.
- 2.4 debounce: 0/2 fail — combined: writes Alice's REQ rather than one Alice+Bob REQ; dropped-before-send: writes an unexpected REQ, current removal then queues CLOSE.

Gates: relay boundary 30/30; workspace 312/312 excluding the four intentionally-red group-4 tests; five e2e bazel targets 5/5; fmt clean.
