> Reconciled with `separate-relay-event-ownership`: scoped handles use the
> non-generic `Fava`, `Events`, and publication handles. Scope never carries or
> selects an event-store implementation, relay context, or publication record.

## Why

Fava expresses one operation through several unrelated wrappers and request fields, while subscriptions duplicate work already owned by routing and relays. The result is hard to predict: scoped calls can diverge from ordinary calls, local watch bypasses subscription behavior, and pre-signature publications appear through a separate public event shape.

## What Changes

- Add one cloneable `FavaHandle` carrying ordinary operation attributes. `Fava` remains the unique shutdown owner.
- Make `scoped(attributes)` the complete form. `account`, `via`, `only`, `no_relays`, and `local_only` only construct the same attributes and return the same `FavaHandle`.
- Give `Fava` and `FavaHandle` thin method declarations that reach one decision-making implementation for each operation. Scoped methods contain no operation decisions.
- Remove `NetworkPolicy`, `VisibilityPolicy`, `CachePolicy`, `Where`, `ActingAs`, and `WriteAt`. Relay use is the `use_relays` attribute; explicit relays and admitted sources are ordinary attributes.
- Make public `watch(filters)` exactly subscription behavior with relay use disabled.
- Replace the public unsigned-publication map and unsigned result variant with filtered Publications reads that return `Event` values carrying an empty signature.
- Keep pre-signature Events outside accepted-event ingest. Subscriptions combine Publications and accepted Events, then promote the same id when its signed Event is accepted.
- Remove connection, physical REQ, retry, EOSE, and CLOSED ownership from `fava-subscriptions`. A subscription retains route and relay demands; routing and relays own their changing facts and protocol work.
- Give each relay REQ a readable current state and a change wake so subscriptions do not infer or copy relay progress from missed replies.
- **BREAKING** remove the old wrappers, request relay selectors, policy enums, raw unsigned publication access, special unsigned subscription result, and reply-only REQ observation.

## Capabilities

### New Capabilities

- `scoped-operations`: one attribute-carrying Fava value, concise attribute constructors, operation forwarding, and explicit lifecycle ownership.

### Modified Capabilities

- `event-subscriptions`: public watch and subscribe use one observation path over accepted Events and Publications, while subscriptions retain owner demands rather than owning relay protocol work.
- `relay-access`: REQs expose their current waiting, asked, EOSE, or CLOSED state as relay-owned truth plus a change wake.

## Impact

- Revises `fava-scope`, `fava`, `fava-publications`, `fava-subscriptions`, and REQ observation in `fava-relay`.
- Uses the existing accepted-event contract in `fava-events`, existing `Route` demand, and existing physical REQ ownership in relays.
- Migrates routers, protocol crates, tests, examples, and documentation with no compatibility aliases.
