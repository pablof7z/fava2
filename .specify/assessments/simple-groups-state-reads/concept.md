# Concept: Truthful Snapshot Reads for NIP-29 Group State in `fava-simple-groups`

- **Slug**: simple-groups-state-reads
- **Created**: 2026-12-06
- **Recommended option**: Option B — Snapshot-Based State Reads on `fava`'s Existing Single-Entity Read Primitive

## Options

### Option A — Do Nothing / Consumers Use Raw Subscriptions Directly

- **Sketch**: Leave `fava-simple-groups`'s current flattened item-set reads unchanged. Consumers that need to distinguish missing state from empty state, wait for end-of-stored-events, fail closed on relay refusal, or record the authorizing state event's identity bypass `fava-simple-groups` and subscribe to raw NIP-29 state events directly through `fava`, writing their own group-ID filters and tag/role parsers in each application.
- **Appetite**: small (zero days in `fava2`; recurring work in every consumer application)
- **Trade-offs**:
  - *Wins*: Zero churn in `fava-simple-groups` and `fava-repl`; preserves existing item-set query composability for any caller that does not care about availability or event identity.
  - *Sacrifices*: Fails all four problem goals; forces both TTS29 and `infra-monitor` (and future NIP-29 apps) to duplicate NIP-29 protocol details outside `fava-simple-groups`; leaves two parallel ways to read NIP-29 group state, directly violating `fava2`'s single-door and protocol-ownership principles.
  - *Risks*: Divergent tag/role parsing bugs across consumer apps and a permanently untrustworthy typed surface in `fava-simple-groups`.
- **Rabbit holes**: Consumers gradually growing their own mini-NIP-29 wrapper crates that drift from `fava-simple-groups`.

### Option B — Snapshot-Based State Reads on `fava`'s Existing Single-Entity Read Primitive

- **Sketch**: Replace the flattened item-set model for `fava-simple-groups` administrator and member reads with the same lazy single-entity snapshot read model that `fava` already provides and that `fava-simple-groups` metadata, `fava-profile`, and `fava-blossom` already use. Each read produces a live optional state snapshot (so "no state event yet / absent" is distinct from "state event present with zero entries"), preserves the authorizing event's identity and signer alongside the decoded entries, and exposes `fava`'s native subscription lifecycle controls and signals unchanged — enabling both one-shot fresh reconciliation (skip cache, close at end-of-stored-events, fail closed on refusal or connection error) and ongoing live monitoring (tracking per-relay catch-up, refusals, and reconnects separately from last-known state). In-repository callers (`fava-simple-groups` tests/docs and `fava-repl`) migrate cleanly with no duplicate legacy read door.
- **Appetite**: small (days — bounded to `fava-simple-groups`, its tests/docs, and `fava-repl`, with no core engine redesign)
- **Trade-offs**:
  - *Wins*: Satisfies both TTS29 and `infra-monitor` through one cohesive, idiomatic surface already proven in `fava-profile` and `fava-simple-groups` metadata; requires zero new lifecycle machinery in `fava`, `fava-subscriptions`, or `fava-simple-groups`; removes the lossy flattening cleanly without keeping compatibility shims; keeps `fava-simple-groups` strictly focused on NIP-29 decoding and filtering.
  - *Sacrifices*: Replaces item-set flattening (so admin/member reads no longer behave as nested filter-input sets, which no caller uses today); tracks one newest state event per queried scope rather than unioning tags across multiple simultaneous signers on the same relay; defers cross-platform Swift/UniFFI exposure unless explicitly included during specification.
  - *Risks*: Consumers must still compose `fava`'s native progress signals cleanly for the two modes (one-shot backfill completion vs. ongoing per-relay live status on reconnect), so unclear documentation or awkward relay-attribution ergonomics could still push boilerplate onto apps if not shaped carefully in specification.
- **Rabbit holes**: Turning this into a custom NIP-29 state-reconciliation state machine or error wrapper inside `fava-simple-groups` (duplicating `fava-subscriptions` / `fava-relay`); pulling deferred per-relay same-signer version storage in `fava-events` into scope; expanding into unrelated deferred NIP-29 state kinds (roles, participants, pins).

### Option C — Dedicated NIP-29 Reconciliation Layer, Per-Relay Version Isolation, and Broad Surface Expansion

