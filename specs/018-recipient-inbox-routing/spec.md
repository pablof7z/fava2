# Feature Specification: Publication Recipient Inbox Routing

- **Feature Branch**: `018-recipient-inbox-routing`
- **Created**: 2026-12-03
- **Status**: Draft
- **Audit Reference**: [NMP vs `fava2` Architectural Audit](../../docs/notes/nmp-audit/README.md) (Part 4 verification log — extracted from `006-outbox-router-correctness` Slice 2)
- **Specs Affected**: [`docs/specs/routing.md`](../../docs/specs/routing.md)

## Problem & Goal

`fava-routing::recipients(event)` currently extracts every lowercase `"p"` tag from an event regardless of event kind or recipient count, and never inspects uppercase `"P"` tags. Because both `fava-router-outbox` and `fava-router-fallback` depend on `fava_routing::recipients` to discover publication recipients, two verified bugs affect every routed publication:

1. **List and high-fan-out `p`-tag inbox storms on publish**: Publishing a 500-follow `kind:3` contact list or a `kind:10000..=19999` list spawns 500 cache-only subscriptions and tasks in `fava-router-outbox`, queries indexers for all 500 pubkeys, routes the list to 500 recipients' read relays, and triggers `fava-router-fallback` for every uncovered `p` tag. Similarly, non-list events with many `p` tags fan out to every tagged recipient's inbox relays.
2. **Nested NIP-22 replies miss the root author's inbox**: `fava-event-builder`'s NIP-22 reply builder puts the root author exclusively in uppercase `"P"` on nested `kind:1111` (`KIND_COMMENT`) events, so `fava_routing::recipients` omits the root author and neither `fava-router-outbox` nor `fava-router-fallback` routes the reply to the root author's inbox relays.

Following the user's 2026-12-03 ruling (`docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/routing.md` A36–A38), this feature updates `fava_routing::recipients` as the single owner of publication recipient selection:

- Exclude `kind:3` (`KIND_CONTACT_LIST`) and replaceable list kinds `10_000..=19_999` regardless of `p`-tag count.
- On `kind:1111` (`KIND_COMMENT`) only, include valid hex pubkeys from uppercase `"P"` tags alongside lowercase `"p"` tags; ignore uppercase `"P"` on all other kinds.
- Count distinct valid recipient pubkeys; allow fewer than 5 (`< 5`, at most 4) and return an empty set when 5 or more (`>= 5`) distinct valid recipients are present.

### Out of Scope

- **Strict bottom-up runtime DAG (`RouterContext`, `AuthContext`)**: Landed in [`016-router-context-dag`](../016-router-context-dag/spec.md).
- **`fava-router-outbox` cache backfill, LRU active-route pinning, live kind-10002 replacement, `RelayList::parse` dedup, and indexer `CLOSED` vs `EOSE`**: Tracked separately in [`006-outbox-router-correctness`](../006-outbox-router-correctness/spec.md).
- **`#p`-only read `Destination.covers` handoff and limited-filter narrowing**: Tracked separately in [`019-read-narrowing-and-fallback`](../019-read-narrowing-and-fallback/spec.md).
- **Restoring `fava-router-hints` (including NIP-22 `"E"` / `"A"` relay hints)**: Tracked separately in [`007-restore-router-hints`](../007-restore-router-hints/spec.md).

## User Scenarios & Testing

### User Story 1 — Exclude List Kinds and High-Fan-Out Events from Recipient Inbox Routing (Priority: P1)

When an application publishes a `kind:3` contact list, any `kind:10000..=19999` replaceable list, or any non-list event carrying 5 or more (`>= 5`) distinct valid recipient pubkeys, `fava-routing::recipients` returns an empty set so neither `fava-router-outbox` nor `fava-router-fallback` looks up or routes to recipients' inbox relays. Non-list events with 1 to 4 (`< 5`) distinct valid recipient pubkeys continue routing to all of those recipients' inbox relays.

**Why this priority**: Publishing a 500-follow contact list currently causes a 500-pubkey indexer query and task storm in `fava-router-outbox` and floods `fava-router-fallback`.

**Independent Test**: Unit-test `fava_routing::recipients` on `kind:3`, `kind:10000`/`10002`/`19999`, and `kind:1` with 4 vs 5 distinct valid `p` tags (plus duplicate and malformed `p` tags), and integration-test publication routing through `fava-router-outbox` and `fava-router-fallback`.

**Acceptance Scenarios**:

