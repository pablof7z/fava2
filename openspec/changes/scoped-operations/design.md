> Reconciled with `separate-relay-event-ownership`: every type shape below uses
> the non-generic event owner and facade. Scoped operation attributes do not
> expose storage or relay assembly.

## Context

See `proposal.md` for motivation. Today `Fava` exposes several wrappers for account and relay selection, public watch bypasses subscriptions, `Publications::unsigned()` exposes an internal collection, and `fava-subscriptions` owns event observation together with routing, connections, physical REQs, retries, replies, and EOSE state.

The existing lower owners already establish the useful boundaries:

- `fava-events` accepts only verified Events, persists them, and wakes accepted-event watches;
- Publications durably owns local publication progress and calls `Events::accept` after signing;
- routing owns changing routes; and
- each relay owns its connection, physical REQs, sharing, replies, EOSE, CLOSED, and release.

## Goals / Non-Goals

**Goals:**

- one attribute-carrying value for every Fava operation;
- one decision-making implementation per operation;
- one public Event observation path for watch and subscribe;
- pre-signature observation using `Event`, without weakening accepted-event ingest;
- subscriptions that retain owner demands without duplicating their protocol state;
- explicit shutdown ownership.

**Non-goals:**

- cache-off operation semantics;
- making every attribute live;
- scoped policing of direct relay handles;
- changing accepted-event verification, persistence, or deletion rules;
- changing physical REQ sharing rules already owned by relays;
- compatibility aliases for the APIs removed here.

## Decisions

### 1. Scope is an attribute bundle, not a policy model

`Scope` contains the attributes an operation may use: account, whether relays are used, an explicit relay set when present, and admitted sources when restricted. An unset explicit relay set means routing chooses; `use_relays = false` means no route or relay demand is placed. These are ordinary values, not `NetworkPolicy`, `VisibilityPolicy`, or `CachePolicy` states.

The concise methods construct the same values:

| Method | Attributes |
| --- | --- |
| `account(a)` | account A |
| `via(rs)` | explicit relays RS |
| `only(rs)` | explicit relays RS; admitted sources RS plus local |
| `no_relays()` | relay use false |
| `local_only()` | admitted source local |

Composition is inner-over-outer. `only(hosts).no_relays()` therefore retains the source restriction while placing no relay demand. A modifier accepting a live relay set keeps that set live for a long-lived subscription; this does not make unrelated attributes live. An explicit empty relay set also produces no relay demand for a read, but remains distinct from `use_relays = false`: publishing to an explicit empty set retains the empty-destinations error, while `no_relays().publish` is deliberately local.

`Scope` remains the type defined by the `fava-scope` leaf crate, and `fava` depends on that crate. Defining another attribute type in `fava` would give one idea two names.

`no_cache` is removed from this change. Its previous meaning crossed observation, relay replay, accepted-event persistence, and physical sharing. No app requirement here earns that machinery.

### 2. Both receivers forward into one operation

Stable Rust cannot make one inherent method declaration belong to both `Fava` and `FavaHandle`, cannot overload `Fava::subscribe`, and loses wrapper attributes after dereferencing to `Fava`. Therefore both public types declare the operation methods, but neither declaration contains decisions.

Illustratively:

```rust
impl FavaHandle {
    pub fn subscribe(&self, filters: Filters) -> Result<Subscription, Error> {
        subscribe(&self.owners, &self.scope, filters)
    }
}
```

`Fava::subscribe` calls the same private operation with default attributes. The function name and fields above are illustrative; the invariant is one implementation receiving owners, attributes, and arguments. Async results own what they need so a future created from a temporary scoped handle does not borrow that temporary.

`Fava` is not cloneable and owns shutdown. `FavaHandle` is cloneable, has no shutdown operation, and observes the shared closed state. Shutdown stops the owners even while handles remain; later handle operations fail as closed.

Lower crates never receive `FavaHandle`. The Fava operation reads its attributes and gives each owner only the arguments that owner understands.

### 3. Publications answers filtered Event observations

Before signing, Publications builds the final Event id and retains an `Event` whose signature is all zeroes. Nostr event ids and filter matching exclude the signature, so this value has the signed Event's identity and matches ordinary filters. It is not cryptographically valid.

Publications exposes two observation primitives:

- read the current pre-signature Events matching filters; and
- await a change, then reread.

It does not expose its collection. `Publications::unsigned()`, the `Unsigned` alias, and the public unsigned result variant are deleted.

An all-zero signature Event never enters `Events::accept`, accepted-event storage, relay sending, or deletion application. `Events::accept` keeps verifying signatures before persistence.

### 4. Subscriptions combine two owner levels

`fava-subscriptions` owns the public event observation. It reads accepted matches from `fava-events` and pre-signature matches from Publications, follows both change signals, and derives one current map of public `Event` values.

