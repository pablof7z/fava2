# Feature Specification: Per-Relay NIP-29 Group State Reads with Event Identity and Lifecycle Visibility

**Feature Branch**: `022-simple-groups-state-reads`

**Created**: 2026-12-06

**Status**: Draft

**Input**: Assessment decision (`go`, Option B) for `simple-groups-state-reads` plus locked human decisions: (1) all three NIP-29 group state reads (`metadata`, `admins`, `members`) are per-relay with no group-wide `metadata` read; (2) all three state snapshots keep the state event's identity (`event_id`) and relay signer (`relay_pubkey`); (3) track one newest state event per `(relay, group)` per state kind — owner ruling: `"it's ok; we dont need to defend from the relay sending different events for the same group id with different pubkeys; this is a yagni defense -- nip29 already trusts the relay so this is useless"`; (4) include cross-platform Swift/UniFFI bindings for all three per-relay state reads and their subscription lifecycle/progress visibility so Apple apps like `infra-monitor` can distinguish present empty state, absent state, and refused/disconnected/reconnecting state.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Fresh, Fail-Closed One-Shot State Reads with Event Identity (Priority: P1)

An application or background daemon (such as TTS29's producer daemon) performs fresh, fail-closed NIP-29 group state checks against a configured host relay before bootstrapping a group or publishing content. It bypasses stale local cache, waits for the relay to finish delivering stored events (EOSE), fails closed when the relay refuses the request or cannot be reached, distinguishes a missing state event from an existing state event carrying zero entries, and records the authorizing state event's identity and relay signer for durable audit journaling without opening a second raw subscription.

**Why this priority**: Conflating a refused/unreachable relay or an existing group with zero listed administrators with a nonexistent group creates direct safety hazards (such as attempting to recreate or seize another key's group), and dropping the authorizing event's identity blocks durable pre-publish verification.

**Independent Test**: Against controlled relay fixtures returning (a) a populated state event + EOSE, (b) a valid state event with zero entries + EOSE, (c) no state event + EOSE, and (d) a relay refusal (`CLOSED`) or connection failure, run fresh cache-bypassing one-shot reads for `metadata` (kind `39000`), `admins` (kind `39001`), and `members` (kind `39002`) and verify that all four outcomes are unambiguously distinguishable and every present snapshot carries `event_id`, `relay_pubkey`, and decoded entries.

**Acceptance Scenarios**:

1. **Given** a relay holding a kind `39001` administrator event listing one or more administrators with roles (including empty role cells) and a kind `39002` member event listing member public keys, **When** the caller runs fresh cache-bypassing one-shot reads for that relay and waits for backfill completion, **Then** each read completes with a present snapshot containing the authorizing state event's `event_id`, `relay_pubkey`, and decoded entries (with empty role cells stripped and non-empty roles kept in order).
2. **Given** a relay holding a valid kind `39001` or kind `39002` state event for the group with zero valid `p` entries, **When** the caller runs a fresh one-shot read and the relay sends EOSE, **Then** backfill completes with a present snapshot whose entry list is empty and whose `event_id` and `relay_pubkey` identify that state event — clearly distinct from an absent state event.
3. **Given** a relay holding no kind `39000`, `39001`, or `39002` event for the group (even if stale local cache previously held older events), **When** the caller runs a fresh cache-bypassing one-shot read and the relay sends EOSE, **Then** backfill completes with an absent snapshot, confirming that the relay has no state event for the group.
4. **Given** a relay that refuses the state read with `CLOSED` (or cannot be connected), **When** the caller runs a fresh one-shot read, **Then** backfill does not falsely report complete and the relay request status surfaces the refusal (including the relay's refusal reason) or connection failure so the caller fails closed.
5. **Given** a per-relay state read that has been created but not yet started, **When** the caller inspects relay activity before starting it, **Then** zero relay connections or requests are opened and zero local cache observations begin until the caller explicitly starts the read (allowing pre-start configuration such as cache bypass, close-on-EOSE, and session choice).

---

### User Story 2 - Uniform Per-Relay State Reads Across Multi-Relay Groups (Priority: P2)

An application operating on a NIP-29 group configured with one or multiple relays reads `metadata` (kind `39000`), `admins` (kind `39001`), and `members` (kind `39002`) per selected relay in the group's supplied relay order. Each relay's state read queries and admits events exclusively from that relay, tracks only the single newest matching state event for that `(relay, group)` per state kind (preserving `event_id` and `relay_pubkey`), and updates or clears independently per relay without cross-relay flattening or legacy read paths.

**Why this priority**: Aligning all three group state reads on one uniform per-relay snapshot model removes the structural inconsistency between group-wide `metadata` and per-relay `admins`/`members`, honors multi-relay divergence visibility, and eliminates legacy flattened item-set paths across `fava-simple-groups` and `fava-repl`.

**Independent Test**: Configure a group across two relays serving divergent kind `39000`, `39001`, and `39002` events (including distinct signing keys); verify that all three state reads produce one independent per-relay read per configured relay in supplied order, that each relay's read contacts only its assigned relay and keeps only the single newest event (never unioning entries from multiple signers on one relay), and that updates or deletions on one relay do not alter the other relay's snapshot.

**Acceptance Scenarios**:

1. **Given** a group configured with relays A and B serving different kind `39000` metadata, kind `39001` administrators, and kind `39002` members, **When** the caller requests `metadata`, `admins`, or `members` on the group handle, **Then** each operation returns one per-relay read for A followed by one per-relay read for B, and each read queries and admits events solely from its paired relay without consulting routers.
2. **Given** a relay that serves a newer state event for the same `(relay, group)` and state kind (even if signed by a different public key than an earlier event on that relay), **When** the newer event is observed, **Then** the relay's snapshot switches completely to the single newest event (updating decoded fields/entries, `event_id`, and `relay_pubkey`) without merging entries from the older event.
3. **Given** a relay whose current state event is deleted and no older admitted state event remains for that `(relay, group)` and state kind, **When** the deletion takes effect, **Then** that relay's snapshot transitions to absent while snapshots on other relays remain unchanged.
4. **Given** a decoded metadata snapshot read from a relay, **When** an administrator passes it into group metadata editing, **Then** all original tags are preserved and metadata editing produces the expected update without loss.
5. **Given** in-repository interactive consumers (`fava-repl`), **When** reading group metadata, administrators, or members, **Then** all workflows use the per-relay snapshot reads exclusively with zero legacy group-wide metadata or flattened item-set admin/member paths remaining.

---

### User Story 3 - Ongoing Live State Monitoring with Honest Availability and Last-Known Separation (Priority: P3)

A live monitoring or client application (such as `infra-monitor`) maintains ongoing per-relay subscriptions for a group's `admins` (kind `39001`), `members` (kind `39002`), and `metadata` (kind `39000`) while the app is open. It receives live updates as the relay publishes replacement state events and observes per-relay request progress and connection status separately from the snapshot value, allowing it to show zero monitors when an available roster is empty and to label retained data as last known when the relay is disconnected, reconnecting, or refusing state reads.

**Why this priority**: Live NIP-29 clients stay connected across network drops and relay policy changes; separating live snapshot state from relay availability prevents dropped connections or relay refusals from looking like every member left the group.

**Independent Test**: Start ongoing per-relay reads (without closing at EOSE) against a controlled relay; verify pending catch-up state before initial EOSE, live member/admin additions, removals, and transitions to an available empty list after EOSE, and distinct progress/connection status changes when the relay disconnects, reconnects (re-entering catch-up before EOSE), or sends `CLOSED`, while the last received snapshot remains readable as last known.

**Acceptance Scenarios**:

1. **Given** an ongoing live `members` or `admins` read started before the relay sends initial EOSE, **When** the app inspects the read prior to EOSE, **Then** the snapshot is absent and the relay request's progress shows catch-up is not yet complete (EOSE not reached), distinguishing "still catching up" from "confirmed absent".
2. **Given** an ongoing live `members` read that has reached EOSE with a populated member snapshot, **When** the relay later publishes a replacement kind `39002` event adding a member, removing a member, or clearing all members (zero `p` tags), **Then** the live snapshot updates reactively with the new member list and new `event_id`, and clearing all members yields a present empty snapshot rather than an absent one.
3. **Given** an ongoing live state read that previously received a snapshot, **When** the relay disconnects and begins reconnecting, **Then** relay connection status reflects the disconnect/reconnect state and request progress resets EOSE to incomplete until catch-up finishes again, while the prior snapshot remains available for the app to display as last known.
4. **Given** an ongoing live state read whose relay sends `CLOSED` (for example, when roster visibility is restricted), **When** the app inspects the read's request progress, **Then** it observes the refused state and refusal message separately from the snapshot rather than mistaking refusal for an empty roster.

---

### User Story 4 - Cross-Platform Apple/Swift Per-Relay State Reads and Lifecycle Visibility (Priority: P4)

A native Apple application (such as `infra-monitor` on Mac and iPhone, and the `fava-groups` iOS showcase app) uses cross-platform Swift/UniFFI bindings to perform per-relay reads of NIP-29 group `metadata`, `admins`, and `members` and reactively observe each read's subscription lifecycle and relay progress. Updates are push-driven with zero client-side polling, allowing Apple apps to inspect decoded fields/entries, `event_id`, and `relay_pubkey`, and to distinguish present empty state, confirmed absent state, populated state, relay refusal, and disconnected/reconnecting state without duplicating NIP-29 filtering, tag decoding, or lifecycle state in Swift.

**Why this priority**: Locked human decision #4 scopes cross-platform bindings for all three per-relay state reads and their lifecycle/progress visibility into this feature so Apple consumers like `infra-monitor` are fully unblocked rather than stuck observing only an opaque optional value.

**Independent Test**: Through the cross-platform Swift/UniFFI surface for a group handle, obtain per-relay reads for `metadata`, `admins`, and `members`; start both ongoing and fresh/one-shot reads; verify push-based observation of snapshot values (including `event_id`, `relay_pubkey`, and decoded fields/entries) alongside reactive request progress (pending/active/EOSE/refused with reason), one-shot completion, and relay connection state; and verify the `examples/fava-groups` iOS showcase app operates cleanly on the updated per-relay metadata surface.

**Acceptance Scenarios**:

1. **Given** a group handle in a native Apple app, **When** the app requests per-relay `metadata`, `admins`, or `members` reads, **Then** it receives one per-relay read per configured relay carrying its relay URL, and can observe the live optional snapshot (including `event_id`, `relay_pubkey`, and all decoded group fields, administrator roles, or member public keys) through push updates with zero polling.
2. **Given** a started per-relay state read in a native Apple app, **When** the relay progresses through connecting/pending, active catch-up, EOSE reached, `CLOSED` refusal (with message), or disconnected/reconnecting states, **Then** the cross-platform binding pushes those lifecycle and relay-progress transitions reactively so the app distinguishes present empty state, confirmed absent state, and refused/disconnected/reconnecting state.
3. **Given** a native Apple app that needs a fresh cache-bypassing or one-shot (close-on-EOSE) state check, **When** it configures and starts a per-relay state read through the cross-platform binding, **Then** it can observe both the snapshot and one-shot completion/progress and explicitly stop or release the read when finished.
4. **Given** the in-repository `examples/fava-groups` iOS showcase app, **When** updated for the clean break, **Then** it reads and displays group metadata through the per-relay metadata binding with zero references to the removed group-wide metadata read.

---

### Edge Cases

- **Malformed or unreadable tags inside a valid state event**: In kind `39001` (admins) and kind `39002` (members), `p` tags with missing or unparsable public keys are skipped; in kind `39001`, empty `""` role cells are stripped while non-empty roles preserve order. If every `p` tag in an otherwise valid kind `39001` or `39002` event is malformed or absent, the event still decodes as a *present* snapshot with an empty list (preserving `event_id` and `relay_pubkey`).
- **Wrong event kind or missing/empty group identifier (`d` tag)**: Events whose kind does not match the state kind (`39000`, `39001`, `39002`) or that lack a non-empty `d` tag do not decode into a state snapshot and are ignored by state decoders.
- **Multiple concurrent signers on the same relay**: Per the locked owner ruling, only the single newest state event (by creation timestamp, tie-broken deterministically by event identity) is retained for `(relay, group)` per state kind; older events from other signers on the same relay are not unioned into the snapshot. If the newest event is later deleted, selection falls back to the next newest remaining admitted event, or becomes absent if none remain.
- **Divergent versions signed by the same key across different relays**: `fava-events` currently retains one global newest version per `(kind, author, d)` coordinate (per-relay same-signer version retention remains deferred). `fava-simple-groups` does not build a separate event history or replacement engine to override `fava-events`; distinct relay signing keys remain distinct coordinates.
- **Duplicate relay URLs on a group handle**: A group handle preserves its selected relays in supplied order without deduplicating; per-relay state reads produce one read per entry in the group handle's relay list in that same order.
- **Stale local cache during fresh verification**: Default reads project locally cached matching events immediately on start; enabling cache bypass excludes locally cached events so an absent state on the relay is never masked by stale local cache.
- **NIP-42 authentication challenges on closed or private groups**: Relays may issue an authentication challenge or `CLOSED` refusal with an authentication/restriction message. `fava-simple-groups` delegates authentication policy and session handling to `fava` and the relay layer; callers supply any required session through the read's standard session configuration before starting.
- **Preservation of related group discovery and enrichment workflows**: Single-relay group discovery (`simple_groups_on`), reverse discovery (`simple_groups_admined_by`, `simple_groups_membered_by`), attributed metadata enrichment (`with_metadata`), and metadata editing (`edit_metadata`) must continue to operate cleanly after `SimpleGroupMetadata` gains `event_id` and `relay_pubkey` and the group handle's `metadata` read becomes per-relay.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: `fava-simple-groups` MUST expose per-relay state reads for all three NIP-29 group state kinds — `metadata` (kind `39000`), `admins` (kind `39001`), and `members` (kind `39002`) — returning one independent lazy read paired with its target relay URL for each relay on the group handle, in the group's supplied relay order.
- **FR-002**: `fava-simple-groups` MUST remove the group-wide `metadata` read and the flattened item-set `admins` and `members` reads, leaving exactly one per-relay state-read path per state kind with zero compatibility shims or duplicate doors.
- **FR-003**: Each per-relay state read MUST filter by the corresponding NIP-29 state kind (`39000`, `39001`, or `39002`) and the group's identifier (`d` tag), MUST restrict both relay queries and event admission exclusively to its paired relay (consulting no routers), and MUST trust events returned by that relay without applying a NIP-11 relay-pubkey author check.
- **FR-004**: Each per-relay state read MUST select at most one newest state event per `(relay, group)` per state kind using the library's standard newest-event ordering (creation timestamp with deterministic event-identity tie-breaking), without merging entries across multiple signing keys on the same relay.
- **FR-005**: All three decoded state snapshots (`metadata`, `admins`, and `members`) MUST preserve the state event's identity (`event_id`) and signer (`relay_pubkey`) alongside their decoded NIP-29 state.
- **FR-006**: Each started per-relay state read MUST represent its current state as an optional snapshot so callers can unambiguously distinguish an absent state event from a present state event containing zero entries.
- **FR-007**: State event decoding in `fava-simple-groups` MUST follow NIP-29 lenient decoding rules:
  - Kind `39000` (`metadata`) decoding MUST preserve all existing metadata fields (group ID, display fields, flags, supported kinds, parent, ordered children, and all original raw tags) alongside `event_id` and `relay_pubkey`, rejecting events of other kinds or lacking a non-empty `d` tag.
  - Kind `39001` (`admins`) decoding MUST extract valid `p` rows into ordered administrator entries pairing each public key with its non-empty role labels in preserved order (stripping empty `""` role cells and skipping malformed `p` rows), returning a present empty list when a valid kind `39001` event has zero valid `p` rows, and rejecting events of other kinds or lacking a non-empty `d` tag.
  - Kind `39002` (`members`) decoding MUST extract valid `p` rows into ordered member public keys (skipping malformed `p` rows), returning a present empty list when a valid kind `39002` event has zero valid `p` rows, and rejecting events of other kinds or lacking a non-empty `d` tag.
- **FR-008**: Every per-relay state read MUST remain lazy until explicitly started (opening zero relay connections, requests, or local observations before start) and MUST compose `fava` and `fava-subscriptions` lifecycle controls directly — supporting cache bypass, closing at end-of-stored-events, session selection, and explicit stopping/closing or automatic release when no longer held — without introducing custom timeout, retry, or reconciliation state machines inside `fava-simple-groups`.
- **FR-009**: Started per-relay state reads MUST expose native subscription lifecycle and per-relay progress visibility so callers can distinguish:
  - in one-shot mode (closing at end-of-stored-events): completed read with a populated snapshot, completed read with an empty snapshot, completed read with an absent snapshot, and incomplete/failed read due to relay refusal (`CLOSED` with reason) or connection failure;
  - in ongoing live mode: initial catch-up before EOSE, live updates and deletions after EOSE, relay refusal (`CLOSED` with reason), and relay disconnection/reconnection (including EOSE resetting during reconnect catch-up) separately from any previously received snapshot.
- **FR-010**: Cross-platform Swift bindings (projected via UniFFI) MUST expose all three per-relay state reads (`metadata`, `admins`, `members`) with their decoded fields/entries, `event_id`, and `relay_pubkey`, AND MUST expose their subscription lifecycle controls and reactive push-based visibility into relay request progress, refusal status/reason, EOSE/backfill completion, and relay connection state so native Apple applications can distinguish present empty state, confirmed absent state, populated state, and refused/disconnected/reconnecting state with zero client-side polling.
- **FR-011**: All public group state types introduced or updated in `fava-simple-groups` MUST follow the `SimpleGroup*` naming convention and MUST NOT use `"Evidence"` in any type name.
- **FR-012**: Existing group operations — metadata editing from a decoded metadata snapshot, single-relay group discovery (`simple_groups_on`), reverse admin/member discovery (`simple_groups_admined_by`, `simple_groups_membered_by`), and attributed metadata enrichment (`with_metadata`) — MUST remain functional with the updated metadata snapshot. All in-repository consumers (`fava-repl`, `examples/fava-groups`, documentation, and specifications) MUST be updated in the same change to use the per-relay state-read surface.

### Key Entities

- **Group Handle (`SimpleGroup`)**: A NIP-29 group identified by a non-empty group ID and an ordered non-empty list of selected relay URLs; provides per-relay state reads for metadata, administrators, and members.
- **Per-Relay State Read**: A lazy read description bound to one selected relay URL and one NIP-29 state kind (`39000`, `39001`, or `39002`); accepts standard pre-start options (such as cache bypass, close-on-EOSE, and session) and, once started, provides both a live optional state snapshot and reactive lifecycle/progress status.
- **Group Metadata Snapshot (`SimpleGroupMetadata`)**: The decoded state of a relay's newest kind `39000` event for a group, containing `event_id`, `relay_pubkey`, group ID, display attributes (name, picture, banner, about), visibility/access flags (private, restricted, hidden, closed, livekit), supported kinds, hierarchy (parent, ordered children), and all original raw tags.
- **Group Administrators Snapshot (`SimpleGroup*` admins snapshot)**: The decoded state of a relay's newest kind `39001` event for a group, containing `event_id`, `relay_pubkey`, and the ordered list of decoded administrators (`SimpleGroupAdmin`, each with a public key and ordered non-empty role labels).
- **Group Members Snapshot (`SimpleGroup*` members snapshot)**: The decoded state of a relay's newest kind `39002` event for a group, containing `event_id`, `relay_pubkey`, and the ordered list of decoded member public keys.
- **Subscription Lifecycle & Relay Progress**: Reactive status owned by `fava-subscriptions` and the relay layer describing one-shot completion (backfill), per-relay request state (pending, active, or refused with reason), EOSE catch-up state, and relay connection/disconnection/reconnection status.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of the four NIP-29 state-read outcomes — populated state (with authorizing event identity, relay signer, and decoded entries/fields), present empty state at EOSE, confirmed absent state at EOSE, and relay refusal or connection failure — produce distinct, unambiguous observable results for `metadata`, `admins`, and `members` in both one-shot and ongoing live modes.
- **SC-002**: 100% of returned state snapshots across all three state kinds (`metadata`, `admins`, `members`) retain both `event_id` and `relay_pubkey`, enabling authorizing event journaling with zero secondary subscriptions.
- **SC-003**: 100% of both blocked consumer workflows — automated daemon group bootstrap plus pre-publish membership verification (TTS29) and continuous live roster/administrator monitoring with last-known separation (`infra-monitor`) — can be built directly on `fava-simple-groups` with zero hand-rolled NIP-29 state filters or `p`-tag/role parsers in application code.
- **SC-004**: On multi-relay groups, 100% of selected relays expose independent per-relay state reads for `metadata`, `admins`, and `members` in supplied relay order with zero cross-relay flattening, and zero legacy group-wide metadata or flattened item-set admin/member read paths remain.
- **SC-005**: Native Apple application consumers achieve 100% behavioral parity with core consumers across all three per-relay state reads (`metadata`, `admins`, `members`) and reactive subscription lifecycle/progress visibility (distinguishing populated, present empty, confirmed absent, refused, and disconnected/reconnecting states) using push-based notifications with zero client-side polling.
- **SC-006**: 100% of in-repository consumers (`fava-repl` and `examples/fava-groups`) operate cleanly on the new per-relay state-read surface with zero broken workflows and zero compatibility shims.

## Assumptions

- **Single newest event per `(relay, group)` per state kind**: Governed directly by the owner's locked ruling (`"it's ok; we dont need to defend from the relay sending different events for the same group id with different pubkeys; this is a yagni defense -- nip29 already trusts the relay so this is useless"`). Standard NIP-29 relays publish authoritative group state per `(relay, group)` without requiring multi-signer unioning.
- **Entry ordering within a single state event**: Following `fava-simple-groups`'s lenient decoding rules, valid `p` entries in a kind `39001` or `39002` event are preserved in their decoded tag order without adding extra deduplication or over-validation.
- **Existing discovery helpers remain decoupled**: Reverse discovery queries (`simple_groups_admined_by` and `simple_groups_membered_by`) serve a separate cross-group discovery job and remain out of scope for behavioral changes beyond staying compatible with the crate. Single-relay metadata discovery (`simple_groups_on`) continues to expose discovered group metadata with its relay signer and event identity.
- **Deferred core storage behavior remains out of scope**: Per-relay retention of divergent replaceable versions signed by the *same* key across multiple relays remains deferred in `fava-events` and is explicitly out of scope for this feature.
- **No speculative NIP-29 state kinds or references**: Readers for deferred NIP-29 state kinds (roles `39003`, participants `39004`, pins `39005`) and shareable NIP-19 group references remain out of scope.
- **Ownership boundary for lifecycle and reconciliation**: `fava`, `fava-subscriptions`, and the relay layer continue to own request progress, EOSE, `CLOSED` handling, reconnect catch-up, and connection status; `fava-simple-groups` exposes those native signals without duplicating timeout, retry, or last-known state machines.
- **No backwards-compatibility constraint**: `fava2` has no external third-party consumers; replacing the previous group-wide `metadata` and flattened `admins`/`members` reads cleanly across in-repository callers is required.
