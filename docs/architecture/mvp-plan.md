# Mosaico Fava2 cutover
The cutover delivers the product profile in [Mosaico MVP](mosaico-mvp.md)
without a transitional architecture. Fava2 is the only owner of accounts,
signing, accepted Nostr events, subscriptions, publications and relay work;
Mosaico keeps product policy, product decoding and host-local continuity.


## Delivery contract
The delivered result is one Mosaico daemon using one configured,
unauthenticated NIP-29 relay. Several local session keys can act concurrently.
Reads use retained synchronous `Subscription` handles, writes become durable
before returning acceptance, and every signature Mosaico creates goes through
the selected Fava account. An already signed `Event` is accepted unchanged
rather than signed again. The actual Mosaico binary, not a Fava-only example,
is the final acceptance boundary.
The following architecture constraints are fixed throughout delivery:
- Accounts, Events, Publications, Subscriptions and Relays each serialize only
  their own mutable truth. The `fava` entry point only assembles and delegates.
- A signal is wake-only. Consumers always reread a complete revisioned current
  value; notification payloads never become state.
- Mosaico uses explicit `From([relay])`, `OnlyFrom([relay])` and `to([relay])`
  scopes. No Router is assembled and there is no implicit relay path.
- Publications owns durable accepted intent, event-qualified delivery outcomes
  and its process-local running-or-failed condition. Events owns verified event
  truth and relay occurrences. Subscriptions derives the pending-to-accepted
  handoff without either owner copying the other's state.
- The one Accounts signing primitive serves direct BUD-11 signing and
  Publications. Direct signing creates no Publication, accepted Event state or
  relay work.
- Mosaico never stores relay-derived groups, profiles, statuses, messages or
  reactions in `state.db`, and Fava never owns sessions, inbox execution,
  attachments or harness lifecycle.
- There is no old-Fava dependency, fallback, compatibility facade, dual write
  or shadow observation path. The cutover deleted those paths and their
  dedicated tests.

