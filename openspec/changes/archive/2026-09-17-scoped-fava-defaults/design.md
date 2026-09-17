## Context

Fava is cloneable and already holds cloneable owner handles. Context is split
across `with_account`/`ActingAs`, `to`/`WriteAt`, and relay selectors on
`Request`. Those paths duplicate facade behavior and make mutable defaults
awkward.

The public input is one partial value:

```rust
Scope {
    account,
    sources: Sources {
        relays,
        on_relays,
        exclusive_relays,
        cache,
        routing,
    },
}
```

`on_relays` and `exclusive_relays` contain ordinary `RelayUrl` sets. They
do not contain connected relays or live values.

## Goals / Non-Goals

**Goals:**

- one partial Scope and one resolved context;
- shared mutable defaults for future operations;
- independent scoped snapshots;
- identical ordinary and scoped operation behavior;
- explicit separation between relay demand and admitted provenance;
- history-free observations that still see future admissions; and
- minimal reuse of current owner lifecycles.

**Non-Goals:**

- retargeting existing handles when defaults change;
- making Scope or individual source fields live;
- account-session redesign;
- publication, subscription, routing, or shutdown ownership redesign; or
- contextual convenience aliases.

## Decisions

### 1. Scope is partial; ResolvedScope is complete

`Scope` uses ordinary optional fields for boolean/set overrides and `Update<T>`
where inheritance must differ from explicitly clearing a nullable value.
`ResolvedScope` starts with no account override, relay work enabled, no
explicit or exclusive relays, cache enabled, and routing enabled.

Normalization is deterministic:

1. Explicit fields override inherited fields.
2. `exclusive_relays` supplies `on_relays` only when the same Scope omits
   `on_relays`.
3. Supplying either URL field defaults routing to false when that Scope omits
   `routing`.
4. Explicit `routing` always wins.

### 2. Defaults are shared; handles are snapshots

Fava stores `Arc<Mutex<ResolvedScope>>`. `apply(scope)` locks once and merges
the normalized partial value. `scoped(scope)` locks once, clones the current
resolved value, unlocks, applies the local Scope, and constructs a
`FavaHandle` from cloned owner handles.

No owner work happens while the defaults lock is held. Later `apply` calls
affect later ordinary calls and handles only.

### 3. Every facade operation lives on FavaHandle

`FavaHandle` implements `sign`, `publish`, `query`, `count`, `watch`,
and `subscribe`. Each ordinary Fava method creates a default handle and
forwards to it. Owner behavior never branches on whether the caller explicitly
used `scoped`.

| Operation | Context used |
| --- | --- |
| sign | account |
| publish | account, relays, on_relays, exclusive_relays, routing |
| query/count | cache, exclusive_relays |
| watch | cache, exclusive_relays |
| subscribe | account, relays, on_relays, exclusive_relays, cache, routing |

### 4. Demand and provenance are independent

`on_relays` adds explicit REQ or publication work. With routing enabled,
router destinations are unioned with it. `exclusive_relays` filters signed
read records by retained relay source and intersects publication destinations.

`relays = false` suppresses all relay REQ/publication work. It does not stop a
watch or subscription from observing future events accepted by other work.

### 5. Cache false is history-free, not event-blind

Events watches accept `include_history` plus an optional source constraint.
History-enabled opening remains register-before-query. History-disabled opening
registers first and skips the store query, preserving the no-gap boundary for
future accepted events. Filter expansion also avoids historical backfill when
history is disabled.

### 6. Account context reuses existing owners

Sign and unsigned publication pass the resolved account to Accounts without
changing current selection. Signed Events retain their author. Subscription
relay demand carries the fixed account as required read-authentication context;
Relay and the existing policy still own authentication decisions and Accounts
still owns signing.

### 7. Reactive protocol helpers stay below the Fava facade

Scope relay sets are deliberately snapshots. A protocol projection that
already owns a reactive relay set may give that input to the lower
Subscriptions owner, whose existing Core/network task reconciles REQs. This is
not a Fava contextual shorthand and does not put relay selectors back on
`Request`.

### 8. Delete alternate facade paths

Remove `with_account`, `ActingAs`, `to`, `WriteAt`, public
`Request::from`/`only_from`, and the old scope policy enums. Repository
callers use `Scope` plus `scoped` or `apply`; no aliases remain.

## Risks / Trade-offs

- The defaults mutex adds a small synchronous snapshot cost. It is never held
  over owner work.
- Cache-free observation can be implemented incorrectly as “never touch
  Events.” Tests distinguish skipped history from future event delivery.
- Account-specific read demands must not share a physical connection
  incorrectly. RelayPool keys account-bound connections separately.
- Source-only updates can make an existing Event newly eligible. Events tests
  cover newly retained provenance.
- Removing contextual wrappers is breaking by design; all repository callers
  migrate in the same change.

## Migration Plan

1. Replace policy-shaped scope values with partial/resolved account and source
   values.
2. Extend Events history/source watch semantics.
3. Add shared defaults and FavaHandle forwarding.
4. Project context into signing, publication, reads, subscriptions, and AUTH.
5. Migrate repository callers and delete alternate contextual APIs.
6. Run focused, workspace, Bazel, parity, dependency, and strict OpenSpec
   gates.
