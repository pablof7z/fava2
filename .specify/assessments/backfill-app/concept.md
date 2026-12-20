# Concept: Historical Backfill of Followed Notes and Active Threads

- **Slug**: backfill-app
- **Created**: 2026-12-03
- **Recommended option**: Option B — Library-first thread/routing primitives plus a thin backfill TUI app

## Options

### Option A — Thin standalone TUI app in `apps/backfill` on current `fava2` (smallest in-repo option)
- **Sketch**: Build a self-contained terminal app at `apps/backfill` using `fava2` as it exists today without changing any library crate. The operator runs the app with a user pubkey, a `from`–`to` date range, relay configuration, and an output folder. The app retrieves the user's followed accounts, paginates backward through their `kind:1` notes across relays, watches for unseen posts replied to by two or more followed accounts, fetches those original posts and their replies, and resolves `kind:0` names for every fetched author. Throughout the run, a read-only TUI displays live progress stats (connected relays, received event counts, and the date paginated to). Results are saved as one JSON file per original post (containing the OP and its replies) plus a `kind:0` names list.
- **Appetite**: `small` (days) — uncertainty: could expand toward `medium` if large follow lists trigger heavy relay rate-limiting or `fava-router-outbox` fan-out issues.
- **Trade-offs**: Wins on fastest time to a working `apps/backfill` binary and earliest feedback on whether the exported JSON threads and stats TUI fit the user's real workflow, reusing dependencies already in the workspace. Sacrifices `fava2`'s boundary discipline because the app must work around two missing library capabilities (public NIP-10 thread parsing and hint-based routing for unseen OP/reply fetches), risking weaker thread completeness and throwaway app-local plumbing. Also introduces a new `apps/` top-level category (after `apps/canary` was previously deleted) with ongoing Cargo + Bazel maintenance.
- **Rabbit holes**:
  - Re-implementing NIP-10 thread edge cases (legacy positional tags, deep nested chains, missing intermediate replies) inside the app.
  - Debugging relay rate limits, silent truncation, and `fava-router-outbox` fan-out on very large follow lists without a defined target scale.
  - Letting the TUI grow into an interactive thread browser or adding incremental/resumable sync state.

### Option B — Library-first thread/routing primitives plus a thin backfill TUI app
- **Sketch**: First land the two already-drafted general-purpose `fava2` capabilities that thread backfill directly needs — public NIP-10 thread root/parent inspection in `fava-event-builder` and hint/provenance-based event routing in `fava-router-hints`. Then build the backfill TUI app (in `apps/backfill`, or under `examples/` if treated as an e2e proof app) as a thin consumer that delegates thread parsing and OP/reply relay routing to `fava2`, keeping only the date-bounded pagination loop, the 2+-followed-replier rule, the live stats TUI, and the JSON thread + `kind:0` names output in the app.
- **Appetite**: `medium` (weeks) — bounded by landing the two Draft library specs before implementing the app; uncertain if real-world testing exposes deeper `fava-router-outbox` or backpressure work.
- **Trade-offs**: Wins on thread completeness (OPs and replies can be routed using cached provenance and tag hints instead of blind fallback relays), keeps `fava2`'s boundary rules intact (apps do not work around missing library primitives), and leaves reusable library primitives behind for every future `fava2` consumer. Sacrifices short-term speed because prerequisite library work lands before the backfill binary, and still adds a maintained app to the Cargo + Bazel workspace.
- **Rabbit holes**:
  - Turning a single app's date-bounded crawl into a general-purpose `fava2` batch-archival engine or reviving NIP-77 negentropy syncing (previously ruled out).
  - Letting the prerequisite Draft specs (`007` and `012`) expand beyond the thread inspection and hint routing needed here.
  - Prematurely rewriting `fava-router-outbox` or `fava-events` concurrency/backpressure before measuring real follow-list workloads.

