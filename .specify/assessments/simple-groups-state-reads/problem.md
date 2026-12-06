# Problem Definition: Loss of Availability, Reconciliation Progress, and Event Identity in NIP-29 Group State Reads

- **Slug**: simple-groups-state-reads
- **Created**: 2026-12-06
- **Inputs used**: `intake.md`, `research.md`

## Problem Statement

Application builders using `fava-simple-groups` to read a NIP-29 group's administrator and member lists cannot tell whether a relay returned an empty list, had no state event at all, refused the request, or has not yet finished catching up, nor can they identify which specific state event authorized a listed member or administrator. Because this information is discarded by `fava-simple-groups`, consumers performing fail-closed group bootstrap, durable authorization journaling, or honest offline/reconnect roster display are blocked from using the protocol crate and forced to reimplement NIP-29 state querying and parsing directly on raw subscriptions.

## Affected Users & Stakeholders

- **Users**:
  - **NIP-29 daemon and automation builders (exemplified by TTS29)** — Need fresh, fail-closed startup checks (so a daemon never assumes an unreachable or refused group is nonexistent, and never misreads an existing group with zero listed admins as uncreated) and need the authorizing state event's identity for durable audit/job journaling before publishing.
  - **Live NIP-29 monitoring and client app builders (exemplified by `infra-monitor` on Mac and iPhone)** — Need continuous administrator and member reads that distinguish an available empty roster from an unavailable or reconnecting one, so a dropped connection or relay refusal never looks like every member left and previously known state can be honestly labeled as last known.
  - **Future NIP-29 application builders** — Any client operating against relays that may omit, restrict, or refuse NIP-29 roster or admin state events under normal NIP-29 rules.
- **Stakeholders**:
  - **`fava2` owner and maintainers** — Accountable for keeping `fava-simple-groups` the single, clean owner of NIP-29 semantics without pushing protocol boilerplate onto apps or leaking lifecycle machinery into protocol crates.

## Goals

- Consumers reading a NIP-29 group's administrator or member state through `fava-simple-groups` can unambiguously distinguish:
  1. an available state event containing one or more entries,
  2. an available state event containing zero entries,
  3. a completed read where the relay has no state event for the group, and
  4. an incomplete, refused, or failed read (including disconnects and reconnect catch-up).
- Consumers can perform both fresh one-shot fail-closed state checks (bypassing stale local cache and completing at end-of-stored-events) and ongoing live state observation (tracking current availability separately from last-known data across reconnects) through `fava-simple-groups`.
- Consumers can recover the authorizing state event's identity and signer attribution alongside the decoded administrator or member entries, without opening a second raw subscription.
- `fava-simple-groups` remains the single door for reading NIP-29 group state — consumers do not duplicate NIP-29 event kinds, group-ID filters, or tag/role parsers outside the crate.

## Non-Goals

- Changing core event replacement or implementing per-relay storage of divergent versions signed by the same key (previously deferred in `fava2`).
- Adding NIP-11 relay-pubkey authorization checks or filtering out relay-returned state events by author (explicitly ruled out by the owner).
- Adding custom timeout policies, retry loops, or application-specific reconciliation wrappers inside `fava-simple-groups` that duplicate lifecycle ownership belonging to `fava` and `fava-subscriptions`.
- Adding readers for other deferred NIP-29 state kinds (such as roles, participants, or pins) or shareable NIP-19 group references.
- Preserving backwards compatibility or parallel legacy read doors for superseded `fava-simple-groups` interfaces.

## Success Metrics

- **Unblocked consumer migrations (measurable)**: Both blocked consumer workflows — TTS29's startup group bootstrap plus pre-publish membership verification, and `infra-monitor`'s live roster/admin availability behavior — can be built on `fava-simple-groups` with zero hand-rolled NIP-29 state filters or `p`-tag/role parsers in application code (baseline: 0 of 2 consumer workflows can use `fava-simple-groups` today).
- **Four-way state distinguishability (measurable)**: Automated verification against controlled relay fixtures confirms that absent state at end-of-stored-events, present empty state at end-of-stored-events, populated state (with event identity and parsed roles/members), and relay refusal each produce distinct observable outcomes for both administrator and member state reads (baseline: absent, empty, and refused all collapse to an identical empty set today).
- **Single-door protocol consistency (qualitative)**: `fava-simple-groups` exposes one coherent state-read experience across group state kinds without duplicate read doors or protocol-specific lifecycle reimplementation (baseline: metadata reads preserve presence and reconciliation controls, whereas admin and member reads flatten into item sets that discard both).

## Cost of Inaction

If this problem is not solved in `fava-simple-groups`, TTS29 and `infra-monitor` remain blocked or must bypass `fava-simple-groups` to assemble raw NIP-29 filters and `p`-tag/role decoders directly on `fava`. That fragments NIP-29 state reading into two incompatible paths (a lossy typed path that cannot be trusted for real apps and a raw workaround path duplicated per app), undermining `fava2`'s core principle that each protocol has one owner and one sound way to do a job.

## Open Questions

- [NEEDS CLARIFICATION: Should administrator and member reads continue to separate results per relay on multi-relay groups, or should all three group state reads (metadata, administrators, members) share one relay-attribution policy?]
- [NEEDS CLARIFICATION: Should group metadata reads also expose state event identity for uniformity across all three state kinds, even though neither current consumer requires metadata event identity?]
- [NEEDS CLARIFICATION: Is there any real NIP-29 case where a single relay simultaneously serves multiple valid administrator or member state events signed by different keys for the same group, or is one newest state event per relay the right model?]
- [NEEDS CLARIFICATION: Does `infra-monitor`'s Mac and iPhone integration require cross-platform bindings for administrator and member state reads in this same slice, or only the Rust consumer surface first?]
