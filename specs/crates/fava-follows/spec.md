# Feature Specification: `fava-follows`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-follows`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, raw Claude session JSONLs `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74.jsonl`, `8e21731b-60c2-40e5-b578-f0480060d412.jsonl`, and `d79e31a4-8ffd-46b9-962f-8ad96cbc2317.jsonl`, plus `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-follows` is the NIP-02 contact-list crate: it interprets kind-3 contact-list events as live sets of followed public keys and edits kind-3 drafts on top of `fava-nip51`.

- **Owns**:
  - `FavaFollows::follows(&self, authors: impl Values<PublicKey>) -> LiveQuery<PublicKey>`: reactive kind-3 DSL built directly over `fava`'s `SubscribeBuilder::flat_map(followed_keys)`, composing into `Filter::authors(fava.follows(...))` or `.start()`ed to observe the live set, accepting fixed keys, live values (such as `fava.current_pubkey()`), or nested queries, with no relay settings of its own.
  - `followed_keys(&Event) -> Vec<PublicKey>`: pure kind-3 decoder extracting readable `p` rows in order while skipping non-kind-3 events, non-`p` tags, and malformed `p` tags.
  - `FollowList`: typed kind-3 draft built on `fava-nip51::List`, implementing `EventBuilderExt`, `From<&Event>`, `From<Event>`, and `Into<EventBuilder>` (`fava.publish(list)`), providing `FollowList::new()`, `.follow(key)`, and `.unfollow(key)` while preserving relay hints, petnames, unknown/malformed tags, tag order, and event content.
- **Does NOT own**:
  - Event verification, storage, relay connections, routing, signing, author pinning, or publication delivery/lifecycles (`fava`, `fava-events`, `fava-event-store`, `fava-publications`, `fava-signer`, `fava-routing`).
  - Generic NIP-51 list semantics (`fava-nip51`) or event-builder setters/finalization (`fava-event-builder`).
  - Kind-agnostic nested-query execution, refiltering, replacement, or teardown (`fava`, `fava-observations`).
  - Relay settings on `follows(...)` — the outer subscription or routing supplies them.
  - Startup materializer registration, semantic operation logs, automatic rebasing onto newer remote lists, encryption (kind 3 is public-only), or bespoke error/availability wrapper types.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-06-19 13:03 | `digdig` `11277/transcript^4`, `^8`, `^10` (`e6b44a84-8cfc-48b2-863a-58382398b5df`) | `nmp` | Offline kind-3 edits reflect immediately via local cache; apps ask for events by the current user's follows without passing a static list so new kind-3 events from another device recompile automatically; follow state reacts identically to in-app and outside follows. |
