**Directive (Sep 14): SQLite is the only engine for now.** The memory-store (old 2.1), redb-store (old 4.1) and three-store differential (old 5.1) tasks are removed — do not keep multiple implementations up to date during active development. Engines return later by implementing the trait and passing the conformance suite. The old `fava-event-store-memory` and `fava-event-store-redb` crates are deleted entirely by `event-ingest-matching` when `Events` migrates to the new contract (recorded in that change's tasks).

Commands run from the repository root.

**Order.** This change lands first. `fava-events` and its callers keep the old `fava_events::EventStore`; the new stores live in `cache` modules beside the old ones (design decision 9), so the workspace builds after every task.

**Network.** Task 3.1 needs network once to fetch `rusqlite` 0.40.2, and task 6.1 runs `fetch-events` by hand. Every other command runs offline.

**Lock file.** The first command after a `Cargo.toml` change runs without `--locked`; later commands use `--locked`.

## 1. Fixture, model, contract and conformance suite

- [x] 1.1 Move the `nostr-rs-relay` fixture out of the root Cargo graph (design decision 8):
  - create `fixtures/nostr-rs-relay/` with `Cargo.toml` (the fixture package as its own workspace), `src/lib.rs`, `README.md`, a `BUILD.bazel` exporting `Cargo.toml` and `Cargo.lock`, and `Cargo.lock` copied from the root and pruned with `tools/cargow tree --offline --manifest-path fixtures/nostr-rs-relay/Cargo.toml`;
  - add `crate.from_cargo(name = "nostr_rs_relay_crates", …)` to `MODULE.bazel`, move the `nostr-rs-relay` annotation to it, and point `//:nostr-rs-relay` at `@nostr_rs_relay_crates//:nostr-rs-relay__nostr-rs-relay`;
  - remove `crates/fava-e2e-relay-fixture` and the `nostr-rs-relay` workspace dependency from the root, and update `tools/check-build-parity.sh`, `docs/testing.md` and the fixture README.

  Verify:
  - `tools/cargow build --workspace --offline`, after which `grep -c 'name = "nostr-rs-relay"' Cargo.lock` is 0;
  - `tools/bazelw build //:nostr-rs-relay --repository_disable_download`;
  - `tools/check-build-parity.sh`;
  - after the fixture preparation in `docs/testing.md`, `tools/cargow nextest run -p e2e-support --test ordinary_checks --locked --offline`.
- [x] 1.2 Create `crates/fava-event-model` (package, `BUILD.bazel`, README, workspace member and dependency, `//:all`, parity script) with `Source`, `Delivery`, `EventRecord`, `deletes`, and the clock moved from `fava-events` (design decisions 1 and 9). It depends on `nostr` and `tokio`. `fava-events` deletes its clock definitions and re-exports the model's.

  Unit tests for `deletes`:
  - by `e` with the same author only;
  - by `a` at or after the target's time only;
  - tags are read through `Tags::event_ids` and `Tags::coordinates`.

  Verify: `tools/cargow nextest run -p fava-event-model -p fava-events --locked --offline` and `tools/bazelw test //crates/fava-event-model:tests //crates/fava-events:all --repository_disable_download`.
- [x] 1.3 Create `crates/fava-event-store` the same way, with only the `EventStore` trait (design decision 2), depending on `fava-event-model` and `nostr`. Add `tests/conformance.rs` (`[[test]]`, Bazel target in `//:all`).
  - **Macro.** `conformance!(name, fixture)` expands each case into `#[test] name::case`. A fixture gives a fresh store with a `ManualClock` at a unique temp path, `reopen()` for file stores, and cleanup.
  - **Events** carry correct ids and zero signatures.

  Cases:
  - **Ported** from `crates/fava-event-store-memory/tests/conformance.rs`:
    - sources and duplicates (`acceptance_verification_idempotency_occurrence_and_wake_order`, without verification and wakes);
    - arrival-order independence of replacement, addressing and same-author deletion;
    - indexed queries equal a `match_event` scan over every saved event that is visible;
    - expiry;
    - overlapping reads.
  - **Empty store:** no results and `count` 0.
  - **Rules:** every rule scenario of the `event-cache` spec, ephemeral kinds included; nostr's expiration reading (first tag; expired only after the time).
  - **Expiry:** after the clock passes a deadline, with no save since, `query` and `count` omit the event; after the next save, an older version of its coordinate stays hidden.
  - **Filters:**
    - every field alone and combined; two tag letters; letter case;
    - empty sets as `match_event` treats them;
    - inclusive `since`/`until`;
    - `limit` 0, 1 and larger; distinct `limit`; two filters with separate limits;
    - ties by lowest id; `search`.
  - **Sources:** a restriction to one relay, to `Local`, and to two sources; `count` with the same restriction.
  - **Reads:** `count` equals the query length without `limit`.
  - **Batches:** a note and its deletion in one batch leave nothing returned.
  - **Concurrent reads:** one thread saves one note at a time, each newer than the last, while another queries; every result is a prefix.
  - **Clones:** two clones save concurrently; both batches are stored.
  - **File stores only:**
    - close and reopen give identical results;
    - crash: the test binary re-runs itself with `FAVA_CRASH_CHILD=<path>`, saves 1,000 batches and calls `std::process::abort()`; the parent opens the file, queries it, and gets only events the child saved.

  No store is instantiated yet. Verify: `tools/cargow test -p fava-event-store --test conformance --no-run --locked --offline`.

## 2. Old store crates deleted (owner directive)

- [x] 2.1 Delete `crates/fava-event-store-memory` and `crates/fava-event-store-redb` entirely (commit 9d22a3f): workspace members, workspace and per-crate deps (12 crates' dev-deps, 8 e2e examples' deps), bazel targets, `tools/check-build-parity.sh`, `.symbol-gate/policy.toml`, `Cargo.lock` pruned. Libraries check clean. Accepted breakage, per the owner: 27 test/example files still reference the deleted types and stay red until `event-ingest-matching` migrates `Events` onto the new contract — no adapters, no interim shims, no early caller migration to appease builds.

## 3. SQLite store

- [x] 3.1 With network access, add `rusqlite = { version = "=0.40.2", features = ["bundled", "array"] }` as a workspace dependency, and create `crates/fava-event-store-sqlite` (package, `BUILD.bazel`, README, `//:all`, parity script) with a unit test that `SELECT sqlite_version()` is `3.53.2`. Fetch with `tools/cargow fetch` and `tools/bazelw build //crates/fava-event-store-sqlite:lib`. Verify offline:
  - `tools/cargow tree -i libsqlite3-sys --offline` shows only 0.38.2;
  - `tools/bazelw build //crates/fava-event-store-sqlite:lib --repository_disable_download`;
  - `tools/cargow nextest run -p fava-event-store-sqlite --locked --offline`.
- [x] 3.2 Implement `SqliteEventStore<C: Clock = SystemClock>` with `create`, `open` and the contract (design decision 7): the schema, the save sequence, keyset queries per range merged in Rust, `rarray` sets, and `count`. Unit tests:
  - `open` refuses a missing file, an empty SQLite file, a file missing one table, and a non-WAL file, leaving each byte-identical;
  - `ordered` preserves order at 0, `1 << 63` and `u64::MAX`;
  - `EXPLAIN QUERY PLAN` for each driver's statement names the intended index, with no temp B-tree;
  - operation counts through `Connection::trace`.

  Invoke `conformance!(sqlite, …)`. Verify: `tools/cargow nextest run -p fava-event-store-sqlite --locked --offline` and `tools/cargow nextest run -p fava-event-store --test conformance --locked --offline -E 'test(/^sqlite::/)'`.

## 6. Data and benchmarks

- [x] 6.1 Create `examples/crates/event-samples` (workspace member, `BUILD.bazel`, parity script) with the `sign-events` and `fetch-events` binaries (design decision 11). Unit tests:
  - `sign-events` output verifies (id and signature), keeps references resolvable, and has at least 100,000 authors at `--count 1000000`;
  - `fetch-events` writes only verified events, using a `ChannelTransport` in its test.

  Verify: `tools/cargow nextest run -p event-samples --locked --offline`. Then, by hand with network, run `fetch-events --out tmp/bench/real.jsonl --limit 200000` and `sign-events --from tmp/bench/real.jsonl --count 1000000 --out tmp/bench/signed-1m.jsonl`, recording both commands in `benchmarks.md`.
- [x] 6.2 Add `crates/fava-event-store/tests/bench.rs` (`[[test]] bench`, `#[ignore]`, Bazel target). `FAVA_BENCH_EVENTS` defaults to `tmp/bench/signed-1m.jsonl`; `FAVA_BENCH_SIZES` defaults to `10000,100000,1000000`. Phases per N, over the SQLite store only:
  - fill in saves of 5,000;
  - 1,000 single saves, p50/p99/max;
  - 10 saves each of 500 and 5,000;
  - 100 runs each of 14 filter shapes:
    - 50 ids; one author kind 0;
    - 100 authors × kind 1 limit 100; 2,000 authors × kinds [1, 6] limit 100; 50,000 authors × kind 1 limit 100;
    - `#p` one value kinds [1, 7] limit 50; `#e` one value; `#t` one value limit 50;
    - kind 1 limit 50; kind 30023 + author + `#d`; a one-hour window limit 100; match-everything limit 100;
    - `search` limit 20; `count` of kind 7 `#e` one value;
  - file size.

  It asserts that single-save p50, and the p50 of each shape with `limit`, grow at most 3× from 10k to 1M. Verify: `FAVA_BENCH_SIZES=10000 tools/cargow test -p fava-event-store --release --test bench --locked --offline -- --ignored --nocapture`.
- [x] 6.3 Record the "before" numbers: in a throwaway worktree at `ef6e1f5`, time `Events::accept` in saves of 5,000, single accepts, and `current().query` for the same 14 shapes over the same file at 10k and 100k, with `MemoryEventStore` and `RedbEventStore`. Record the throwaway code's diff and the numbers in `benchmarks.md`. Delete the worktree.
- [x] 6.4 Run the benchmark with the default sizes and record in `openspec/changes/event-cache-stores/benchmarks.md`: commit, date, machine, input files, commands, every table beside the "before" numbers, and the growth verdicts. Stop and report if a shape fails. Verify the file covers all three stores at all three sizes.

## 7. Docs

- [x] 7.1 Write the READMEs:
  - `fava-event-model`;
  - `fava-event-store`: the contract, and the conformance suite a new store must pass;
  - `fava-event-store-sqlite`: `create`/`open`, the clock, WAL with `NORMAL`, what a crash loses;
  - `event-samples`.

  Verify: `tools/cargow test --workspace --doc --locked --offline`.

## 8. Gates

- [ ] 8.1 Run the gates in `docs/testing.md` and `openspec validate event-cache-stores --strict`, and record each command and result in `openspec/changes/event-cache-stores/verification.md`. Verify: every command passes.
