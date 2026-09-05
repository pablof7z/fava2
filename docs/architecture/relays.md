# Relays
Relays own each Nostr relay's current NIP-11 document, every live connection to it and the wire work carried by those connections.


## Owned state
- the current NIP-11 document and its latest load state for each relay URL;
- the stable identity of each open or retained-ended physical connection;
- the relay belonging to it;
- its required account when public-key compatibility has bound it;
- its open authentication state or ended reason and replacement;
- the exact semantic read and send contributors currently retaining it;
- active `REQ` ids and their immutable normalized filters;
- sent events awaiting `OK`;
- protocol failures reported by the relay or socket.
A `Relay` is the stable app-facing view of one URL and may contain zero or more Connections. A Connection is one physical socket: its identity begins when the socket opens, survives authentication transitions and remains as an ended row only while current work or its replacement refers to it. Reconnecting creates another Connection because it is another socket, not because a property of the old one changed. The ended row exposes its replacement without a relay-wide latest-reset value.
More than one Connection to the same relay may exist. One Connection may carry reads and sends authored by at most one account, even before authentication; Alice's and Bob's sends never share it. If no current Connection can serve required work, Relays creates another. Authentication never changes its identity or makes conflicting authored work compatible.
The complete Relay level exposes that compatibility constraint as `ConnectionState.required_account`. It is independent of `AuthenticationState.authenticated_as`: the first says which public key the socket may serve, while the second says which public key the relay has proved it accepted on that socket.


## Relay document
The stable Relay owns the NIP-11 document fetched from the HTTP form of its URL. It preserves accepted external fields and exposes tolerant typed projections such as a usable `self` public key. An absent or malformed optional field does not invalidate the document.
Document load state is explicit:
```rust
// Illustrative only.
pub enum RelayDocumentState {
    NotLoaded,
    Loading { previous: Option<RelayDocument> },
    Loaded { document: RelayDocument },
    LoadFailed {
        previous: Option<RelayDocument>,
        reason: String,
    },
}
```
A successful load atomically replaces the current document. A failed refresh records the failure and keeps the prior document available; failure to fetch is not proof that its fields became false. A successful document with no usable `self` key removes the prior key.
Subscriptions may express semantic demand for the relay public key through its closed query plan. First demand starts a load, and the Relay state changes only after the load state is readable. Creating a replacement physical Connection also loads the document again because reconnection is an honest new interaction with that relay. The app may call `reload_document` when it has another reason to refresh. There is no periodic expiry or refresh loop: NIP-11 supplies no change signal, so an unbroken process cannot know about a server-side change until one of these triggers occurs.
A changed usable key wakes Subscriptions, which rereads complete Relay state and reevaluates relay-author-qualified bound matches. Relays does not interpret NIP-29 or decide which events become group state.


## Connection demand
Subscriptions owns semantic read demand. Publications owns semantic send demand, produced only from each Publication's Events-accepted signed event paired with destinations already committed to its durable ledger. Relays alone turns those levels into Connections, `REQ`, `CLOSE`, `EVENT` and `AUTH` work. At assembly it attaches to both owners' wake signals and rereads their complete current demand. Those levels are its only wire-work ingress; there is no direct `read` or `send` operation through which an app or internal component can bypass the semantic owner.
Relays retains exact contributor identities rather than a naked count. Equivalent current demands may share a compatible Connection and wire operation. Removing one contributor removes only its interest. When the last semantic contributor leaves a Connection, Relays closes it; reading `fava.relay(url)` or retaining a `Relay` value creates no demand and keeps no socket alive.
A Connection is created only when current semantic demand has no compatible existing Connection. An unauthenticated Connection may carry reads and sends authored by one account. A read adds no account requirement; an authored send binds the Connection to its author. That binding is a public-key compatibility constraint, not proof that Accounts contains the key or can sign as it. An already signed Event can therefore bind and use an unauthenticated Connection without its author being an Account. Accepting an account choice for an unbound challenge also binds the Connection before signing. Once a Connection is bound to Alice, Bob's send is incompatible whether or not the relay has challenged Alice yet. A challenge on that Connection may be answered only as Alice; it cannot move to another socket. While an unbound read-only Connection's policy choice is pending, the Connection is incompatible with every authored send; new send demand uses another Connection rather than changing the binding beneath the policy.
An opened Connection starts with `required_account: None`. Assigning its first authored send atomically sets the event author before that send can become wire work. On an unbound challenge, accepting the policy's account choice atomically sets the same field while the attempt enters `Signing`. These are the only transitions to `Some`; the value never changes on that physical Connection. The challenge retains the value seen when it arrived, so an unbound challenge stays `required_account: None` even after its accepted policy choice binds the Connection.
Removing demand never rebinds an open Connection. An ended Connection retains its final requirement for inspection, while its replacement starts unbound. The value is authoritative on `ConnectionState`; wire work and `AuthenticationChallenge` carry qualified snapshots, not competing mutable copies.
Connection establishment and different Connections proceed concurrently. A slow or unavailable relay does not serialize another relay or another connection to the same relay. The first design has no finite reconnect budget: while unfinished semantic demand remains, each actual connection failure may schedule another attempt after awaited backoff. Removing the demand stops future attempts. The backoff curve is implementation policy and does not turn failure count into a relay decision or a public `AttemptsExhausted` ending. Backoff waits on a deadline already caused by failure; it never polls for demand or state.