| 2026-07-13 05:11 | Codex `019f5703-cb80-7b81-9d6e-95a7d708057a` (`docs/specs/protocols.md` L19) | `nmp` | Simple follow action belongs in the library, not UI button code (open gap for one-call DX). |
| 2026-08-12 09:35 | `digdig` `17599/transcript^288` (`019ff524-d366-7402-9195-71d530f8ebb8`) | `nmp` | Follow/unfollow builds on the shared list primitive (no encryption if kind 3 does not support it); offline follow shows immediately in the app's follow list; rebasing later superseded 2026-09-04. |
| 2026-08-13 13:05 | `digdig` `17539/transcript^12930` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | Floated signing time vs `best-known version + 1` for replaceable `created_at` (flagged gap; `docs/specs/protocols.md` A5 later withdrew the `fava-follows`-only stamp). |
| 2026-08-14 07:02 | `digdig` `17748/transcript^2017` (`019ffd16-bba9-78e0-a3b3-3cca78affd60`) | `nmp` | Creating the first contact list when none exists starts from an empty event and adds `["p", ...]` on top. |
| 2026-08-15 07:01 | `digdig` `17736/transcript^40900` (`019ffcc9-3998-74f0-871d-50085de385d7`) | `nmp` | Adding a follow to an existing kind-3 is pushing a `p` tag onto the array, not spawning an OS thread. |
| 2026-08-17 21:24–21:34 | Claude `1a41c8d1-2303-4932-9eb3-76e98c9f111d` (`docs/specs/protocols.md` L135–140) | `nmp` | Protocol crates must not determine the author themselves and must expose a construct-only primitive that returns the event draft without forcing publish. |
| 2026-08-23 21:34 | `digdig` `1911/transcript^448` (`01a03010-045c-7aeb-b3c1-9c0876893281`) | `fava-old` | Rejected `ContactListError` (generic event errors belong lower) and banned `"Evidence"` as a name anywhere. |
| 2026-08-24 22:30 | `digdig` `1911/transcript^2694`, `^7068` (`01a03010-045c-7aeb-b3c1-9c0876893281`) | `fava-old` | Standardized on `FollowList` (not `ContactList`) and confirmed `Evidence` is banned everywhere. |
| 2026-08-25 15:48 | `digdig` `1911/transcript^4634` (`01a03010-045c-7aeb-b3c1-9c0876893281`) | `fava-old` | Anything requiring an app to call `.materializers` is a failure. |
| 2026-08-29 23:54 | Claude `d65dca15-449d-4cab-9ad6-91d637f1120a` (`docs/specs/protocols.md` L749) | `fava-old` | NIP-02 builders must not pin the author. |
| 2026-09-03 08:14 | Claude archive `6f0b5ae4` L2351 | `fava-old` | Under-validate broken kind-3 events: `fava-follows` reads valid `p` pubkeys, ignores malformed/unknown tags (e.g. `["chocolate is nice!"]`, `["p", "relay1.com"]`), and preserves unknown/broken tags and content (`"I like fruit"`) as-is when appending a new `p` tag. |
| 2026-09-04 14:48 | `digdig` `1153/transcript^5617` (`01a066cf-9f98-747f-ae32-3cbf0abe7980`) | `fava-new` | **Supersedes 2026-08-12 rebasing**: construct edits on top of the best-known version at publish time; no automatic rebasing. |
| 2026-09-07 09:48 | `digdig` `1165/transcript^394` (`01a07702-4d7e-749b-8a2d-d4933d976e56`) | `fava-new` | Reactive queries support multiple follow sources in `authors` (e.g. current pubkey and another pubkey). |
| 2026-09-10 08:57 | Codex `01a084f9-a50f-7081-bf8f-e82609065468` (`docs/specs/protocols.md` L372) | `fava-new` | Outer subscription settings (relays, cache, session) apply to nested `follows` queries inside `subscribe`. |
| 2026-09-10 21:02 | `digdig` `794/transcript^3593` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | A subscription with `authors(follows)` updates automatically when a new person is followed. |
| 2026-10-07 | `digdig` `10090/transcript^3` | `fava-new` | Killed semantic-operation machinery outright ("way too soon to have that complex machinery"). |
| 2026-11-02 09:53–12:01 | `digdig` `48994/transcript^9`, `^119`, `^254`, `^511`, `^2052` | `fava-new` | Reactive feed of follows updates on follow, unfollow, account switch, and outside follows; `follows` has no relay settings of its own; flagged follow-list write DSL as still needing a cleaner one-call form. |
| 2026-11-02 11:56 | `digdig` `48997/transcript^572` (`7d04c8c2-9847-46b1-ab8c-cb7172c43e75`) | `fava-new` | Typed lists wrap `fava-nip51::List` on top of `EventBuilder` (`EventBuilderExt`) and publish via `fava.publish(list)`. |
| 2026-11-03 19:14–19:19 | Claude archive `8e21731b` L11, L96 | `fava-new` | Nested reactive subscription filtering (`authors: <kind:3 of current_pubkey>`) lives at the primitive level (`fava`'s `LiveQuery` / `flat_map`), and `fava-follows` is a thin DSL on top of it. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-follows/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Build and edit a NIP-02 `FollowList` without losing existing data (Priority: P1)

A caller creates a brand-new kind-3 contact list when none exists, or starts a `FollowList` from an existing kind-3 event, follows and unfollows public keys using `fava-nip51` semantics and `EventBuilderExt` setters, and finalizes/publishes it directly as an `EventBuilder` without pinning an author early and without dropping relay hints, petnames, malformed `p` tags, unknown tags, tag order, or content.

**Why this priority**: Kind-3 contact lists on Nostr carry arbitrary legacy content, relay hints, petnames, and malformed tags from other clients; lossless editing on top of `fava-nip51` and `EventBuilder` is the core write contract of `fava-follows`.

**Independent Test**: Construct `FollowList::new()` and `FollowList::from(&event)` with realistic annotated and malformed tags plus non-empty content, apply `.follow(...)` and `.unfollow(...)`, finalize via `EventBuilder::from(list)`, and inspect resulting kind, metadata, content, tags, and `followed_keys(&event)`.

**Acceptance Scenarios** (`crates/fava-follows/tests/features/follow_list.feature`):

1. **Given** an empty follow list, **When** it follows `bob` and `carol`, sets its creation time to `1000`, and finalizes for `alice`, **Then** finalizing succeeds with kind `3`, creation time `1000`, empty content, tags `["p", "{bob}"]` and `["p", "{carol}"]`, and `followed_keys` returns `bob`, `carol`. *(Maps to `FR-001`, `FR-002`)*
2. **Given** an existing kind-3 contact list by `alice` at creation time `1000` with content `"I like fruit"` and tags `["p", "{bob}", "wss://relay1.example", "bobby"]`, `["chocolate is nice!"]`, `["p", "relay1.com"]`, and `["p", "{carol}"]`, **When** `followed_keys` reads that event, **Then** it returns `bob`, `carol`; **When** a follow list starts from that event, follows `dave`, and finalizes for `alice`, **Then** the finalized event has kind `3`, a new id and creation time distinct from the original event, preserves content `"I like fruit"`, and keeps every original tag (hint, petname, unknown tag, malformed `p` tag) in order with `["p", "{dave}"]` appended at the end. *(Maps to `FR-003`, `FR-004`)*
3. **Given** an existing kind-3 contact list by `alice` with content `"I like fruit"` and tags `["p", "{bob}", "wss://relay1.example", "bobby"]`, `["chocolate is nice!"]`, `["p", "relay1.com"]`, and `["p", "{carol}", "wss://relay2.example", "carrie"]`, **When** a follow list starts from that event, unfollows `bob`, and finalizes for `alice`, **Then** the finalized event removes `bob`'s hinted/petnamed `p` row, preserves `"I like fruit"`, `"chocolate is nice!"`, `["p", "relay1.com"]`, and `carol`'s hinted/petnamed row, and `followed_keys` returns `carol`. *(Maps to `FR-003`, `FR-004`)*
4. **Given** an existing kind-3 contact list by `alice` with content `"notes"` and tag `["p", "{bob}", "wss://relay1.example", "bobby"]`, **When** a follow list starts from that event, follows `bob`, follows `carol`, and finalizes for `alice`, **Then** `bob`'s existing hinted/petnamed row stays untouched without duplication, `["p", "{carol}"]` is appended, and content `"notes"` is preserved. *(Maps to `FR-002`, `FR-003`)*
5. **Given** an existing kind-1 event by `alice` with tag `["p", "{bob}"]`, **When** `followed_keys` reads that event, **Then** it returns no keys. *(Maps to `FR-004`)*

---

### User Story 2 - Observe live follows and compose `fava.follows(...)` into reactive `Filter::authors` (Priority: P1)

An app reads a live set of followed public keys via `fava.follows(authors)` (accepting fixed keys, multiple authors, or `fava.current_pubkey()`) and plugs that `LiveQuery<PublicKey>` directly into `Filter::new().kinds(...).authors(fava.follows(...))`, reacting automatically to offline/local follows, unfollows, account switches, logout, and newer kind-3 events arriving from outside the app on the outer subscription's relays.

**Why this priority**: Reactive filter composition (`Filter::authors(fava.follows(fava.current_pubkey()))`) is Pablo's signature motivation for `fava-follows` and `fava`'s `LiveQuery` primitive.

**Independent Test**: Run `Fava` with an in-memory event store and `MockTransport`, publish contact lists and notes, observe `fava.follows(...)` directly and inside `Filter::authors(...)`, mutate follows locally, switch/log out accounts, and push a newer kind-3 event from a mock relay.

**Acceptance Scenarios** (`crates/fava-follows/tests/features/reactive_follows.feature`):

1. **Given** an offline `Fava` instance with no relays, **When** `alice` logs in, publishes a kind-10000 event tagging `carol`, publishes a `FollowList` following `bob` plus malformed `["p", "not-hex"]`, and starts `fava.follows(alice)`, **Then** the live follow set immediately contains only `bob`. *(Maps to `FR-005`, `FR-007`)*
2. **Given** an offline `Fava` instance with kind-1 notes by `bob`, `carol`, and `dave`, **When** `alice` logs in and subscribes to kind-1 notes with `Filter::new().kinds(1).authors(fava.follows(fava.current_pubkey()))`, and publishes her follow list following `bob`, **Then** the subscribed notes select `bob`'s note; **When** `alice` edits and publishes her follow list to unfollow `bob` and follow `carol`, **Then** the subscribed notes update to select only `carol`'s note; **When** `dave` has a follow list following `bob` and logs in as the current account, **Then** the subscribed notes update to select `bob`'s note. *(Maps to `FR-005`, `FR-006`)*
3. **Given** a `Fava` instance connected to a mock relay holding notes by `bob` and `carol`, **When** `alice` logs in, starts a kind-1 note subscription with `Filter::new().kinds(1).authors(fava.follows(fava.current_pubkey()))` restricted to that relay, and publishes a kind-3 list following `bob` at creation time `1000`, **Then** the subscribed notes select `bob`'s note; **When** another device pushes a newer signed kind-3 event for `alice` at creation time `1005` following `bob` and `carol` onto that relay, **Then** the subscribed notes automatically expand to include both `bob`'s and `carol`'s notes without the app taking any action. *(Maps to `FR-006`, `FR-008`)*
4. **Given** an offline `Fava` instance where `alice` follows `bob` and `carol` follows `dave`, **When** we start `fava.follows([alice, carol])`, **Then** the live follow set contains `bob` and `dave`; **When** `alice` logs in, starts `fava.follows(fava.current_pubkey())`, and then logs out, **Then** the live follow set becomes empty. *(Maps to `FR-005`, `FR-006`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (First follow list from scratch)**: `FollowList::new()` MUST start an empty kind-3 contact-list draft so creating a user's first follow list adds `["p", key]` rows onto an empty event without pinning an author.
  - Verbatim quotes:
    > "just an empty event (i.e. in the case of a .follow() it's just a new "add [ "p", .... ]" on top of an empty set) -- obviously that's encoded by the nip02 crate (i.e. each crate decides what "theres no event yet, add "follow \<pubkey>" to that""
    *(2026-08-14 07:02 UTC, `digdig` `17748/transcript^2017`)*
    > "None of they should pin the author; at least I don’t think either should do that. Is there a reason they are pinning the author explicitly?"
    *(2026-08-29 23:54 UTC, Claude `d65dca15-449d-4cab-9ad6-91d637f1120a`, `docs/specs/protocols.md` L749)*

- **FR-002 (`FollowList` wraps `fava-nip51::List` and `EventBuilder` via `EventBuilderExt`)**: `FollowList` MUST use the `FollowList` name, build on `fava-nip51::List` and `EventBuilder` (`EventBuilderExt`), expose `.follow(key)` and `.unfollow(key)` as public list edits (no encryption on kind 3), inherit `EventBuilderExt` setters (e.g. `created_at`), and convert into an `EventBuilder` so `fava.publish(list)` accepts it without `fava` knowing about `FollowList`.
  - Verbatim quotes:
    > "FollowList sounds better to me, if we go that route we should use that term consistenly instead of “Contact List""
    *(2026-08-24 22:30 UTC, `digdig` `1911/transcript^2694`)*
    > "the same primitive should be what following/unfollowing is baked on?
    > followList = whatever_I_use_to_get_the_follow_list
    > followList.follow(\<pubkey>, encrypted=true) /// I actually don't remembmer if kind:3 supports encryption or not, check; if it doesn't, don't add it)."
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`)*
    > "I don't want fava.publish to explicitly require knowing about profile or followlist or anything based on event builder; how do we do this properly?"
    *(2026-11-05 20:22 UTC, Claude archive `9417d933` line 516)*
    > "and yes, I would imagine this stuff to be built on top of event builder so it inherits all the properties like finalize and whatever else it needs; is that possible?"
    *(2026-11-02 11:56 UTC, `digdig` `48997/transcript^572`)*

- **FR-003 (Lossless editing on top of an existing kind-3 event)**: `FollowList::from(&event)` MUST build on the caller-supplied best-known event without rebasing, leaving `id`, `pubkey`, `created_at`, and `sig` unset; `.follow(key)` MUST append `["p", key]` without duplicating an existing row for `key` (keeping existing relay hints and petnames intact), `.unfollow(key)` MUST remove every `p` row for `key` (including hinted/petnamed rows), and both MUST preserve all unrelated tags, malformed tags, tag order, and event content byte for byte.
  - Verbatim quotes:
    > "if a kind:3 has tags [ ["p", "pubkey"], [ "chocolate is nice!" ], [ "p", "relay1.com" ], [ "p", "pubkey2" ] ] and content "I like fruit", if we need to read from the crate that implements support for follows (fava-follows) the list of pubkeys followed by that event we would see "pubkey", "pubkey2"; if we need to add a new puybkey3 we would write the event as-is, with all the stuff we don't understand or that is broken and just append the pubkey3 p-tag."
    *(2026-09-03 08:14 UTC, Claude archive `6f0b5ae4` L2351)*
    > "the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate -- we can just construct the event change on top of the best-known version at the time of publishing and hope for the best"
    *(2026-09-04 14:48 UTC, `digdig` `1153/transcript^5617`)*
    > "reconciling an existing kind:3 with adding a follow (i.e. a new p-tag) is literaly not more than pushing a fucking new item into an array and perhaps walking the previous array or something; spawning an os thread for what should basically be a existingTags.push(...) IS FUCKING RETARDED!"
    *(2026-08-15 07:01 UTC, `digdig` `17736/transcript^40900`)*

- **FR-004 (Permissive kind-3 decoding via `followed_keys`)**: `followed_keys(&Event)` MUST decode only kind-3 events (returning empty for any other kind), extracting valid `p`-tag public keys in order while silently skipping non-`p` tags and malformed `p` tags without rejecting the event.
  - Verbatim quotes:
    > "validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them (i.e. if a kind:3 has tags [ ["p", "pubkey"], [ "chocolate is nice!" ], [ "p", "relay1.com" ], [ "p", "pubkey2" ] ] and content "I like fruit", if we need to read from the crate that implements support for follows (fava-follows) the list of pubkeys followed by that event we would see "pubkey", "pubkey2""
    *(2026-09-03 08:14 UTC, Claude archive `6f0b5ae4` L2351)*
    > "ContactListError is absolutely retarded: \"A typed refusal for an invalid event-level boundary before NIP-02 row decoding begins.\""
    *(2026-08-23 21:34 UTC, `digdig` `1911/transcript^448`)*

- **FR-005 (Reactive `fava.follows(authors)` DSL over `fava`'s `LiveQuery` primitive)**: `fava.follows(authors)` MUST be a thin DSL over `fava`'s nested-query primitive (`fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(authors)).flat_map(followed_keys)`), returning `LiveQuery<PublicKey>`, accepting fixed keys, multiple authors, or live values such as `fava.current_pubkey()`, and carrying no relay settings of its own.
  - Verbatim quotes:
    > "this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!"
    *(2026-11-03 19:19 UTC, Claude archive `8e21731b` L96)*
    > "about fava-follows: follows shouldn't have its own relay settings"
    *(2026-11-02, `digdig` `48994/transcript^511`)*
    > "and this DSL still allows for the reactive queries pattern, right?
    > let sub = fava.subscribe(fava.query().kinds([1], authors: [ nip02::follows_of(fava.currentPubkey()), nip02::follows_of('someotherpubkey') ])"
    *(2026-09-07 09:48 UTC, `digdig` `1165/transcript^394`)*

- **FR-006 (Composing `fava.follows(...)` into `Filter::authors` with reactive updates)**: Passing `fava.follows(...)` into `Filter::authors(...)` MUST run the nested kind-3 subscription under the outer subscription's settings and automatically update the outer subscription whenever the followed set changes (new follow, unfollow, account switch, or logout).
  - Verbatim quotes:
    > "do we support something like the original idea I had of doing like:
    > fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > })
    > where current_pubkey is a reactive value that holds the currently logged in user in fava
    > (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes
    > (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes"
    *(2026-11-03 19:14 UTC, Claude archive `8e21731b` L11)*
    > "that's a lot of boilerplate...
    > I wish it were something more like
    > follows = follows(&scope, scope.current_account) // scope.current_account is a live query such that if I change the currently logged-in account it would use that account
    > feed = Feed::new(fava.subscribe({ kinds:[1], authors: follows))"
    *(2026-11-02, `digdig` `48994/transcript^119`)*
    > "fava.scoped({ with_account: bob, use_cache: true, use_relays: true, relays: [relay1, relay2] }).subscribe(fava.query({ kinds:[0], authors: [fava_nip02::follows_for(bob)] }) (this scope applies to the two fava.queries inside the subscribe (i.e. fava.query kinds:0 and fava_nip02::follows_for."
    *(2026-09-10 08:57 UTC, Codex `01a084f9-a50f-7081-bf8f-e82609065468`, `docs/specs/protocols.md` L372)*

- **FR-007 (Offline-first visibility of published follow lists)**: Publishing a `FollowList` offline (with no relays) MUST immediately reflect the new followed keys in `fava.follows(...)` and composed subscriptions via the local cache.
  - Verbatim quotes:
    > "Obviously, while the app is offline, if I tap \"follow\", the kind:3 that the app sees (while offline) is the current kind:3 with the new followed pubkey, for the entire app that kind:3 with the new followed pubkey is the best version of that event"
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`)*
    > "and very important: given the offline-first doctrine, even if the kind:3 couldn't be published anywhere, the \"follow\" even state change should be reflected immediately by the mere fact that the local cache stores the signed event"
    *(2026-06-19 13:03 UTC, `digdig` `11277/transcript^4`)*

