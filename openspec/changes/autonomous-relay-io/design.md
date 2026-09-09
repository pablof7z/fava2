## Context

see proposal.md. Relays currently exposes a passive state machine and public effects/completion entry points. Fava translates demand and bridges protocol outcomes. the fix is not to move those cross-owner reads into Relays; retained protocol operations replace the coupling.

## Goals / Non-Goals

**Goals:** concrete retained relay reads/sends; autonomous socket/document/authentication progress; public immutable operation state; correct event-acceptance ordering and receipt retention.

**Non-Goals:** query interpretation inside Relays, references to subscription/publication owners, new consent/session rules, publication completion/retirement, new store formats, or a second effect-driven public path.

## Decisions

### concrete retained operations

`Relays::read` takes a relay and concrete NIP-01 filters; `Relays::send` takes a relay and an exact signed native event. each returns a `RelayRead` or `RelaySend` handle. caller-side query routing and durable-publication admission happen before these calls. work identifiers remain stable while per-connection/attempt generations reject stale completions.

handles expose `snapshot()` and `live()` through `fava-live`. another view retains the same operation, never another REQ or EVENT. equal physical reads can be shared internally without conflating individual handle lifetimes. release of the last read/work-retaining view ends unnecessary read work; closing the relay owner ends work even if snapshots/views survive. immutable final state contains no sender, socket or store reference.

send snapshots distinguish pending work, authentication suspension, positive/negative protocol replies and stopping without a confirmed answer. lack of an ACK is not refusal. transport loss publishes one bounded attempt/stage/cause interruption fact before retry or terminal handling, independently of retained response history. keep existing transport retry decisions while reporting actual attempt outcomes; do not invent a new publication or change its identity on reconnect.

### callers retain work; Relays does not inspect callers

Subscriptions retains `RelayRead` handles for its selected concrete reads and observes their public states. the existing publication-delivery attachment retains `RelaySend` handles for committed destinations/candidates. these integrations reconcile their own registrations only when their own inputs change, then tell Relays through the operation API. there is no periodic pass and no Relays demand-source callback.

remove `ReadDemandSource`/`SendDemandSource` from the proposed design. do not pass Subscriptions/Publications through traits, closures or shared structs. remove the old whole-owner `sync` entry point rather than moving it behind those adapters.

relay-document reads also return an immutable current document/outcome and live observation through an ordinary retained document operation (`Relays::document`). this preserves existing NIP-11/relay-author consumers without handing them a mutex over connection state. document fetching and its retention belong to this packet, not to observation.

### transport definition points toward Relays

frame vocabulary and encode/decode belong to `fava-relays`. its `Transport` contract supplies asynchronous connection opening, send/receive/close outcomes and NIP-11 fetching. connection results report actual transport completion; enqueuing a frame in an mpsc channel is not proof of a successful socket write.

`fava-transport-websocket` implements that contract and depends on `fava-relays`; Relays never depends on the concrete WebSocket crate. Fava constructs and injects it. the actual WebSocket adapter stays in the transport crate. channel-backed fixtures control asynchronous completion for deterministic tests. production socket writing and incoming-channel delivery run as separate cancellation-aware tasks so either direction progresses under backpressure and close interrupts both blocked paths.

### autonomous progress without lock-held I/O

Relays owns connection tasks, incoming frames, pending writes and protocol/backoff deadlines. notifications, I/O readiness and real deadlines wake those tasks; timers do not rescan upstream owners. retain the existing state-machine algorithms where they agree with these boundaries.

serialize protocol order per connection while doing store I/O, signing and transport operations outside owner locks. synchronous store operations must not block the whole reactor's ability to progress unrelated connections; dispatch them to appropriate blocking execution and join their outcomes in connection order. awaiting a change must not keep the last producer alive through a self-owned task cycle.

### EOSE is a wire fact, not a storage-success shortcut

