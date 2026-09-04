# Mosaico MVP implementation plan
This plan delivers the product profile in [Mosaico MVP](mosaico-mvp.md) without
adding a transitional architecture. Fava2 becomes the only owner of accounts,
signing, accepted Nostr events, subscriptions, publications and relay work;
Mosaico keeps product policy, product decoding and host-local continuity.


## Delivery contract
The first releasable result is one Mosaico daemon using one configured,
unauthenticated NIP-29 relay. Several local session keys can act concurrently.
Reads use retained synchronous `Subscription` handles, writes become durable
before returning acceptance, and every signature goes through the selected
Fava account. The actual Mosaico binary, not a Fava-only example, is the final
acceptance boundary.
The following architecture constraints are fixed throughout delivery:
- Accounts, Events, Publications, Subscriptions and Relays each serialize only
  their own mutable truth. The `fava` entry point only assembles and delegates.
- A signal is wake-only. Consumers always reread a complete revisioned current
  value; notification payloads never become state.
- Mosaico uses explicit `From([relay])`, `OnlyFrom([relay])` and `to([relay])`
  scopes. No Router is assembled and there is no implicit relay path.
- Publications owns durable accepted intent and delivery evidence. Events owns
  verified event truth and relay occurrences. Subscriptions derives the
  pending-to-accepted handoff without either owner copying the other's state.
- The one Accounts signing primitive serves direct BUD-11 signing and
  Publications. Direct signing creates no Publication, accepted Event state or
  relay work.
- Mosaico never stores relay-derived groups, profiles, statuses, messages or
  reactions in `state.db`, and Fava never owns sessions, inbox execution,
  attachments or harness lifecycle.
- There is no old-Fava fallback, compatibility facade, dual write or shadow
  observation path. A slice that replaces a path deletes that path and its
  dedicated tests in the same change.


## Verified starting point
This baseline was read from the two working repositories on 2026-09-04. Dirty
files were treated as user-owned evidence, not as completed implementation.
| Area | Current fact | Consequence for this plan |
|---|---|---|
| Fava2 at `0fd83fd` | The only production target is the Bazel `fava2` binary and `src/main.rs` prints `hello, world`. Architecture documents and illustrative examples exist, but no owner, library or test target implements them. | No Fava2 MVP slice is already implemented. Start with executable owner boundaries and tests; do not port old Fava's crate graph wholesale. |
| Fava2 build proof | The repository has no runnable test target. A sandboxed `bazel test //...` attempt could not use the configured external cache, so it supplied no green evidence. | Slice 1 must establish a hermetic, writable build/test entry point before behavior claims begin. |
| Mosaico at `e397bbc0` | `Cargo.toml` still points at `/Users/pablofernandez/Work/fava/crates/*`, including the app-relay Router and separate profile indexer path. | Adoption is dependency replacement, not an incremental second engine. |
| Mosaico build proof | `cargo check --locked --all-targets` reaches Mosaico and fails because `fava_host/write/group_management.rs` calls removed old-Fava method `.by(author)`. | Do not repair this obsolete call in isolation. Consumer compilation becomes a gate of the Fava2 cutover slice. |
| Reusable Mosaico work | One daemon-owned `FavaHost` already centralizes relay access; session signers are registered by public key; relay-derived tables have already left SQLite; product codecs, RPC/CLI flows, inbox claims, attachments and actual-binary Croissant harnesses exist. | Preserve these product boundaries and proof infrastructure. Reuse codecs and user flows, not the old engine API. |
| Paths to retire | `FavaHost` currently assembles an `AppRelayRouter`, joins an indexer relay, converts `SubscriptionQuery` into old `Query`, drains `Observation` snapshots into `ObservedViews`, and often waits on `all_terminal()`. | Replace these with exact Fava2 handles and exact destination state. Delete the bridge, router/indexer and aggregate-terminal semantics rather than wrapping them. |
Implementation status is determined by executable evidence at each slice gate,
not by the presence of an architecture type name or an illustrative example.


## Physical starting shape
Start with the owner crates required by the settled boundaries:
- `fava` contains assembly and app-facing delegation only;
- `fava-accounts`, `fava-events`, `fava-publications`, `fava-subscriptions` and
  `fava-relays` each implement their named owner;
- `fava-event-store-memory` implements the required volatile `EventStore` for
  the MVP;
- `fava-signer-local` isolates local-key implementation;
- `fava-publications-redb` implements the Publications persistence contract;
- `fava-simple-groups` contains only NIP-29 values, codecs, queries,
  projections and builders;