## Connection state
```rust
// Illustrative only.
pub struct ConnectionId;
pub struct RelayState {
    pub revision: RelayRevision,
    pub document: RelayDocumentState,
    pub connections: Arc<[ConnectionState]>,
    pub reads: Arc<[RelayRead]>,
    pub sends: Arc<[RelaySend]>,
}
pub struct ConnectionState {
    pub id: ConnectionId,
    pub required_account: Option<PublicKey>,
    pub phase: ConnectionPhase,
}
pub enum ConnectionPhase {
    Open { authentication: AuthenticationState },
    Ended {
        reason: String,
        replacement: Option<ConnectionId>,
    },
}
```
A Connection exists only once a physical socket opens. `required_account` is its current public-key compatibility constraint and may name a key absent from Accounts; `None` means unbound. `Open` says only that the socket exists; it does not mean authenticated. `AuthenticationState.authenticated_as` separately records successful NIP-42 authentication and must be absent or equal to the required account. An open socket with no authenticated account is unauthenticated, never “public”; `AuthenticationAttempt::NoChallenge` says only that no challenge occasion is current. Connection establishment and backoff remain visible through waiting wire work rather than minting an identity for a socket that does not exist.
A reset is one visible Relay transition:
```text
old Connection becomes Ended with its reason
→ its authentication proves nothing about another socket
→ any replacement is a new Connection named by that ended row
→ old-Connection REQ ids, EOSE, OK and AUTH results can settle nothing
→ current semantic demand may create a new Connection
```
The ended Connection is not renamed or mutated into the replacement. It retains its final `required_account` and remains in current Relay state while current wire work or its replacement refers to it, so simultaneous resets cannot overwrite one relay-wide “latest” reset. The replacement is a new unbound Connection. Live `RelayRead` and `RelaySend` work rereads current Relay state. It is never sent a reconnect notification containing truth.


## Wire work
A Router produces ordinary supporting Query values and target-attributed relay choices, never connection or wire demand. Routing retains each supporting Query through the ordinary Subscriptions lifecycle; Subscriptions alone exposes its semantic read demand. A routed publication relay first becomes a committed Publications destination, and an `EVENT` send exists only after Events has accepted the signed candidate and Publications has consumed that result.
Before wire handoff, the first uncovered read demand starts one fixed, non-sliding assembly window. Every compatible demand that arrives before its deadline is compiled into the same immutable `REQ`. When a compatible Connection already exists, each participating `RelayRead` is `Assembling { connection }` until the request freezes. Demand without a Connection remains `WaitingForConnection`; if its assembly deadline passes first, opening a Connection hands the frozen request off without another window. The deadline is caused by the first demand and awaited; it is not a poll. Its duration is implementation policy.
After handoff, the same Relays-owned coverage relation decides whether new demand attaches to an existing `REQ` that already covers it or opens another `REQ` alongside it. A running `REQ` is never widened, narrowed or reopened. Removing one contributor leaves shared work untouched; only the last contributor sends `CLOSE`. The `REQ` id attributes `EOSE` and request coverage while Events and Subscriptions independently fan accepted events out to every matching semantic query.
A `RelayRead` current state distinguishes waiting for a Connection, assembling a request on one open Connection, waiting for authentication, a live Connection-qualified `REQ`, and `Ended`. A live request is `BeforeEose` until the relay sends `EOSE`, then `Live`; `EOSE` does not end the `REQ`. `Ended` alone carries `RelayReadEnd`: either the relay's exact `CLOSED` words or an exact `AuthenticationEnd` preserving app decline, relay refusal of AUTH, or local failure to answer. Both retain the Connection and request identity; an authentication ending also retains the exact `auth-required:` `CLOSED` that caused the wait. `RelayReadPhase` therefore has no `Stopped` variant. Subscriptions projects the same ending as `SubscriptionRelayState::Stopped`; it does not create another mutable fact or failure vocabulary.
Fava currently implements only the NIP-01 meaning of `EOSE`: the boundary from stored events to live delivery. The decoder accepts and ignores additional array elements, including NIP-67 hints. A `more` hint starts no pagination, and an `auth` hint neither marks the request blocked nor recreates it after successful authentication. Supporting those hints later requires an explicit acquisition design; they cannot be smuggled into `RelayReadPhase` as endings.
A `RelaySend` current state distinguishes waiting for a Connection, waiting for authentication, handing off, awaiting `OK`, and `Ended`. `RelaySendEnd` distinguishes accepted, refused by the relay, and locally stopped. A local stop contains only the exact authentication-required answer and `AuthenticationEnd`; accepted or relay-refused work cannot be represented as stopped. Every ending retains the Connection and exact event id. A non-authentication `OK false` is the relay's final refusal. An `auth-required:` answer instead moves that exact work to authentication waiting; a later authentication ending retains that triggering answer. Equivalent demand for the same relay and event may share wire work, but the answer returns only to matching current demand. A late `OK` from a replaced Connection cannot answer current work.
Socket loss is not a read or send ending. It ends the physical Connection and moves only current unfinished work to connection waiting. Continuing demand may create a new Connection; a read gets a new immutable `REQ` id, and a current send may hand off the same event id again because the missing `OK` cannot prove whether the relay accepted it. Old-Connection `EOSE`, `CLOSED`, `OK` and authentication results settle nothing. Work already stopped, accepted, refused or withdrawn before handoff is not recreated by reset. A withdrawn send already awaiting `OK` may consume that exact answer while its Connection remains open but is not recreated after interruption. While a live socket remains silent, the read remains before `EOSE` or live after it, and a current send remains awaiting `OK`. Neither elapsed time nor failed connection attempts become a relay answer.
The exact Rust enums remain illustrative. The distinctions are required because “waiting” cannot tell an app whether bytes were handed off, authentication is undecided, or the relay supplied a final answer. No `Cancelled` ending exists: removing Subscription demand withdraws the read, while durable Publication demand remains until a future explicit cancellation operation is designed.
An inbound `EVENT` carries a wire subscription id, but that id is not semantic ownership. Relays passes the event and serving relay into the single Events acceptance operation. Once Events commits it, Subscriptions matches that accepted truth against every active query. The wire id remains relevant only to exact request coverage and `EOSE`.