1. **Given** a `kind:3` (`KIND_CONTACT_LIST`) event or any `kind:10000..=19999` event carrying 1 or more valid `p` tags, **When** routed for publication through `fava-router-outbox` and `fava-router-fallback`, **Then** `fava_routing::recipients` returns an empty set, `fava-router-outbox` spawns zero recipient indexer lookups (routing only to the author's write relays and configured indexers), and `fava-router-fallback` stays silent once the author's write relays are covered.
2. **Given** a `kind:1` event with 4 distinct valid `p` tags, **When** `fava_routing::recipients(&event)` is called, **Then** all 4 pubkeys are returned.
3. **Given** a `kind:1` event with 5 distinct valid `p` tags, **When** `fava_routing::recipients(&event)` is called, **Then** an empty set is returned, `fava-router-outbox` spawns zero recipient lookups, and `fava-router-fallback` stays silent once the author is covered.
4. **Given** a `kind:1` event with 5 duplicate `["p", alice]` tags plus malformed `["p", "invalid"]` and `["p"]` tags, **When** `fava_routing::recipients(&event)` is called, **Then** only distinct valid pubkeys are counted (`1 < 5`) and `{alice}` is returned.

---

### User Story 2 — Route Nested NIP-22 Comments to Root Authors via Uppercase `"P"` Tags (Priority: P1)

When an application publishes a `kind:1111` (`KIND_COMMENT`) NIP-22 reply carrying an uppercase `"P"` tag (root author) alongside lowercase `"p"` tags (parent/mentioned authors), `fava-routing::recipients` includes valid hex pubkeys from `"P"` and `"p"` together under the same `< 5` distinct recipient limit, while ignoring uppercase `"P"` on all other event kinds.

**Why this priority**: Nested NIP-22 replies generated by `fava-event-builder` place the root author exclusively in `"P"` and currently never reach the root author's inbox relays.

**Independent Test**: Unit-test `fava_routing::recipients` with `kind:1111` carrying `"P"` + `"p"` (combined distinct counts 2, 4, and 5; duplicate `"P"`/`"p"` for the same pubkey) and with non-comment kinds (`kind:1`, `kind:9735`) carrying `"P"`, plus publication routing tests in `fava-router-outbox` and `fava-router-fallback`.

**Acceptance Scenarios**:

1. **Given** a `kind:1111` (`KIND_COMMENT`) event carrying `["P", root_author]` and `["p", parent_author]` (fewer than 5 combined distinct valid pubkeys), **When** `fava_routing::recipients(&event)` is called, **Then** both `root_author` and `parent_author` are returned, and `fava-router-outbox` / `fava-router-fallback` route to both recipients' inboxes.
2. **Given** a `kind:1111` event carrying `["P", root_author]` plus 4 additional distinct valid lowercase `"p"` tags (5 combined distinct recipients), **When** `fava_routing::recipients(&event)` is called, **Then** an empty set is returned.
3. **Given** a `kind:1111` event carrying `["P", root_author]`, `["p", root_author]` (same pubkey), and 3 additional distinct lowercase `"p"` tags (4 distinct recipients total), **When** `fava_routing::recipients(&event)` is called, **Then** all 4 distinct pubkeys are returned.
4. **Given** a `kind:1` text note or `kind:9735` zap receipt carrying `["P", sender]`, **When** `fava_routing::recipients(&event)` is called, **Then** uppercase `"P"` is ignored and `sender` is not returned.

---

### Edge Cases

- **Duplicate tags for the same pubkey**: 5 identical `["p", alice]` tags (or matching `["P", alice]` + `["p", alice]` on `kind:1111`) represent 1 distinct recipient (`< 5`), so Alice is still returned.
- **Malformed tag values**: `["p"]`, `["p", "invalid"]`, or `["P", "not-hex"]` fail `PublicKey::from_hex` and do not count toward the `>= 5` threshold (`docs/specs/routing.md` A37).
- **Boundary kinds around `10_000..=19_999`**: `kind:9999` and `kind:20000` are **not** excluded by the replaceable list range (`10_000..=19_999`), whereas `kind:10000`, `kind:10002`, and `kind:19999` are excluded.
- **Author also tagged in `"p"`**: `fava_routing::recipients` operates solely on the event's recipient tags (it does not exclude `event.pubkey`); `fava-router-outbox` and `fava-router-fallback` continue routing the author's own write relays independently of `recipients(&event)`.

## Requirements

### Functional Requirements

- **FR-001**: `fava_routing::recipients(event)` MUST return an empty `BTreeSet<PublicKey>` when `event.kind == KIND_CONTACT_LIST` (`3`) or `(10_000..=19_999).contains(&event.kind)` (`docs/specs/routing.md` A36).
- **FR-002**: `fava_routing::recipients(event)` MUST collect distinct valid hex `PublicKey` values from lowercase `"p"` tags and, when and only when `event.kind == KIND_COMMENT` (`1111`), from uppercase `"P"` tags as well (`docs/specs/routing.md` A38). All other kinds MUST ignore uppercase `"P"` tags.
- **FR-003**: `fava_routing::recipients(event)` MUST return an empty `BTreeSet<PublicKey>` when the combined deduplicated set of valid recipient pubkeys contains 5 or more entries (`len() >= 5`; at most 4 allowed) (`docs/specs/routing.md` A37).
- **FR-004**: `fava-router-outbox` and `fava-router-fallback` MUST automatically honor FR-001 through FR-003 through `fava_routing::recipients` without duplicating recipient-gating logic.

### Key Entities

- **`fava_routing::recipients`** (`crates/fava-routing/src/lib.rs`): Single owner of publication recipient extraction, governed by `MAX_INBOX_RECIPIENTS = 4` (`< 5` distinct valid pubkeys allowed).

## Success Criteria

- **SC-001**: Publishing a `kind:3` or `kind:10000..=19999` event with `p` tags, or a `kind:1` event with `>= 5` distinct valid `p` tags, produces an empty `recipients(&event)`, spawns zero recipient indexer lookups in `fava-router-outbox`, and produces zero recipient fallback destinations in `fava-router-fallback` once the author is covered.
- **SC-002**: A `kind:1` event with 4 distinct valid `p` tags routes to all 4 recipients, and a `kind:1111` comment with `< 5` combined distinct `"P"` + `"p"` recipients routes to both `"P"` and `"p"` recipients (while `>= 5` combined returns empty and non-`1111` kinds ignore `"P"`).
- **SC-003**: `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` and `tools/bazelw test //crates/fava-routing/... //crates/routers/outbox/... //crates/routers/fallback/...` pass cleanly, and `docs/specs/routing.md` marks A36–A38 built and removes the unmet recipient-gating bullet.