- `fava-transport-websocket` isolates WebSocket/network dependencies.
Routing crates are absent from the MVP. Cargo workspace manifests and Bazel
targets compile the same sources. Mosaico consumes one pinned Fava2 commit
through a single Cargo dependency source. An uncommitted local Cargo patch may
be used during development, but no absolute local path is committed. Another
crate is added only when an independently chosen implementation or platform
dependency requires it.


## Delivery slices
Each slice lands only after its stated gate is executable. Fault tests use
seeded schedules, controlled EventStores and transports, and isolated redb
files so failure claims are repeatable.
### 1. Executable foundations, Accounts and Events
Replace the hello-world target with the library workspace and a hermetic test
entry point. Implement stable ids, relay/account value types, monotonically
revisioned current-state handles, wake-only signals and owner lifecycle. Events
retains bounded change descriptions for incremental Subscription updates.
Implement Accounts with several public-key-indexed signer attachments, current
account switching, exact `with_account` selection, signer availability and the
single signing operation. Define `EventStore` at the Events boundary and make
it required to construct Events. Implement `MemoryEventStore` for the MVP, then
implement Events' one verified acceptance door, id/signature verification,
relay occurrences, replaceable and addressable winners, same-author deletion,
expiry and the minimum ordered indexes in `events.md` over that store. The
contract assumes no relational, document or key-value layout so a later
SQLite, document or key-value implementation changes neither Events nor
Subscriptions.
Gate: the construction API has no path without an `EventStore`;
`MemoryEventStore` tests prove coherent snapshots, atomic commits, bounded
change fallback and a fresh empty store. Owner tests also prove exact-account
concurrent signing, an override that does not change the current account,
direct signing with no other owner mutation, idempotent repeat arrival,
occurrence-only revision changes and replacement/deletion/expiry retraction.
Bazel and Cargo test the same library sources.
### 2. Closed queries and synchronous Subscriptions
Implement the settled closed query plan: raw event selections; one
`ReadRelays` value per selection; current-account roots; tolerant scalar and
same-row extraction; union, intersection and difference; complete correlated
values; per-value selection families; contribution tracking and pure typed
projection. Implement `From` and `OnlyFrom` result semantics now, while relay
work remains a later effect.
Opening returns a `Subscription` synchronously from current Accounts and Events
levels. Owner changes dirty only dependent nodes; one complete Subscription
revision becomes current before `changed()` wakes. Normalized matcher state and
derived acquisition demand remain distinct so equal `From(R)` and
`OnlyFrom(R)` selections may later share a `REQ` without sharing results.
Gate: one unchanged handle reacts to a current-account change through a kind-3
follow winner into a dependent query. Tests also prove correlated-value
multiplicity, last-contributor retraction, `OnlyFrom` occurrence qualification,
the four distinct empty-source cases, raw preservation beside tolerant typed
projection and no missed change during synchronous opening.
### 3. Durable local-first Publications
Define `PublicationStore` at the Publications boundary and implement it in
`fava-publications-redb`. Publications owns the queue transitions and depends on
no database API. One acceptance transaction records the stable `PublicationId`,
selected account, authorless body, exact `to([relay])` destinations and pending
projection eligibility before success returns. An in-memory store remains a
test implementation only.
Drive signing through Accounts, record the candidate event id, submit that
candidate through Events' sole acceptance door, and retire the pending
projection only after consuming committed acceptance. Expose current
`MaterializationState`, including Events refusal and acceptance failure, exact
destinations and event-qualified delivery entries; do not add Publication-level
`Finished`. Subscriptions reads Publications directly
and implements the overlap rule so the user sees one logical local action with
neither a gap nor a duplicate.
Gate: a crash matrix restarts before signing, after signing, after Events
acceptance and before pending retirement. Every case reconstructs one logical
result and the same identity. Persistence failure exposes nothing. A local
accepted event has no relay occurrence, so `OnlyFrom` excludes it. Dropping a
handle does not cancel its durable Publication.
### 4. One relay, exact wire work and always-decline authentication
Implement the stable Relay level, fresh `ConnectionId` per socket, demand-led
connection lifecycle and WebSocket translation for `REQ`, `EVENT`, `EOSE`,
`CLOSE` and `OK`. Subscriptions supplies semantic read demand; Publications
supplies send demand only after destination commit and Events acceptance.
Connection reset recreates only unfinished wire work from current demand, and
stale results qualified by an ended connection settle nothing. Before handoff,
one fixed non-sliding assembly window compiles compatible read demand into one
immutable `REQ`; after handoff, the same coverage relation either attaches new
demand or opens another request without rewriting the live one. Socket loss
returns current work to connection waiting; `CLOSED`, non-authentication `OK false`
and `AuthenticationEnd` remain stopped. The MVP has no finite connection-attempt
ceiling: actual failures trigger awaited backoff while demand remains, silence
creates no outcome, and removing demand stops future attempts.
Implement NIP-11 document loading on first relay-author-qualified demand and on
connection replacement. Implement the authentication policy boundary and the
MVP's sole policy, `Decline`: the attempt becomes
`AuthenticationAttempt::Ended(AuthenticationEnd::Declined { challenge })`, wire
work already blocked by that occasion ends with the same exact challenge, and
no `AUTH` is emitted. An unsolicited
challenge need not have blocked work. Do not implement successful NIP-42
authentication.
Gate: strict relay fixtures prove fixed-window pre-send batching, post-send
attachment, last-contributor `CLOSE`, EOSE versus stopped replay, tolerant
ignoring of trailing EOSE fields, event-qualified `OK` outcomes and
reconnection of only unfinished work with the same immutable event id,
stale-result rejection, NIP-11 replacement, continued
backoff after repeated connection failure and zero polling. They also prove that
`ReplayProgress` cannot represent `Stopped`, connection loss and silence create
no relay outcome, and ended work is not recreated by an unrelated reset. The fixture
refuses one exact `REQ` and `EVENT` as authentication-required; both stop as
declined with no captured `AUTH` frame. An unsolicited challenge reaches
`AuthenticationAttempt::Ended(AuthenticationEnd::Declined { challenge })`
without ending unrelated wire work. A policy fixture holds one decision pending,
delivers a later challenge on the same Connection, and proves the late first
answer changes neither the newer attempt nor its waiting work. Another starts
from `Ended(Declined)`, delivers a later challenge on that still-open Connection
and proves the new current attempt is `Deciding` while any accepted account is
unchanged.
### 5. Pure NIP-29 package
Implement `SimpleGroup { id, relay }`, naddr/reference codecs, tolerant kind
`10009` reads, group-content `From(host)` queries and relay-state
`OnlyFrom(host)` queries. State projection covers current kinds
`39000`-`39005` and qualifies each author against the host's current NIP-11
`self` key. A missing member list remains unknown, not empty.
Implement authorless management builders for kinds `9000`, `9001`, `9002`,
`9005`, `9007`, `9008`, `9009`, `9010`, `9021` and `9022`. Applying a group
adds its `h` tag and exact host destination to the ordinary Publication input.
Parent/child metadata uses the settled complete kind-`9002` shape; do not copy
Mosaico's current special kind-`9007` subgroup construction.
Gate: package tests prove equal ids at different relays stay distinct, group
content is locally visible through `From`, foreign `39000`-`39005` events stay
raw but cannot become authoritative state, a late or changed NIP-11 key
reevaluates already accepted events, management builders remain authorless and
no package code subscribes, signs, persists or opens a socket.
### 6. Mosaico cutover
Pin Fava2 and remove every old-Fava dependency. Make Mosaico configuration own
one singular `relay`; remove the `relays` collection and `indexerRelay` field
and use that same relay for groups and profiles. Build one Fava with Events
using `MemoryEventStore`, Publications using `fava-publications-redb`, several
attached local signers and the decline policy. Do not assemble Routing.
Keep `FavaHost` only as lifecycle/assembly glue. Replace `Observation`,
`observe_sync`, `SubscriptionQuery`/`SubEffect` translation and the
`ObservedViews`/`RowTransition`/`RecentRows` mirror with retained Fava2
`Subscription` handles. Product readers decode each handle's complete current
snapshot. The demux worker also rereads complete snapshots and uses Mosaico's
existing durable arrival/inbox claims for one-time local effects; it does not
become a second owner of current relay truth.
Move NIP-29 query/building semantics to `fava-simple-groups`; retain Mosaico's
profile, status, chat, reaction, attachment and lifecycle codecs. Every
publication selects its exact session or backend account with `with_account`
and returns after durable acceptance. RPCs that promise relay acknowledgement
wait for the one configured destination's event-qualified state and return its
relay, event id and exact outcome; they never wait on aggregate finality. BUD-11
upload authorization calls direct signing and leaves Publications untouched.
Delete the old bridge modules, router/indexer configuration, special group
builder path, terminal-receipt helpers and tests whose only purpose was the
retired API. Mosaico's existing `daemon reset-state` containment rules include
the new `publications.redb` while preserving any separately archived legacy
store. Update the existing Mosaico architecture docs in the same Mosaico change
rather than adding another durable plan there.
Gate: `cargo check --locked --all-targets`, `just fmt-check`, `just lint`,
`just loc-check`, `just test-unit`, `just test-hermetic-integration`,
`just test-local-relay`, `just test-local-nip29` and
`just test-behavior-contracts` pass against the pinned Fava2 revision. A source
gate rejects legacy Fava packages, absolute path dependencies, Router/indexer
types and retired observation-bridge vocabulary.