Opening registers both change sources before reading either current level. It then drains changes that occurred during the reads before exposing the initial result. Notifications are edges only; every wake causes a current-level reread. Nothing polls.

The merge rules are:

1. for the same id, an accepted signed Event wins over the Publications Event;
2. for different ids sharing a replaceable or addressable coordinate, normal Nostr `created_at` then id ordering chooses the visible Event;
3. removing a Publications Event reveals any accepted Event it had hidden; and
4. a pre-signature deletion is only an observable Event and causes no removal.

The two input maps remain derived from their owners. There is no pending row in `fava-events` and no second public event type.

Signing success already has the required order:

```text
Events verifies, persists, and wakes with signed E
Publications records acceptance, removes pre-signature E, and wakes
```

The temporary overlap is deliberate: the accepted same-id Event wins. Signing failure removes the Publications Event and wakes, revealing an older accepted coordinate winner when one exists.

### 5. Subscribe retains demands; owners perform the work

Every subscribe call opens the event observation. When `use_relays` is false, it stops there: no route demand, relay acquisition, network task, or empty relay state exists.

When relay use is enabled:

- an explicit relay set becomes relay demands carrying the subscription filters; or
- otherwise the operation places one route demand, and each `(relay, filters)` in its current route becomes a demand on that relay.

The existing `Route` is the route demand. The existing relay `Req` is the filter demand, but its reply-only stream is insufficient: something attaching now cannot read whether it is waiting, asked, Eosed, or Closed. `Req` therefore gains a current state and a change wake. Relay code alone moves that state as connections, physical requests, EOSE, and CLOSED change.

The subscription retains `Route` and `Req` values and derives its public relay results from their current levels. It does not own connections, physical REQ ids, sharing tables, retry loops, forwarding tasks, EOSE maps, or CLOSED maps. A route change adds required relay demands before obsolete ones are released when avoiding a gap requires it. Dropping the subscription releases its observation and demands; routing and relays perform cleanup.

This extends the existing relay primitive instead of adding a subscription-specific protocol path. Reply notifications may wake a reader, but only the REQ's current state says what is true.

### 6. Public watch is no-relay subscribe

`Fava::watch(filters)` and `FavaHandle::watch(filters)` call the same subscription operation with relay use disabled. The direct facade delegation to `Events::watch` is removed. Internal accepted-event watches remain an input to the combined observation; they are not a second public behavior.

The public return shape is therefore `Subscription`, including pre-signature Events and same-id promotion. The raw accepted-event `Watch` is no longer re-exported as the app's watch result.

Public `query` and `count` read the same merged current level without retaining an observation. This keeps query, count, watch opening, and subscription opening predictable. The internal `fava-events` query remains accepted-only.

### 7. Migration is a replacement

Remove `ActingAs`, `WriteAt`, the private `Where`, `Request::from`, `Request::only_from`, `Publications::publish_as`, `Publications::unsigned`, `Match::Unsigned`, reply-only REQ observation, and the policy enums with no aliases. Remove `Fava`'s current `Clone` implementation and migrate every retained app reference to an explicit `FavaHandle`. Migrate callers directly to scoped attributes and raw `Event` subscription payloads.

## Risks / Trade-offs

- **More facade declarations.** Stable Rust requires them. → mechanically test that ordinary and scoped calls reach one instrumented implementation.
- **Two-source opening races.** Separate owners cannot provide one atomic snapshot. → register both wakes first, reread complete levels, and drain intervening changes before exposure.
- **Temporary signed/pre-signature overlap.** Both owners briefly report one id. → accepted signed wins for that id.
- **Subscriptions still know demand handles.** This is intentional composition, not protocol ownership. → forbid connection, physical REQ, retry, EOSE, and CLOSED state in `fava-subscriptions`; read those facts from `Route` and `Req`.
- **REQ observation changes.** Existing callers consume EOSE and CLOSED as stream items. → migrate them to current state plus change wakes in the same replacement; leave no reply-only alias.
- **Removing cache scope narrows the proposal.** → design cache participation separately only when an app requirement can justify its cross-owner cost.

## Migration Plan

1. Compile-spike the complete `Fava`/`FavaHandle` method matrix and temporary async ownership.
2. Replace the scope policy enums with ordinary attributes and wire `fava-scope` into `fava`.
3. Add Publications filtered reads and change wakes using empty-signature Events.
4. Give relay `Req` a current state and change wake.
5. Rebuild subscriptions as two-source observation plus retained `Route` and `Req` demands.
6. Add `FavaHandle`, redirect public watch, and remove old wrappers and raw unsigned APIs.
7. Migrate callers, update documentation, and run all Cargo, Bazel, parity, and strict OpenSpec gates.