- **Sketch**: Go beyond snapshot reads by adding high-level NIP-29 reconciliation operations inside `fava-simple-groups` (encapsulating one-shot fail-closed bootstrap, membership checks, timeouts, and last-known-vs-current tracking), reviving the deferred per-relay same-signer version retention work in `fava-events` so multi-relay groups with a shared signing key never overwrite each other, adding typed readers for the remaining NIP-29 state kinds (roles, participants, pins), and expanding Swift/UniFFI bindings across the entire state-read surface in one effort.
- **Appetite**: medium (weeks — spans `fava-events`, `fava-event-store`, `fava-simple-groups`, `fava-repl`, and UniFFI/Swift bindings)
- **Trade-offs**:
  - *Wins*: Solves every conceivable NIP-29 state-read, multi-relay divergence, and cross-platform need in one sweep, leaving minimal orchestration code in consumer apps.
  - *Sacrifices*: Directly violates `fava2`'s ownership boundaries by putting timeout/reconciliation machinery inside a protocol crate; reopens deferred core storage work that neither TTS29 nor `infra-monitor` needs right now; delays unblocking both active consumers by weeks; introduces speculative surface (roles/participants/pins) with no current consumer.
  - *Risks*: High coupling between `fava-simple-groups` and `fava-subscriptions`/`fava-events`; over-engineering for one-off consumer patterns (such as TTS29's daemon bootstrap) instead of general composable primitives.
- **Rabbit holes**: Designing a bespoke NIP-29 availability/error taxonomy that diverges from `fava-profile` and `fava-subscriptions`; relitigating core cache replacement semantics (`docs/notes/relay-specific-current-versions.md`) before a consumer actually hits same-key multi-relay divergence.

## Recommendation

**Option B — Snapshot-Based State Reads on `fava`'s Existing Single-Entity Read Primitive.**

Option B directly meets every goal in `problem.md` within a `small` appetite and aligns cleanly with all five principles of the `fava2` constitution:
- It unblocks both TTS29 (fresh one-shot fail-closed reads + authorizing event identity) and `infra-monitor` (truthful empty-vs-unavailable admin and member snapshots + native per-relay reconnect/refusal signals) through the single NIP-29 owner (`fava-simple-groups`).
- It reuses `fava`'s existing lazy single-entity read primitive rather than inventing a second query abstraction or leaking lifecycle/timeout machinery into `fava-simple-groups`.
- It performs a clean break with zero duplicate doors or compatibility shims, updating `fava-simple-groups` and `fava-repl` together.

## Out of Scope (for the recommended option)

- Per-relay retention of divergent replaceable versions signed by the same key in `fava-events` (remains deferred).
- NIP-11 relay-pubkey author gating or extra signature/tag validation inside `fava-simple-groups`.
- Custom timeout, retry, or application-specific reconciliation wrappers (such as bootstrap or last-known UI state machines) inside `fava-simple-groups`.
- Typed readers for deferred NIP-29 state kinds (roles `39003`, participants `39004`, pins `39005`) or NIP-19 group references.
- Backwards-compatibility shims or parallel legacy item-set admin/member read methods.
- Changes to `simple_groups_admined_by` / `simple_groups_membered_by` reverse-discovery queries (which already serve a different discovery job and remain decoupled).

## Assumptions to Validate

- A single newest state event per queried relay is an accurate model for NIP-29 kind `39001` (admins) and kind `39002` (members) — i.e., real NIP-29 relays do not require merging concurrent state events from multiple distinct signing keys on the same host.
- Consumers using ongoing live subscriptions (like `infra-monitor`) can cleanly distinguish initial catch-up, reconnect catch-up, and relay refusal from last-known state using `fava`'s existing per-relay request progress and connection status alongside the optional snapshot, without needing new core subscription primitives.
- Specification will settle three bounded surface choices without expanding appetite:
  1. Per-relay vs. group-wide attribution across metadata, admin, and member reads.
  2. Whether metadata snapshots also carry event identity for uniformity (while preserving multi-group metadata composition).
  3. Whether Swift/UniFFI exposure for `infra-monitor`'s Mac and iPhone apps belongs in this slice or an immediate follow-up.