## Migration and rollback
This is a clean cut, not a live dual-engine migration.
- `state.db` needs no relay-data migration: current schema 25 already excludes
  relay-derived rows and retains the host-local sessions, routes, inbox,
  claims, arrival sequence and attachment bindings that Mosaico still owns.
- Existing configuration must be rewritten once by `mosaico setup --relay`
  from `relays` plus `indexerRelay` to singular `relay` before the new daemon
  starts. Runtime parsing accepts only the new field; there is no fallback key.
- Fava2 opens a new `publications.redb`; it never opens, imports or rewrites
  old `fava.redb`. Migrating legacy publication obligations is outside this
  MVP. A deployment must settle or deliberately abandon them before cutover.
- Before Fava2 accepts its first Publication, rollback is restoring the old
  binary, old config and archived old store. After acceptance, no automated
  downgrade is claimed: the old binary cannot see Fava2's durable obligations,
  and current delivery quiescence is not Publication finality. Recovery or a
  forward fix uses the Fava2 store.
- Keep the old store and exact old binary until the acceptance run and one
  restart cycle pass, then archive them deliberately. Neither remains a runtime
  fallback.


## Explicit exclusions
No slice may add multi-relay configuration or Routing, outbox/hint/indexer
discovery, successful NIP-42, NIP-67 EOSE hints or pagination, a durable MVP
EventStore, durable account/session payloads, saved-group writes, portable
edits, remote/browser signers,
foreign-language bindings, LiveKit ownership, relay migration/fork policy,
aggregate Publication
finality or general query operations beyond the closed MVP graph. Existing
Mosaico product behavior unrelated to the Fava boundary is preserved, not
refactored.