## Cutover state
This state was verified from the two working repositories on 2026-09-05.
| Area | Current fact | Architectural consequence |
|---|---|---|
| Fava2 | Owner crates implement Accounts, Events, Subscriptions, Publications and Relays; Mosaico consumes them from the Fava2 workspace. | The old-Fava crate graph is absent. |
| Relay configuration | Mosaico configuration owns one `relay`, used for profiles, groups, reads and publications. | There is no router, indexer relay or multi-relay product path. |
| Observations | `FavaHost` retains Fava2 `Subscription` handles and readers reread each handle's complete current level. | The observation bridge and relay-derived SQLite mirrors are gone. |
| NIP-29 | `fava-simple-groups` supplies group values, queries, projections and management builders. | Mosaico retains product codecs and lifecycle policy, not NIP-29 runtime ownership. |
| Failure handling | The daemon watches `PublicationsCondition` and exits on `Failed`. | Reopening and reconstruction, rather than an in-place retry, recover a failed Publications owner. |
| BUD-11 | Upload authorization uses `with_account(author).sign(...)`. | Signing an authorization creates no Publication, accepted Event or relay work. |
Implementation status remains determined by executable evidence, not by an
architecture type name or illustrative example.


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
it required to construct Events. Its fixed shape is one coherent `read` door
and one atomic `transact` door that runs an Events-supplied decision against
that read; do not grow per-protocol or per-feature store operations. Implement
`MemoryEventStore` for the MVP with unbounded process-lifetime event retention,
no event eviction and independently bounded change descriptions. Its `read` and
`transact` operations return no operational store failure: it has no I/O,
capacity refusal or protocol-validation branch. Then implement Events' one
verified acceptance door, id/signature verification, relay occurrences,
replaceable and addressable winners, same-author deletion, expiry and the
minimum ordered indexes in `events.md` over that store. The contract assumes no
relational, document or key-value layout so a later SQLite, document or key-value
implementation changes neither Events nor Subscriptions.
Gate: the construction API has no path without an `EventStore`;
`MemoryEventStore` tests prove coherent reads, one atomic decision-and-commit,
no partial or empty-batch revision, bounded change fallback, no eviction, a
fresh empty store and no returned operational store failure. Controlled-clock
owner tests prove expiry without later traffic, replacement by an earlier
deadline, no restart when an unrelated commit leaves the deadline unchanged, a
fresh wait when successful expiry leaves the same next deadline, rejection of
a completion for a superseded deadline, atomic invisibility for an already-due
arrival, tolerant malformed and multiple expiration tags, no revision or
signal for an empty due-time transaction, and no failed-store transition in
the production memory-store path. Owner tests also prove
exact-account concurrent signing, an override that does not change the current
account, direct signing with no other owner mutation, idempotent repeat arrival,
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
no database API. Every store transition returns `Committed`, proved `Aborted`,
or `Indeterminate`; redb explicitly requests immediate durability before
returning `Committed`. Only `Aborted` proves both absence and continued store
usability. One acceptance transaction records the stable `PublicationId`,
exact `to([relay])` destinations, pending projection eligibility and either one
complete authorless `EventBuilder` plus selected account or an already signed
Event with its fixed author and id before success returns. An in-memory store
remains a test implementation only.
A pure protocol update constructor receives the app-selected current
`EventRecord` and returns that complete builder before this boundary. Publications
never fetches another base, interprets protocol changes or rematerializes the
accepted input when a later winner arrives. Drive input that needs signing
through Accounts. An already signed Event skips Accounts and begins at Events
acceptance; `with_account` cannot override its author, which is also the account
required by its send demand. Submit either candidate through Events' sole
acceptance door, and retire the pending
projection only after consuming committed acceptance. Expose current
`MaterializationState`, including Events refusal and acceptance failure, exact
destinations and event-qualified delivery entries. For `WriteRelays::To`, derive
`is_terminal()` from terminal materialization or the closed set of terminal
deliveries, and derive `all_destinations_accepted()` only from a non-empty fixed
set accepted by every relay. Neither predicate creates a stored aggregate
outcome or applies to routed work. Subscriptions reads Publications directly
and implements the overlap rule so the user sees one logical local action with
neither a gap nor a duplicate.
Gate: a crash matrix restarts before signing, after signing, after Events
acceptance and before pending retirement. An already signed Event is separately
restarted before and after Events acceptance, never invokes Accounts, and keeps
its exact author and id. Every case reconstructs one logical result and the same
identity. A proved-aborted acceptance exposes nothing and leaves the owner
running. An indeterminate acceptance returns its attempted id, fails the owner
and exposes no unconfirmed projection; reopening plus exact-id lookup proves
whether the complete acceptance survived. A local accepted event has no relay
occurrence, so `OnlyFrom` excludes it. Dropping a handle does not cancel
its durable Publication. Explicit-publication tests prove one accepted result
in a multi-relay set remains nonterminal, a later accepted/refused mix is
terminal without complete acceptance, local stop is terminal without acceptance,
relay silence remains nonterminal, `to([])` becomes terminal only after
materialization ends while `all_destinations_accepted()` remains false, and a
result naming the wrong relay or event id settles nothing. A settled routed
Publication remains nonterminal and can acquire a later destination. A race fixture accepts a newer winner after an update
builder was constructed and proves the first Publication still produces and
delivers at most one event id; incorporating the winner requires another
complete builder and another Publication. Publishing the same signed Event again
creates another `PublicationId`, keeps the prior identity terminal and starts
independent demand while one accepted event match exposes both correlations.
Two concurrently accepted updates for one coordinate keep independent ids and
deliveries while Events chooses one current NIP-01 winner. Fault-controlled
store tests inject both `Aborted` and `Indeterminate` after acceptance. Either
failure makes the current Publications instance `Failed`, freezes every last
committed fact, preserves its pending projections, withdraws all effect demand,
rejects new acceptance and wakes each waiter once. `is_terminal()` remains
false unless the frozen durable Publication was already terminal. Reopening
must cover both possible indeterminate outcomes—the complete transition present
or absent—and resume only from that durable state. No in-place retry, repair
operation, traffic-driven retry or test loop is permitted.
### 4. One relay, exact wire work and always-decline authentication
Implement the stable Relay level, fresh `ConnectionId` per socket, demand-led
connection lifecycle and WebSocket translation for `REQ`, `EVENT`, `EOSE`,
`CLOSE` and `OK`. Subscriptions supplies semantic read demand; Publications
supplies send demand only after destination commit and Events acceptance.
Expose each Connection's current `required_account` independently from its accepted authentication.
Connection reset recreates only unfinished wire work from current demand, and
stale results qualified by an ended connection settle nothing. Before handoff,
one fixed non-sliding assembly window compiles compatible read demand into one
immutable `REQ`; after handoff, the same coverage relation either attaches new
demand or opens another request without rewriting the live one. Socket loss
returns current work to connection waiting; `CLOSED` and `AuthenticationEnd`
remain stopped, while non-authentication `OK false` remains a relay refusal. The MVP has no finite connection-attempt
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
attachment, last-contributor `CLOSE`, `Pending` versus `Live` versus `Stopped`, tolerant
ignoring of trailing EOSE fields, event-qualified `OK` outcomes and
reconnection of only unfinished work with the same immutable event id,
stale-result rejection, NIP-11 replacement, continued
backoff after repeated connection failure and zero polling. They also prove that
`RelayReadPhase` cannot represent `Stopped`, connection loss and silence create
no relay outcome, and ended work is not recreated by an unrelated reset. The fixture
refuses one exact `REQ` and `EVENT` as authentication-required; both stop as
declined with no captured `AUTH` frame. An unsolicited challenge reaches
`AuthenticationAttempt::Ended(AuthenticationEnd::Declined { challenge })`
without ending unrelated wire work. A policy fixture holds one decision pending,
delivers a later challenge on the same Connection, and proves the late first
answer changes neither the newer attempt nor its waiting work. Another starts
from unbound `Ended(Declined)`, delivers a later challenge on that still-open
Connection and proves the new current attempt is `Deciding`, with both
Connection `required_account`, `authenticated_as` and the second challenge's
`required_account` still absent. The signed-event fixture proves that assigning
an author sets Connection `required_account` before authentication without
requiring an Account. A separate policy fixture chooses an account for an
unbound challenge and proves the Connection requirement becomes that key while
the immutable challenge retains `required_account: None`. No open Connection
ever changes from one required account to another.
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
Mosaico pins Fava2 and has removed every old-Fava dependency. Configuration
owns one singular `relay` for groups and profiles; Fava assembles
`MemoryEventStore`, redb-backed Publications, attached local signers and the
decline policy without Routing. The daemon observes `PublicationsCondition` as
a level and exits with the exact storage error on `Failed`, leaving reopening
and reconstruction as the recovery boundary.
`FavaHost` is lifecycle and assembly glue only. Retained Fava2 `Subscription`
handles replace `Observation`, `observe_sync`, `SubscriptionQuery`/`SubEffect`
translation and the `ObservedViews`/`RowTransition`/`RecentRows` mirror.
Product readers and the demux reread complete snapshots; the latter uses durable
arrival/inbox claims only for one-time local effects and never becomes a second
owner of relay truth. Publication waiters read the owner condition before
terminality so storage failure cannot leave an RPC waiting forever.
`fava-simple-groups` owns NIP-29 queries and builders. Mosaico retains profile,
status, chat, reaction, attachment and lifecycle codecs. Every publication
selects its exact session or backend account with `with_account` and returns
after durable acceptance; acknowledgement RPCs report success only from
`all_destinations_accepted()` or an exact `DeliveryState::Accepted`. BUD-11
upload authorization calls direct signing and leaves Publications untouched.
The cutover deleted the bridge modules, router/indexer configuration, special
group-builder path, terminal-receipt helpers and their retired-API tests.
`daemon reset-state` includes `publications.redb` while preserving a separately
archived legacy store.
Gate: `cargo check --locked --all-targets`, `just fmt-check`, `just lint`,
`just loc-check`, `just test-unit`, `just test-hermetic-integration`,
`just test-local-relay`, `just test-local-nip29` and
`just test-behavior-contracts` pass against the pinned Fava2 revision. A daemon
fixture injects Publications failure and observes explicit daemon termination,
not an RPC hang or an in-place retry. A source
gate rejects legacy Fava packages, absolute path dependencies, Router/indexer
types, retired observation-bridge vocabulary, `all_terminal()` and the old
`.settled(...)` receipt path.