- **FR-008 (Reacting to outside follows from other devices/apps)**: When a newer kind-3 event for a watched author arrives from a relay watched by the subscription, `fava.follows(...)` and any subscription composed with `Filter::authors(fava.follows(...))` MUST automatically reflect the updated follow set identically to an in-app follow.
  - Verbatim quotes:
    > "What if alice follows someone outside of the app? We should react to outside follows too"
    *(2026-11-02 12:01 UTC, `digdig` `48994/transcript^254`)*
    > "if a new kind:3 from the user is signed in a different device, the kind:3 comes in through the regular flow (i.e. since \"give me kinds x for the people the current user follows\" opened a subscription for \"who does the user follow?\" a new kind:3 with an updated list of p-tags is retrieved, which recompiles the \"who does the user follow?\" part which reactively changes the shape of the \"give me kinds x for the people the current user follows\" without the app having to know anything or do anything explicit for this -- it all automagically happens."
    *(2026-06-19 13:03 UTC, `digdig` `11277/transcript^8`)*
    > "it should literally be the exact same reaction whether I tap \"follow\" in this app or tap \"follow\" in another app logged in looking at the same profile."
    *(2026-06-19 13:03 UTC, `digdig` `11277/transcript^10`)*

### Key Entities

- **`FavaFollows`**: Extension trait on `fava::Fava` supplying `fava.follows(authors) -> LiveQuery<PublicKey>`.
- **`followed_keys`**: Pure function `fn(&Event) -> Vec<PublicKey>` decoding kind-3 `p` tags.
- **`FollowList`**: Kind-3 `EventBuilderExt` wrapping `fava_nip51::List` (`new`, `follow`, `unfollow`, `From<&Event>`, `From<Event>`, `Into<EventBuilder>`).
- **`LiveQuery<PublicKey>`** (`fava`): Unstarted reactive query produced by `fava.follows(...)`, accepted by `Filter::authors(...)` or started directly via `.start()`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-follows` or encoded in its BDD suite:

- **Startup materializer / capability registration** (`Engine::new_with_capabilities`, `follow_capability()`, `.materializers()`): Rejected 2026-08-25 (`1911/transcript^4634`: *"anything that requires an app calling `.materializers` is a failure"*) and `docs/specs/protocols.md` A22. Using `fava-follows` requires zero startup registration.
- **Semantic operation log, 34-byte op codec, and automatic rebasing onto newer remote lists**: Originally floated 2026-08-12 (`17599/transcript^288`), explicitly deferred 2026-09-04 (`1153/transcript^5617`) and killed 2026-10-07 (`10090/transcript^3`: *"I want to kill the semantic operation shit; it's way too soon to have that complex machinery"*).
- **Bespoke `FollowAvailability`, `FollowObservation`, `FollowSnapshot`, `LatestSlot`, `ContactListError`, `ContactListRowEvidence`, `FollowActionFailure`, and any `"Evidence"`-named types**: Rejected 2026-08-15 (`01a004ac`), 2026-08-23 (`1911/transcript^448`), and 2026-08-26 (`1911/transcript^7068`); replaced by `fava`'s `LiveQuery` + ordinary `PublishBuilder` outcomes.
- **Encrypted private items on kind 3**: Excluded on 2026-08-12 (`17599/transcript^288`: *"if it doesn't, don't add it"*); `FollowList` exposes only public `.follow()` and `.unfollow()`.
- **Relay settings on `fava.follows(...)`**: Excluded on 2026-11-02 (`48994/transcript^511`: *"follows shouldn't have its own relay settings"*).
- **Per-crate author pinning or signing inside `fava-follows`**: Rejected 2026-08-17 (`1a41c8d1`) and 2026-08-29 (`d65dca15`).
- **OS thread spawning for kind-3 edits**: Rejected 2026-08-15 (`17736/transcript^40900`).

---

## Flagged Gaps & Underdefined Edges *(Not in BDD)*

### Open Product / Architecture Gaps

1. **One-call `follow(key)` / `unfollow(key)` DX & Swift write projection**:
   - *Evidence*: Pablo asked for a library-owned follow action so UI buttons do not own list-edit logic (`019f5703`, 2026-07-13; `1a41c8d1`, 2026-08-17; `01a0198b`, 2026-08-19) and noted on 2026-11-02 (`48994/transcript^2052`) that *"the 'get a reactive follow list for x' and 'add someone to this list' need some better/less-confusing dsl"*.
   - *Current state*: `fava-follows` exposes `FollowList` (caller fetches best-known kind-3, edits, and passes to `fava.publish(list)`) in Rust, and read-only `fava.follows(_:)` in Swift (`crates/fava-follows/src/uniffi.rs`, `swift/FavaFollows.swift`). One-call follow/unfollow and Swift write projection remain pending (`docs/specs/swift-bindings.md` #8).
2. **Cold-start wipe hazard**:
   - *Hazard*: Because automatic rebasing is out of scope (`1153/transcript^5617`, `docs/specs/protocols.md` A5), calling `FollowList::new().follow(bob)` (or any future one-call `follow(bob)`) before the user's existing remote kind-3 has arrived in cache publishes a single-entry kind-3 that overwrites the user's existing remote contact list.
   - *Status*: Needs owner convergence on unloaded-cache behavior before implementing a one-call follow helper.
3. **Monotonic `created_at` floor for replaceable edits (`docs/specs/protocols.md` A5 note)**:
   - *Evidence*: `FollowList::from(&event)` delegates to `EventBuilder::from(&event)`, which clears `created_at` so `finalize` stamps `Timestamp::now()`. On 2026-08-13 (`17539/transcript^12930`), Pablo floated stamping either signing time or `best-known version + 1` generically across replaceable edits, and `docs/specs/protocols.md` A5 later withdrew the `fava-follows`-only `max(now, base.created_at + 1)` stamp.
   - *Impact*: Rapid same-second edits rely on lower `EventId` tie-breaking (~50% loss), and edits over positive clock skew from another device lose until wall-clock catches up. Needs a generic cross-crate decision in `fava-publications` / `fava-event-builder`, not a `fava-follows`-only hack.

### Agent-Chosen Details *(Covered by Unit Tests, Not BDD)*

1. **Lowercase 64-digit hex check in `followed_keys` (`docs/specs/protocols.md` A5a, `docs/specs/nip51.md` A12)**: `followed_keys` skips uppercase hex `p` tags so every decoded key matches `fava-nip51`'s text-based prefix rule and can be unfollowed by `FollowList::unfollow`.
2. **Bare `["p"]` tag handling (`docs/specs/nip51.md` A3/A12) and `FollowList::from(&non_kind_3)` forcing kind `3`**: Patched during the `fava-nip51` migration so a stray `["p"]` tag does not block `.follow()` or vanish on `.unfollow()`, and starting from a non-kind-3 event coerces kind to `3`.
3. **Duplicate preservation in `followed_keys` vs set deduplication in `fava.follows`**: `followed_keys` returns `Vec<PublicKey>` preserving duplicates in tag order, while `fava.follows` folds into `BTreeSet<PublicKey>` via `fava-observations`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-008`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-follows/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode excluded machinery (materializers, rebasing, `FollowAvailability`), agent-only edge cases, or out-of-crate responsibilities.
- **SC-003**: `fava-follows` remains a thin NIP-02 protocol crate with zero startup registration, zero custom error types, zero relay settings on `follows`, and zero dependencies beyond `fava`, `fava-event-builder`, `fava-nip51`, and `fava-primitives` (plus optional `uniffi`).
- **SC-004**: `cargo test -p fava-follows --test bdd` and `cargo test -p fava-follows` pass cleanly with zero new dependencies added to `Cargo.toml` or `Cargo.lock`.