## Final user-shaped proof through the Mosaico binary
Build one exact Mosaico binary against the pinned Fava2 commit. The acceptance
harness starts a fresh Croissant relay and two isolated Mosaico instance homes,
invokes only the real binary's setup, daemon, session/hook and channel RPC/CLI
surfaces, and independently captures relay frames and store state. Owner and
package tests remain required for internal facts that no product command
exposes, but they never substitute for this run. No acceptance-only Mosaico API
is added merely to inspect an internal owner.
The MVP is done only when one retained evidence bundle shows all nine outcomes:
1. Start two local sessions, send concurrently as each session through
   `mosaico channel send`, and independently read the relay: each event has the
   exact selected author.
2. Through normal channel commands, create a group, change membership, publish
   profiles and statuses, send chat and add a reaction. Live Mosaico reads
   update from retained Subscription snapshots while `state.db` contains none
   of those relay rows.
3. Run one management command and capture the binary's structured result:
   relay URL, immutable event id and that event's exact `DestinationState`/`OK`
   outcome agree with the relay frame.
4. From the second isolated process, list and enter the first process's new
   group without copying any local database or configuration beyond the one
   relay URL, then observe one remote chat. Stop that process and the relay.
   Restart the process with the same home while the relay remains unavailable:
   the previously observed chat is absent. Restore the relay; the chat appears
   only after the restarted wire transcript shows its matching `REQ` and relay
   `EVENT`. This proves the new `MemoryEventStore` began empty.
5. Accept a chat Publication, stop the exact daemon and relay before delivery,
   restart both with the same instance home, and observe the same event id on
   the relay and exactly one current chat match in Mosaico.
6. Against a strict challenge fixture, exercise one read and one write that
   the relay refuses as authentication-required. The binary reports both exact
   operations stopped by `AuthenticationEnd::Declined { challenge }`, and the wire
   capture
   contains no `AUTH`.
7. Exercise attachment upload authorization as a chosen session. The BUD-11
   signature verifies under that account while the durable Publication store
   and relay frame capture do not change. The slice-1 owner test separately
   proves that direct signing creates no accepted Event.
8. Interrupt and recreate the configured relay while the daemon remains
   running, then publish another remote chat. It reaches the same Mosaico
   process through recreated demand without reopening an app-defined
   subscription.
9. Feed a kind `39000` whose author differs from the relay's current NIP-11
   `self` key and observe that Mosaico does not show it as authoritative group
   state. Restart that relay with the event author as its `self` key; the same
   running Mosaico process admits the stored event without reopening its product
   reader. The package gate separately proves that the unqualified raw event
   was retained.
Record the Mosaico and Fava2 commit ids, binary hash, relay binary/version,
commands, captured event/publication ids, wire transcript, store inspection and
test-suite results. A green component suite without this binary run is not MVP
completion.
