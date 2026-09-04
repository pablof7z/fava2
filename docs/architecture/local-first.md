# Local-first operation

After Fava accepts an app action, its local consequences become visible immediately; network availability determines only when outside work can progress.

Local-first is not another owner. It is the consequence of each owner committing its own truth before depending on another owner or an outside effect.

## Accepting a publication offline

`publish` asks Publications to accept one app intention. Acceptance commits the intention, assigns its stable publication id and makes it available to Subscriptions in one local transition.

No connection, route, signature or relay answer is required for acceptance. If local persistence fails, acceptance fails and nothing becomes visible.

Being offline does not itself make a publication unsigned. A local signer may still sign. If the chosen signer is unavailable because it needs the network, the publication remains accepted and awaiting that signer.

## Immediate visibility

Subscriptions derive matching results from Publications as well as Events. An accepted kind `1` with a `p` tag therefore appears immediately in every open subscription whose known filters match it.

```rust
// Illustrative only.
let notes = fava.subscribe(
    Query::events()
        .kinds([1])
        .tag_values("p", [bob]),
);

let publication = fava.publish(
    EventBuilder::new(1).tag(["p", bob]),
).await?;

// No network round trip is needed.
notes.current().result;
publication.current();
```

Before signing, the subscription entry is a pending projection of the publication. It carries the known author, kind, tags and content, its publication id, and the fact that no event id or signature exists yet. It is not copied into Events and is not presented as a verified Nostr event.

Only known fields can satisfy a filter. A filter by event id cannot match before signing creates that id.

When signing succeeds, Publications records the signed materialization and candidate event id. The pending projection remains visible and is still not an accepted event. Events then verifies and commits the signed event independently, without waiting for a relay.

That commit may briefly overlap with the still-eligible pending projection. Subscriptions correlates the two through Publications' stable publication id and current materialized event id, exposes the Events-owned match and suppresses the Publication match. After Events returns committed acceptance, Publications retires the projection in its next local transition. The app never sees both as two actions and never sees a gap.

Local Events acceptance records no relay occurrence. An `only_from` selection therefore excludes every pending stage and the locally accepted event until Events records an occurrence at the required relay.

## Work continues from current state

Acceptance exposes facts and needs. It does not run a publishing pipeline.

For the offline kind `1` example:

```text
Publications accepts the intention
→ matching Subscriptions show its pending projection

Routing immediately exposes r1 from the app router
→ r2 from the acting author's cached kind 10002
→ r3 from the first recipient's cached kind 10002
→ another recipient has no accepted list and remains unresolved

Publications atomically acquires r1, r2 and r3
→ while the publication is unsigned, no send demand exists

Accounts later reports the signer available
→ Publications asks that signer
→ Publications records the signed candidate; its pending projection remains visible
→ Events independently verifies and commits the signed event locally
→ matching Subscriptions prefer the Events-owned match during any overlap
→ Events returns committed acceptance to Publications
→ Publications retires the pending projection in its next transition
→ Publications exposes semantic send demand for r1, r2 and r3
→ Relays translates it into EVENT wire work
→ it connects and sends when each connection permits
→ an authentication challenge changes that connection's auth state
→ the app policy decides whether and as whom to authenticate
→ relay answers return as relay and publication state

The discovery indexer later becomes reachable
→ the supporting explicit subscription receives the later recipient's kind 10002
→ Events accepts the list naming r4
→ Routing adds r4 and wakes Publications
→ Publications durably acquires r4 under the existing publication id
→ because the signed event already exists, Publications exposes send demand for r4
→ Relays sends that same event id to r4
```

Independent transitions may overlap, but their declared gates remain ordered: a destination must be committed, Events must accept the signed candidate, and Publications must consume that result before send demand exists. `r1`, `r2` and `r3` can complete while discovery is unreachable; their outcomes survive the later acquisition of `r4`. No root loop advances the sequence, and Publications does not fetch relay lists, open sockets, implement authentication or classify connection failures.

## Failure boundaries

A missing kind `10002` remains unresolved while any required discovery source has not completed replay. Other current destinations continue without waiting for it.

An accepted kind `10002` that selects no applicable relay is known-empty. No accepted list after an exact indexer reaches `EOSE` is only absence from that source's stored replay. It is not an empty list or proof of global absence, and the live subscription may still receive a list later.

A connection failure belongs to Relays. It changes connection state and the affected wire work, not the accepted publication or its local visibility. Other relay destinations continue independently.

An authentication refusal ends only work that required that authentication. A signing refusal ends signing. Neither rewrites the original app intention into a claim that the local publication never existed.

Relay silence is not acceptance or rejection. The publication retains each destination and its current outcome so the app can read what is true now.

## Restart

Durable Publications reconstructs accepted work, acquired destinations, signed materialization state, pending-projection eligibility and recorded outcomes after restart. When Events acceptance had already been consumed, it resumes only unfinished delivery without waiting for routing to rediscover those destinations. When a signed candidate still awaits that result, Publications exposes no send demand and may replay Events acceptance idempotently. Subscriptions reads both current owner states: it immediately derives the pending projection when no accepted Event exists, or prefers the accepted Event during an overlap. Implicit Routing and unresolved discovery are rebuilt from the publication description.

Nothing polls for another owner to catch up. Signals wake dependants; dependants reread current state.