## Signed-event account gate
Slice 3 must prove that a valid externally signed `Event` whose author was never added to Accounts is durably accepted, becomes Events-owned truth and creates author-bound send demand without invoking a signer. Slice 4 must send those exact bytes successfully to an unauthenticated relay. Against the always-decline challenge fixture, the same shape must instead expose that author as `required_account`, emit no `AUTH`, and stop only the exact delivery as `AuthenticationEnd::Declined { challenge }`. Alice's current or authenticated Account must never substitute for the event author.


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
  and current delivery quiescence without a closed destination-set fact is not
  Publication terminality. Recovery or a forward fix uses the Fava2 store.
- Keep the old store and exact old binary until the acceptance run and one
  restart cycle pass, then archive them deliberately. Neither remains a runtime
  fallback.


## Explicit exclusions
No slice may add multi-relay configuration or Routing, outbox/hint/indexer
discovery, successful NIP-42, NIP-67 EOSE hints or pagination, a durable MVP
EventStore, durable account/session payloads, saved-group writes, automatic
replaceable rebasing, remote/browser signers,
foreign-language bindings, LiveKit ownership, relay migration/fork policy,
routed Publication terminality, automatic destination abandonment or durable
Publication garbage collection. Existing Mosaico product behavior unrelated to
the Fava boundary is preserved, not refactored.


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
   its fixed Publication becomes terminal, `all_destinations_accepted()` is true,
   and the relay URL, immutable event id and exact `DestinationState`/`OK`
   outcome agree with the relay frame. A refusal fixture instead becomes terminal
   while `all_destinations_accepted()` remains false.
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
   operations stopped by `AuthenticationEnd::Declined { challenge }`; the fixed
   write Publication is terminal, `all_destinations_accepted()` is false, its
   exact `DestinationState` is locally stopped, and the wire capture contains no
   `AUTH`.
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