## Authentication
[Authentication](authentication.md) is Connection state owned by Relays. One app policy decides each challenge for reads and writes and chooses the account. The policy, Accounts and signers own no Connection and open none.
A `CLOSED` or `OK false` carrying `auth-required:` moves that exact wire work to authentication waiting rather than recording an ordinary relay refusal. If authentication is accepted, Relays recreates the exact `REQ` or `EVENT` work on the same compatible Connection. If the app declines, the relay refuses AUTH, or answering fails locally, only exact waiting `RelayRead` and `RelaySend` work stops with that `AuthenticationEnd`; the Relay, Connection, Subscription and Publication are not reclassified as failures. `restricted:` after accepted authentication is instead the relay's final `CLOSED` or `OK false` for that exact work.


## Routing
Relays does not decide which relay a query or publication wants. It receives semantic read demand from Subscriptions and signed send demand from Publications. [Routing](routing.md) contributes choices consumed by those owners and never sees connection state.
Keeping choices, semantic demand and wire work separate prevents socket and authentication state from learning outbox, hint or application routing policy.


## App-facing shape
```rust
// Illustrative only.
let relay = fava.relay("wss://relay.example");
let state = relay.current();
show_document(&state.document);
for connection in state.connections.iter() {
    show(connection.id, connection.required_account, &connection.phase);
}
for read in state.reads.iter() {
    show(read.filters(), read.current());
}
for send in state.sends.iter() {
    show(send.event_id(), send.current());
}
relay.reload_document();
relay.changed().await;
fava.relays();
```
A Relay handle exposes every current Connection, its account requirement and each Relays-owned wire operation for its URL. It never selects, opens or retains one; reading these handles creates no demand. Routes are inspected through the `SubscriptionSource` or Publication that already retains them, not through Relays or a second root operation.

The assembly runtime likewise waits for a Relays owner revision rather than
polling its effect queue. It drains the resulting complete effect level, then
returns each completion through `Fava`: `Connect` becomes either
`relay_connected` or `relay_connect_failed`, decoded socket input becomes
`relay_received`, socket failure becomes `relay_socket_lost`, and a
`LoadDocument { relay, load, .. }` completes through
`relay_document_loaded(relay, load, result)`. The `load` token is required:
an obsolete HTTP completion is ignored after a reload or replacement has
started a newer request. `AcceptEvent` completes through
`relay_event_accepted(relay, event)`, which delegates only to the Events
acceptance door. A successfully handed-off `Send` has no separate semantic
answer: its eventual `OK`/`CLOSED` arrives through `relay_received`, while a
write or socket failure completes as `relay_socket_lost`. Terminal wire
delivery remains a Relays fact until the runtime rereads `settled_sends` and
asks Publications to record it.


## Does not own
- event validity or replacement;
- query results or relay-author qualification;
- publication signing, routing or delivery state;
- account session state or signers;
- the app's authentication decision;
- routing or protocol-specific relay meaning.
