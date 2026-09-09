# Relays

Relays owns autonomous, retained operations against concrete Nostr relay URLs. A caller requests a read, send, or NIP-11 document and retains the returned handle for as long as that work is needed.

This page describes the committed shared-connection slice (`380716b`). Per-relay
REQ grouping and awaited shutdown are subsequent slices tracked in the
[resource-demand plan](resource-demand-plan.md), not yet claimed complete here.

## Public operations

```rust,ignore
let read = relays.read(relay.clone(), filters);
let send = relays.send(relay.clone(), signed_event);
let document = relays.document(relay);

let current = read.snapshot();
let mut changes = read.live();
changes.changed().await?;
```

Each handle has one stable `OperationId`. Cloning it or attaching another live view observes and retains the same operation. A snapshot is a non-retaining immutable value. Releasing the last retaining view stops unfinished work without affecting other retained operations. Explicit shutdown or dropping the last `Relays` owner cancels connections, backoff/deadline waits, and document fetches even when operation handles survive; observations close and their final snapshots remain readable.

A read records connection and socket-write progress, its attempt number, current-attempt response facts, and the exact immediately superseded attempt rather than a synthetic aggregate. Transport failures first publish `Interrupted` with the attempt, operation stage, and cause; the same bounded fact remains in `last_interruption` when retry begins. It is independent of the one retained `RelayProcessedInitialResponse` across reconnects. That response record names its attempt, snapshots only response facts through the ordered EOSE boundary, and reports either success or a typed failed/indeterminate acceptance outcome. A late reader can therefore distinguish a processed response from a prior attempt where EOSE arrived but acceptance was still pending when the connection ended.

Relays submits every incoming event to the shared Events acceptance boundary outside relay locks. After the REQ write, `RelayReadPhase::Receiving` describes acquisition only; consumers cannot infer initial-response success from it. EOSE arrival becomes visible on the current attempt immediately, while the boundary result is processed only after acceptances for events preceding that EOSE settle. A failed or indeterminate preceding acceptance produces a settled failure result, not a permanently pending phase. Events ordered after EOSE are live input: their acceptance may block or fail without delaying or changing the already processed initial-response record.

A send records connection, completed socket write, authentication suspension, waiting for a reply, relay acceptance/refusal, or an unconfirmed ending. Once the EVENT write is submitted, a write error, socket loss or the real reply deadline is Unconfirmed: a transport error does not prove that zero bytes were sent. Only pre-write connection failure can retry without a new delivery decision. Its bounded interruption record attributes transport loss separately from the terminal outcome. Connection and operation generations keep obsolete asynchronous results from changing current work.

A document operation exposes `Loading`, `Present`, `Missing`, and `Failed`. The present value preserves the JSON and parses a usable `self` public key. `refresh()` performs another fetch on the same retained identity. No periodic refresh or polling is used.

## Consumer ownership

Subscriptions owns query meaning and selected read demand. It reconciles its own current selection into concrete retained read/document handles and observes only their public snapshots. Publications owns durable destination admission and signed event identity. Fava's delivery attachment creates a concrete send only after those facts commit, then retains the send result until delivery recording commits.

Relays never receives Subscriptions, Publications, their owner graphs, or a callback that scans upstream demand. Routing never supplies wire work. Releasing relay work does not retire a Publication.

## Transport direction

Frame vocabulary and codecs live in `fava-relays` with injected asynchronous contracts for connection opening, socket-write completion, incoming frames, close, and document fetches. `fava-transport-websocket` implements those contracts and depends on Relays; Relays has no dependency on the concrete adapter. Its NIP-11 implementation uses the asynchronous `reqwest` client for HTTP/TLS, redirects, and framing, with a real deadline and streamed bounded response body; dropping the operation cancels its request future.

`connection.rs` owns physical connect, retry, receive dispatch, session AUTH and
teardown. Read/send operations retain generic claims and own their protocol
progress. The first claim starts connection establishment immediately. Releasing
one leaves other claims intact; the final claim ends attempts/backoff or releases
the session. No zero-demand idle timer keeps an otherwise unneeded socket alive.

Explicitly non-authenticating `Relays::new` work shares compatible connections.
Opaque custom authentication policies stay isolated through that same owner
implementation; equal URLs or absent required-account values do not imply consent.
Independent sends of the same event use different sessions because wire `OK`
identifies an event, not a local delivery episode. Used send identities are never
reused on that session. At its finite history limit, new sends acquire another
owner while retained reads/work continue.

Each operation drives I/O from readiness notifications and real retry/protocol deadlines. Socket, document, signing, and store futures execute outside owner locks. The production adapter drives socket writes and incoming delivery in separate cancellation-aware tasks: either direction can progress while the other is backpressured, and close interrupts both a blocked socket write and a blocked incoming-channel send. Separate operations can progress independently when one event acceptance or authentication decision is delayed. The channel-backed fixture exposes the same explicit connect, write-completion, incoming, close, failure, and document controls used by production.

## Authentication

An inbound NIP-42 challenge is passed to the explicitly supplied `AuthenticationPolicy` with the relay, challenge text, attempt, and the send author's required account when applicable. The chosen account must match that requirement. Signing waits on Accounts' availability notification, not a poll, while the operation continues receiving frames. After validation, Relays installs the AUTH event ID as the current expected acknowledgement before giving the frame to the transport. A newer challenge replaces that identity and pending write, making the older acknowledgement irrelevant; a disconnect cancels it. Socket-write completion of the kind 22242 AUTH event is not authentication success. Relays waits for the matching current `OK`, distinguishes remote refusal from local policy/signing failure, and only then resumes a REQ or EVENT that the relay rejected as authentication-required. The authentication event is not a Publication and is never accepted into Events.

Session AUTH is one connection-owned exchange. Each operation retains its own
resumption generation: completing an older original write cannot clear a newer
auth-required rejection. Readiness and AUTH success are not broadcast permission
to replay completed sends.

## Boundaries

Relays does not own query interpretation, routing choices, publication admission/retirement, event storage, Accounts/session policy, or consent. Fava assembles these owners and the production adapter; applications retain operations and observe state without pumping effects or injecting completions.
