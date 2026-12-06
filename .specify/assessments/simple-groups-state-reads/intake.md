# Idea Intake: Preserve NIP-29 Admin and Member State Availability and Event Identity in `fava-simple-groups`

- **Slug**: simple-groups-state-reads
- **Created**: 2026-12-06
- **Source**: `feedback/fava-simple-groups-state-availability-and-event-id.md` (extending `feedback/fava-simple-groups-roster-availability.md`)
- **Type**: improvement

## Idea (as captured)

> # Preserve NIP-29 admin and member state availability and event identity in fava-simple-groups
>
> ## Consumer workflow
>
> TTS29 (`~/Work/tts29`) is migrating from NMP to Fava2. Its producer daemon (`tts29-daemon`) performs two fresh NIP-29 state reads against one configured host relay before writing:
>
> 1. **Startup group bootstrap** (`daemon/src/group_bootstrap.rs#L127-L209`): reads kind `39000` (group metadata) and kind `39001` (group admins and their roles) strictly from the host relay (bypassing stale cache and waiting for EOSE, failing closed on `CLOSED` or timeout). It must distinguish:
>    - host refused or unreachable → fail startup without writing;
>    - host reached EOSE with neither `39000` nor `39001` → group does not exist yet → publish `9007` (`create_group`) and `9000` (`put_user` with `"admin"` role for the configured owner);
>    - host reached EOSE with `39000` or `39001` present (even if `39001` lists zero `p` tags) → group exists → verify the daemon identity holds `"admin"` in `39001` (otherwise fail closed so the daemon never attempts to seize another key's group) and promote the owner if absent.
> 2. **Pre-publish membership verification** (`daemon/src/nmp_publisher.rs#L141-L202`): reads kind `39001` (admins) and kind `39002` (members) strictly from the host relay before publishing a spoken item. If the frozen item's author is already listed in `39001` or `39002`, the daemon skips `9000` (`put_user`) and records the authorizing state event's `EventId` in its durable job journal (`MembershipEvidence.event_id`, validated by `is_event_id` in `daemon/src/runner.rs#L184-L197`).
>
> This extends the unresolved roster-availability gap previously filed for `infra-monitor` in `feedback/fava-simple-groups-roster-availability.md` to cover both `admins()` (`39001`) and `members()` (`39002`), reconciliation lifecycle (`close_on_eose` / `backfill`), and authorizing event identity.
>
> ## Current behavior
>
> At Fava2 commit `1735fbfec7fd43cf167f74e9195f2963bdf9c835`:
>
> - `SimpleGroup::metadata(&fava)` returns `LatestQuery<SimpleGroupMetadata>`, which supports `.skip_cache()`, `.close_on_eose()`, `.start().backfill()`, and `.start().requests()`, and yields `Option<SimpleGroupMetadata>` (distinguishing absent `39000` from present `39000`, though `SimpleGroupMetadata` omits `event_id`).
> - `SimpleGroup::admins(&fava)` returns `Vec<(RelayUrl, LiveQuery<(PublicKey, SimpleGroupAdmin)>)>`.
> - `SimpleGroup::members(&fava)` returns `Vec<(RelayUrl, LiveQuery<(PublicKey, PublicKey)>)>`.
>
> To work around these limitations today, TTS29 would have to bypass `fava-simple-groups` completely and construct raw kind `39000`/`39001`/`39002` `Filter`s, `d`-tag selectors, and `p`-tag/role parsers directly on `Fava::subscribe`.
>
> ## Resolution and verification
>
> Expose typed `fava-simple-groups` reads for kind `39001` (admins) and kind `39002` (members) — matching `SimpleGroup::metadata`'s `LatestQuery` ergonomics or an equivalent state-snapshot query — that:
>
> 1. Preserve the distinction between an absent state event, an available state event with zero entries, and a relay refusal (`CLOSED`) across `skip_cache()` and `close_on_eose()` / `backfill()` reconciliation.
> 2. Retain the state event's identity (`event_id` and `relay_pubkey`, or the underlying `Arc<Event>`) alongside the parsed `Vec<SimpleGroupAdmin>` / `Vec<PublicKey>` entries.
>
> TTS29's migration of `daemon/src/group_bootstrap.rs` and `current_membership` in `daemon/src/nmp_publisher.rs` is blocked on this gap.

*Note on cited external links in the source feedback*: The feedback document references `https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts` (host: `github.com`, not fetched at intake; preserved as reference text only). No secrets or credential-bearing URLs were present in the source files.

## Restated

Update `fava-simple-groups` so typed reads of NIP-29 group administrator (kind `39001`) and member (kind `39002`) state preserve whether a state event is present versus absent, expose standard subscription reconciliation and failure lifecycle signals, and retain the state event's identity alongside parsed entries, instead of flattening events into item sets that conflate absent, empty, and refused states and drop event identity.

## Origin & Context

- **Raised by**: Consumer migration feedback for TTS29 (`~/Work/tts29`, `feedback/fava-simple-groups-state-availability-and-event-id.md`), extending earlier consumer feedback for `infra-monitor` (`feedback/fava-simple-groups-roster-availability.md`). [NEEDS CLARIFICATION: whether additional internal apps beyond TTS29 and `infra-monitor` are currently blocked on `fava-simple-groups` admin/member reads]
- **Trigger**: Two consumer integration blockers: (1) TTS29 migrating its producer daemon from NMP to `fava2` (`group_bootstrap` and pre-publish membership verification) and (2) `infra-monitor` requiring truthful roster availability and last-known separation for a NIP-29 group on Mac and iPhone.

## First-Glance Unknowns

- [NEEDS CLARIFICATION: Should `fava-simple-groups` metadata reads (kind `39000`) also retain state event identity for consistency with admin and member state reads, or only kinds `39001` and `39002`?]
- [NEEDS CLARIFICATION: How should multi-relay groups expose per-relay admin, member, and metadata state — per-relay reads (as `admins`/`members` do today) or a single group-wide read (as `metadata` does today)?]
- [NEEDS CLARIFICATION: Does any consumer rely on `admins` or `members` returning a composable set of items (e.g., for nesting inside another filter) or unioning entries from multiple distinct signing keys on the same relay?]
- [NEEDS CLARIFICATION: How do ongoing live subscriptions (as in `infra-monitor`, without `close_on_eose`) versus one-shot fail-closed reads (as in TTS29, with `skip_cache` and `close_on_eose`) observe availability, refusals, and reconnects through existing `fava` primitives?]
- [NEEDS CLARIFICATION: Are Swift/UniFFI bindings for admin and member state reads needed now (given `infra-monitor` targets Mac and iPhone) or out of scope for this change?]