### Option C — Keep out of `fava2`; use an external script or separate repository (do-nothing in `fava2`)
- **Sketch**: Do not add an app or new directory to `fava2`. Satisfy the archival need externally using a lightweight script (e.g., orchestrating `nak` and `jq` against chosen archive/aggregator relays) or a small standalone project in its own repo that outputs the per-OP JSON files and `kind:0` names list.
- **Appetite**: `small` (days for a plain CLI script; `small`–`medium` if a custom standalone TUI binary).
- **Trade-offs**: Wins on zero maintenance burden, zero Cargo/Bazel build overhead, and zero boundary tension inside `fava2`. Sacrifices live outbox-routed multi-relay stats visibility (unless rebuilt externally), loses NIP-65 outbox coverage across followed accounts' write relays (unless re-implemented outside `fava2`), and forfeits the chance to exercise `fava2` against real relays on historical backfill and thread recovery.
- **Rabbit holes**:
  - Quietly rebuilding Nostr outbox routing, relay connection tracking, and event deduplication in shell scripts when `fava2` already provides them.

## Recommendation

Recommend **Option B — Library-first thread/routing primitives plus a thin backfill TUI app**, assuming this is meant to live in `fava2` as a maintained tool or e2e proof app.

- **Tie to goals and success metrics**: Recovering unseen original posts and all their replies (multi-replier thread completeness) depends directly on accurately identifying the thread OP from reply tags and knowing which relays to query for event IDs and reply references — precisely the two gaps where `fava2` already has Draft specs (`fava-event-builder` thread parsing and `fava-router-hints`). Without them, Option A either weakens thread completeness by relying blindly on fallback relays or violates `fava2`'s boundary rule by duplicating library logic inside the app. Option B satisfies every stated goal (date-bounded `kind:1` retrieval, 2+-replier OP+replies capture, `kind:0` names, and live TUI stats) while also delivering durable value to `fava2` itself.
- **Caveat for the decision gate**: If the owner clarifies that this is strictly a one-off personal export rather than a lasting `fava2` app, **Option C** is preferable to avoid permanent workspace maintenance. If the owner wants a quick throwaway validation before touching library crates, **Option A** is the smallest in-repo alternative — but should be explicitly treated as temporary until `fava-event-builder` thread parsing and `fava-router-hints` land.

## Out of Scope (for the recommended option)

- Interactive note reading, timeline browsing, composing, replying, reacting, or publishing events.
- Non-`kind:1` historical archives (reposts, reactions, zaps, DMs, long-form articles), beyond `kind:3` follow lists and `kind:0` author names.
- Continuous live streaming after the `from`–`to` date range finishes.
- Resumable/incremental multi-run sync state or NIP-77 negentropy syncing (unless explicitly added after validating scale).
- Filtered event counting (`.count(filter)` / NIP-45 `COUNT`) or single-app archival heuristics inside `fava2` library crates.
- Built-in default relay URLs inside `fava2` library crates (relays remain app-supplied/configured).
- Rewriting `fava-router-outbox` or `fava-events` backpressure unless real-world scale requirements prove it necessary.

## Assumptions to Validate

- This tool is intended to live inside `fava2` (and whether under a new `apps/backfill` directory or `examples/` is confirmed by the owner).
- The downstream consumer and exact JSON output expectations are concrete enough to justify a maintained app rather than a one-off script.
- Clarifying which notes are written as JSON files (only unseen OPs with 2+ followed replies vs. all followed notes/threads) and whether "all replied notes" includes non-followed authors and out-of-window replies does not change the core concept.
- Typical follow-list size and date-range span fit within current `fava-router-outbox` and memory limits without needing a bulk-syncing architecture rewrite.
- Landing the relevant slices of `specs/012-event-builder-repost-and-threads` and `specs/007-restore-router-hints` is acceptable as prerequisite scope (otherwise fallback to Option A with explicit temporary app-local handling).
- Relay inputs (indexers and fallback relays) will be supplied by the operator or app configuration.
