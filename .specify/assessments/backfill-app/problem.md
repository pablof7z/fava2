# Problem Definition: Historical Backfill of Followed Notes and Active Threads

- **Slug**: backfill-app
- **Created**: 2026-12-03
- **Inputs used**: intake.md, research.md

## Problem Statement

When a Nostr user wants a historical archive of `kind:1` notes from the accounts they follow across a specific date range, relevant posts and the conversations around them are fragmented across many relays and frequently omit unfollowed original posts that multiple followed accounts replied to. Today there is no reliable way to retrieve that bounded history with complete multi-replier thread context, resolved `kind:0` author names, and real-time visibility into relay connectivity and pagination progress.

## Affected Users & Stakeholders

- **Users**: Repository owner (and potentially other Nostr users who want local historical thread archives [NEEDS CLARIFICATION: whether any user beyond the repository owner is targeted]) — currently cannot collect a date-bounded followed-account note history with missing conversation roots, full replies, and readable author names without brittle manual scripting, and has no live visibility into backfill progress across relays.
- **Stakeholders**:
  - `fava2` repository owner / maintainer — decides whether this belongs inside `fava2` (and under what repository boundary) versus externally, and whether it should drive or avoid changes to `fava2` library crates.
  - Downstream consumer of the exported history — [NEEDS CLARIFICATION: what person, tool, or workflow will read the saved thread records and `kind:0` names list, and what constraints it imposes].

## Goals

- Retrieve a user's followed accounts' `kind:1` notes across a specified `from`–`to` date range.
- Recover conversation context whenever two or more followed accounts reply to an unseen post, capturing both the original post (OP) and its replies together as one self-contained thread record per OP.
- Provide readable `kind:0` author names for every public key retrieved during the backfill.
- Give the operator live visibility into retrieval health and progress — including connected relays, received event counts, and the date pagination has reached — throughout a run.
- [NEEDS CLARIFICATION: Confirm whether exercising `fava2` against real relays under historical backfill load to surface library gaps is also a goal, as with existing `fava2` e2e example apps.]

## Non-Goals

- Full interactive Nostr client capabilities (reading timelines interactively, composing, replying, reacting, or publishing events).
- Backfilling non-`kind:1` content history (e.g., reposts, reactions, zaps, direct messages, long-form content) beyond the `kind:3` follow list and `kind:0` author names required to resolve follows and display names.
- Real-time live timeline streaming beyond the requested date range.
- Adding single-app archival heuristics, filtered event counting, or automatic NIP-77 negentropy syncing into `fava2` library crates (explicitly ruled out in prior `fava2` decisions).
- [NEEDS CLARIFICATION: Confirm whether standalone followed-account notes that do not belong to a 2+-followed-reply unseen-OP thread are excluded from saved thread records.]

## Success Metrics

- **Date-range coverage**: Target `from`–`to` time window is paginated across reachable relays for the user's followed accounts without silent truncation (baseline: 0% automated in `fava2`; manual ad-hoc `nak`/script workflows only).
- **Multi-replier thread completeness**: For every unseen post replied to by 2+ followed accounts discovered in the window, the original post (when available on reachable relays) and its replies are captured together in a single per-OP record (baseline: 0% automated).
- **Author name coverage**: Every distinct fetched public key with published `kind:0` metadata has its name recorded alongside the backfill output (baseline: unknown / manual lookup).
- **Live progress observability (qualitative)**: Operator can inspect connected relays, received event counts, and current pagination date at a glance throughout execution without digging through raw logs (baseline: partial relay/cursor display in `examples/fava-repl`, none for automated date-bounded backfill).
- **Downstream readiness (qualitative)**: [NEEDS CLARIFICATION: Exported thread records and `kind:0` name list can be consumed directly by the target downstream workflow without manual cleanup — baseline: unknown].

## Cost of Inaction

If nothing is built, gathering a date-bounded history of followed accounts with multi-replier thread context and resolved `kind:0` names continues to require ad-hoc external scripts (such as piping `nak` and `jq` across manually chosen relays) with no live view of relay connectivity, event volume, or pagination depth. In addition, `fava2` remains unexercised on bulk historical pagination and multi-relay thread reconstruction against real relays, leaving known library gaps (public thread-tag parsing, hint-based event routing, and large follow-list fan-out behavior) untested in a realistic consumer workload.

## Open Questions

- [NEEDS CLARIFICATION: What downstream workflow or consumer will use the saved thread files and `kind:0` names list, and what makes them immediately usable?]
- [NEEDS CLARIFICATION: Is this intended to be a long-lived app inside `fava2` (introducing a new `apps/` category), an e2e/DX example under `examples/`, or a separate personal tool outside `fava2`?]
- [NEEDS CLARIFICATION: Which notes should be saved — only unseen OPs replied to by 2+ followed accounts, or also followed accounts' own standalone notes and threads?]
- [NEEDS CLARIFICATION: For triggered threads, how is the OP distinguished from intermediate replies in nested conversations, and should "all replied notes" include replies from non-followed accounts and/or outside the requested `from`–`to` date range?]
- [NEEDS CLARIFICATION: What scale is expected in normal use (follow-list size and date-range span, e.g., 100 follows over 1 week vs. 2,000 follows over 1 year), and must runs be resumable or idempotent across overlapping date ranges?]
- [NEEDS CLARIFICATION: How should relays be chosen or provided (given that `fava2` library crates carry no default relay URLs)?]
- [NEEDS CLARIFICATION: Should this work wait on or include landing `fava2`'s Draft thread-tag parsing and hint-routing primitives, or stay strictly outside library changes?]