track the incoming sequence with an ordered EOSE boundary. record that EOSE arrived, but process its initial-response result only after preceding event acceptance is settled; later live events do not delay or alter that result. an invalid event is rejected by Events and is not inserted; it does not become an ordinary matched value. a failed/indeterminate store operation is different: preserve the EOSE fact and settle the boundary to a typed failed local-acceptance outcome, never present a successful empty read or leave the result permanently pending.

the wire phase is acquisition state: after REQ write it is `Receiving` whether the initial-response boundary is unprocessed, successful or failed. one processed boundary record names its attempt and survives reconnects, while one exact immediately previous attempt preserves interrupted wire facts without OR-reducing unrelated attempts. EOSE means an initial response ended, not that a relay disclosed every matching event. this packet reports the facts; recent-check eligibility is deferred. no second event database or private acceptance path is introduced.

### explicit authentication, scoped to the attempt

keep the current explicitly supplied authentication policy and signing binding. Relays constructs NIP-42 events and owns connection/challenge sequencing. signing availability is observed through its existing boundary, not polled. supplied decisions identify which existing signing access may be used; no hidden identity selection or new session registry is introduced.

policy futures, signing and store acceptance occur outside locks. after signing and validation, Relays installs the AUTH event ID as the current expected acknowledgement before creating the transport-write future; receipt ordering is therefore independent of scheduler selection and round-trip assumptions. AUTH socket-write completion records only transmission; authentication succeeds only on the positive `OK` naming the current challenge's AUTH event. a newer challenge supersedes the expected acknowledgement and pending write, a negative current acknowledgement is remote refusal, and an authentication-required CLOSED/negative EVENT reply suspends rather than terminates allowed negotiation. after successful authentication Relays resends the retained REQ or exact EVENT and continues ordinary response handling. results from a superseded connection, challenge or cancelled operation are ignored. authentication events neither enter the publication queue nor ordinary Events acceptance.

### terminal outcome retention and durable delivery

the delivery attachment invokes `send` only after the existing durable destination/candidate admission succeeds. it holds the send handle until `Publications::record_delivery` confirms the result was committed. a store failure leaves that handle and its factual result retained; retry/resume follows the existing owner policy, not a timer in this attachment.

terminal send state remains readable on retained handles even after wire work ends. once the attachment records it, its reference may be released; app-held views may still read their immutable receipt. do not add an unbounded global `settled_sends` queue. dropping an observer is not durable publication removal. shutdown can still lose an uncommitted in-memory receipt; it does not prove relay nonacceptance or authorize blind republication.

### integration is not protocol pumping

Fava assembles dependencies and the existing durable-delivery attachment. it no longer drains effects, advances a clock or injects socket/authentication completions. subscriptions retains operation handles and maps their public snapshots to query source outcomes. neither consumer receives a relay mutex or internal connection table. remove obsolete trait adapters when concrete public operation views replace them, not by exposing internals.

## Risks / Trade-offs

- [wire versus durable lifetime] → hold a small terminal send state through durable recording, without retaining active socket work. test store failure between ACK and record commit.
- [concurrency] → per-connection ordering plus independent I/O tasks; verify one blocked acceptance does not stall unrelated connections. do not infer performance from architecture alone.
- [shutdown] → freeze operation snapshots and close producers independently of retained readers; stop deadlines and release transport resources. no claim of whole-queue exactly-once recovery.
- [intermediate public APIs] → migrate old effect consumers and remove that path in the same change; no passive-mode compatibility switch.

## Migration Plan

implement after the observation primitive. add operation handles and the injected transport contract; implement autonomous execution; migrate subscription acquisition and the existing durable-delivery attachment; remove the old effect/completion APIs; migrate examples and deterministic fixtures. integrate this packet before query extraction and then pure routing. it supplies the public document/read outcomes and preserved acceptance history required by their source adapters. this chosen order serializes subscriptions/Fava edits; this packet needs only the current executor's concrete filters/events, not the new query language.
