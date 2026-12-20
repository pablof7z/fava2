# Preserve NIP-29 admin and member state availability and event identity in fava-simple-groups

## Consumer workflow

TTS29 (`~/Work/tts29`) is migrating from NMP to Fava2. Its producer daemon (`tts29-daemon`) performs two fresh NIP-29 state reads against one configured host relay before writing:

1. **Startup group bootstrap** ([`daemon/src/group_bootstrap.rs`](../../tts29/daemon/src/group_bootstrap.rs#L127-L209)): reads kind `39000` (group metadata) and kind `39001` (group admins and their roles) strictly from the host relay (bypassing stale cache and waiting for EOSE, failing closed on `CLOSED` or timeout). It must distinguish:
   - host refused or unreachable → fail startup without writing;
   - host reached EOSE with neither `39000` nor `39001` → group does not exist yet → publish `9007` (`create_group`) and `9000` (`put_user` with `"admin"` role for the configured owner);
   - host reached EOSE with `39000` or `39001` present (even if `39001` lists zero `p` tags) → group exists → verify the daemon identity holds `"admin"` in `39001` (otherwise fail closed so the daemon never attempts to seize another key's group) and promote the owner if absent.
2. **Pre-publish membership verification** ([`daemon/src/nmp_publisher.rs`](../../tts29/daemon/src/nmp_publisher.rs#L141-L202)): reads kind `39001` (admins) and kind `39002` (members) strictly from the host relay before publishing a spoken item. If the frozen item's author is already listed in `39001` or `39002`, the daemon skips `9000` (`put_user`) and records the authorizing state event's `EventId` in its durable job journal (`MembershipEvidence.event_id`, validated by `is_event_id` in [`daemon/src/runner.rs`](../../tts29/daemon/src/runner.rs#L184-L197)).

This extends the unresolved roster-availability gap previously filed for `infra-monitor` in [fava-simple-groups-roster-availability.md](fava-simple-groups-roster-availability.md) to cover both `admins()` (`39001`) and `members()` (`39002`), reconciliation lifecycle (`close_on_eose` / `backfill`), and authorizing event identity.

## Current behavior

At Fava2 commit `1735fbfec7fd43cf167f74e9195f2963bdf9c835`:

- `SimpleGroup::metadata(&fava)` returns `LatestQuery<SimpleGroupMetadata>` ([`crates/fava-simple-groups/src/reads.rs`](../crates/fava-simple-groups/src/reads.rs#L33-L41)), which supports `.skip_cache()`, `.close_on_eose()`, `.start().backfill()`, and `.start().requests()`, and yields `Option<SimpleGroupMetadata>` (distinguishing absent `39000` from present `39000`, though `SimpleGroupMetadata` omits `event_id`).
- `SimpleGroup::admins(&fava)` returns `Vec<(RelayUrl, LiveQuery<(PublicKey, SimpleGroupAdmin)>)>` ([`crates/fava-simple-groups/src/reads.rs`](../crates/fava-simple-groups/src/reads.rs#L57-L72)).
- `SimpleGroup::members(&fava)` returns `Vec<(RelayUrl, LiveQuery<(PublicKey, PublicKey)>)>` ([`crates/fava-simple-groups/src/reads.rs`](../crates/fava-simple-groups/src/reads.rs#L77-L92)).

```rust
let group = SimpleGroup::new("tts", ["wss://nip29.f7z.io"])?;
let (_, admins_query) = &group.admins(&fava)[0];
let admins = admins_query.clone().skip_cache().start();
// 1. ValueSubscription has no close_on_eose() or backfill() (crates/fava/src/live_query.rs#L483-L507).
// 2. admins.live().snapshot() is BTreeSet<(PublicKey, SimpleGroupAdmin)>:
//    - empty for absent kind 39001, empty kind 39001 (zero `p` tags), and relay CLOSED;
//    - discards the kind 39001 EventId needed for MembershipEvidence.
let (_, members_query) = &group.members(&fava)[0];
let members = members_query.clone().skip_cache().start();
// Same limitations for kind 39002: empty set conflates absent/empty/refused and drops EventId.
```

To reproduce against a responsive relay fixture:
1. Return a valid relay-signed kind `39001` (or `39002`) with `["d", "tts"]` and no `p` tags, followed by `EOSE`. `admins.live().snapshot()` (or `members.live().snapshot()`) is empty.
2. Repeat with a fresh reader against a relay that sends `EOSE` with no `39001` (or `39002`) event. The snapshot is identically empty.
3. Return a valid kind `39001` (or `39002`) listing `member_pubkey` in a `p` tag. The snapshot contains `(relay_pubkey, member_pubkey)`, with no way to recover the state event's `EventId`.

To work around these limitations today, TTS29 would have to bypass `fava-simple-groups` completely and construct raw kind `39000`/`39001`/`39002` `Filter`s, `d`-tag selectors, and `p`-tag/role parsers directly on `Fava::subscribe`.

## Comparable consumer API

`nostr-tools`'s `nip29` module exposes separate event-fetching and parsing functions for all three NIP-29 group state kinds:

- `fetchGroupMetadataEvent` ([`nip29.ts#L266`](https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts#L266)) + `parseGroupMetadataEvent` ([`nip29.ts#L303`](https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts#L303))
- `fetchGroupAdminsEvent` ([`nip29.ts#L371`](https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts#L371)) + `parseGroupAdminsEvent` ([`nip29.ts#L408`](https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts#L408))
- `fetchGroupMembersEvent` ([`nip29.ts#L439`](https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts#L439)) + `parseGroupMembersEvent` ([`nip29.ts#L600`](https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts#L600))

Each fetch returns the full signed `Event` (preserving `event.id`, `event.pubkey`, and `created_at`) and reports an error when the state event is absent instead of conflating a missing event with an empty roster/admin list.

## Resolution and verification

Expose typed `fava-simple-groups` reads for kind `39001` (admins) and kind `39002` (members) — matching `SimpleGroup::metadata`'s `LatestQuery` ergonomics or an equivalent state-snapshot query — that:

1. Preserve the distinction between an absent state event, an available state event with zero entries, and a relay refusal (`CLOSED`) across `skip_cache()` and `close_on_eose()` / `backfill()` reconciliation.
2. Retain the state event's identity (`event_id` and `relay_pubkey`, or the underlying `Arc<Event>`) alongside the parsed `Vec<SimpleGroupAdmin>` / `Vec<PublicKey>` entries.

Verify through `fava-simple-groups` tests covering absent event + EOSE, empty event + EOSE, populated event + EOSE (asserting `event_id` and parsed roles/members), and `CLOSED` refusal. Once resolved, verify TTS29's `group_bootstrap` and pre-publish membership verification tests against loopback and live NIP-29 relays without hand-rolled `39000`/`39001`/`39002` filters or tag parsers in `tts29-protocol`.

TTS29's migration of `daemon/src/group_bootstrap.rs` and `current_membership` in `daemon/src/nmp_publisher.rs` is blocked on this gap.
