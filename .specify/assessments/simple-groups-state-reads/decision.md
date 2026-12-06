# Decision: Truthful Snapshot Reads for NIP-29 Group State in `fava-simple-groups`

- **Slug**: simple-groups-state-reads
- **Decided**: 2026-12-06
- **Verdict**: go
- **Artifacts reviewed**: `intake.md`, `research.md`, `problem.md`, `concept.md`

## Scorecard

| Criterion | Rating | Justification |
|-----------|--------|---------------|
| Problem validity | strong | Directly blocks two real in-ecosystem consumers (TTS29 daemon bootstrap/pre-publish membership checks and `infra-monitor` Mac/iPhone roster and admin availability) and reflects normal NIP-29 relay omission/refusal behavior explicitly acknowledged in `fava-simple-groups`'s README. |
| Evidence strength | strong | Every technical claim is verified at `fava2` `HEAD` (`1735fbfec7fd43cf167f74e9195f2963bdf9c835`), in both sibling consumer repositories, in `fava-profile` / `fava-subscriptions` / `fava-relay` code, and in `fava2`'s specs and constitution. |
| Value vs. inaction | strong | Doing nothing forces every strict NIP-29 consumer to bypass `fava-simple-groups` and duplicate kind `39000`/`39001`/`39002` filters and tag/role parsers on raw `fava` subscriptions, fracturing the single-door architecture. |
| Feasibility / appetite | strong | `fava` already has the shared lazy single-entity snapshot primitive (`LatestQuery` / `LatestSubscription`), `fava-repl` already supports it, and the affected workspace footprint is small (`fava-simple-groups` + `fava-repl`), fitting cleanly within a `small` (days) appetite. |
| Strategic fit | strong | Directly serves Constitution Principles II (One Owner per Concern), III (One Way to Do a Thing), IV (Build the Smallest Sound Design), and V (Prefer Clean Breaks to Technical Debt), plus the roadmap's NIP-29 and consumer-DX priorities. |
| Risk posture | adequate | Key risks are well-bounded and mitigable: keeping lifecycle/reconciliation ownership out of `fava-simple-groups`, documenting both one-shot (`close_on_eose` + `backfill`) and ongoing live (`requests` / reconnect) usage clearly, and confirming the single-newest-event assumption on a relay. |

## Verdict & Rationale

**Verdict: `go`** — proceed to `$speckit-specify` with **Option B (Snapshot-Based State Reads on `fava`'s Existing Single-Entity Read Primitive)**.

All six scorecard criteria rate `strong` except risk posture (`adequate`), with high overall evidence confidence and zero blocking unknowns on problem validity or feasibility. The problem is concrete and observed across two independent consumers with complementary lifecycle needs (TTS29 one-shot fail-closed reconciliation + event identity; `infra-monitor` ongoing live availability + last-known separation across both members and admins). `fava` already provides the exact underlying primitive (`docs/specs/fava.md` A57) used by `fava-profile`, `fava-blossom`, and `fava-simple-groups` metadata, so Option B resolves the gap cleanly within a `small` appetite and a clean break (updating `fava-simple-groups` and `fava-repl` together, with no duplicate read doors). The four remaining open questions are bounded surface-design choices that belong directly in `$speckit-specify`.

## If go — Handoff to `$speckit-specify`

- **Problem**: Application builders using `fava-simple-groups` to read a NIP-29 group's administrator (kind `39001`) and member (kind `39002`) state cannot distinguish an available empty list from an absent event, a relay refusal, or an incomplete/reconnecting read, nor can they recover the authorizing state event's identity — blocking both TTS29 and `infra-monitor` from using `fava-simple-groups` without bypassing it via raw subscriptions.
- **Chosen approach**: Option B — replace `fava-simple-groups`'s flattened item-set admin and member reads with snapshot-based reads on `fava`'s existing lazy single-entity read primitive, preserving optional state presence (empty list vs. absent event), authorizing state event identity and signer attribution, and native subscription lifecycle/progress signals for both one-shot fail-closed reads (`skip_cache`, `close_on_eose`, `backfill`, `requests`) and ongoing live reads (`requests` progress/refusal/reconnect + connection state). Clean break with `fava-repl` updated in the same change and no legacy compatibility shims.
- **In scope / out of scope**:
  - *In scope*: Typed snapshot reads for NIP-29 admin (`39001`) and member (`39002`) state in `fava-simple-groups` (plus deciding metadata `39000` identity parity), preserving event identity and signer attribution, supporting both one-shot fail-closed and ongoing live lifecycle modes through existing `fava` / `fava-subscriptions` / `fava-relay` primitives, updating `fava-simple-groups` tests/BDD/README, `docs/specs/protocols.md`, and `examples/fava-repl` bindings/tests.
  - *Out of scope*: Deferred per-relay same-signer version retention in `fava-events`; NIP-11 author gating; custom timeout/retry/reconciliation state machines or error wrappers inside `fava-simple-groups`; deferred NIP-29 state kinds (`39003`–`39005`) and NIP-19 group references; compatibility shims; changes to `simple_groups_admined_by` / `simple_groups_membered_by`.
- **Success metrics**:
  - Both TTS29 (`group_bootstrap` + pre-publish membership verification) and `infra-monitor` (live roster + admin availability with last-known separation) can use `fava-simple-groups` with zero hand-rolled NIP-29 state filters or `p`-tag/role parsers.
  - Automated fixture tests in `fava-simple-groups` distinguish all four states (populated with event identity + parsed roles/members, present empty at EOSE, absent at EOSE, and `CLOSED` refusal) across both one-shot (`skip_cache` + `close_on_eose`) and ongoing live modes for both admins and members.
  - Single coherent read door per state kind in `fava-simple-groups`, with `fava-repl` updated and no legacy duplicate path left behind.
- **Carried-forward open questions**:
  - [NEEDS CLARIFICATION: Should admin and member reads retain per-relay `(RelayUrl, ...)` attribution on multi-relay groups (honoring the 2026-07-29 multi-relay divergence ruling) while metadata stays group-wide, or should all three state reads align on one relay-attribution shape?]
  - [NEEDS CLARIFICATION: Should `SimpleGroupMetadata` (kind `39000`) also expose state event identity (and relay signer) for parity across all three state kinds, and if so, how should `Ord`/`PartialOrd` for `SimpleGroupQueries::with_metadata` be handled?]
  - [NEEDS CLARIFICATION: Confirm whether single-newest-event selection per relay is exact for NIP-29 kinds `39001`/`39002` (no real relay requiring simultaneous multi-signer union on one host).]
  - [NEEDS CLARIFICATION: Should Swift/UniFFI bindings for admin and member state reads (relevant to `infra-monitor` on Mac and iPhone) be included in this specification slice or tracked as a follow-up?]
  - Note on naming rules from `docs/EXPLICIT_REQUIREMENTS.md`: all new public types in `fava-simple-groups` must use `SimpleGroup*` names, and `"Evidence"` is banned as a type name.
