## Why

Operation context is currently split across `Fava::with_account`, `Fava::to`,
`Request::from`, `Request::only_from`, cache behavior and relay authentication.
The pieces neither compose nor reliably reach nested work, while the proposed
`fava.scoped(Scope::new()...)` spelling makes ordinary operations unnecessarily
ceremonious.

## What Changes

- Add one immutable, nestable `Scope` model and one clonable `FavaHandle` over
  the app's existing owners. `Fava` remains the unique shutdown owner;
  `FavaHandle` performs operations under inherited context and never shuts the
  app down.
- Add concise modifiers on both `Fava` and `FavaHandle`:
  - `account(account)` selects an account;
  - `via(relays)` uses exactly those relays without restricting visible results;
  - `only(relays)` uses exactly those relays and restricts visible results to
    them plus locally accepted events;
  - `no_relays()` initiates no relay work;
  - `no_cache()` neither reads nor writes the event cache;
  - `local_only()` restricts visible results to locally accepted events.
  Each modifier returns the same `FavaHandle` and delegates to the same scope
  merge. `scoped(Scope)` remains the advanced entry point for reusable and live
  scopes.
- Replace the independent `relays`/`relay_set`/`exclusive` booleans with
  explicit resolved network and visibility policies. There is no bare public
  `exclusive()` state: `only(relays)` and an explicit local-only scope state
  express complete source policies.
- Enforce relay policy through direct relay access as well as subscriptions and
  publications. Relay-disabled work never connects; explicit relay scopes
  reject direct access outside their set.
- **`fava.watch` is sugar, not a second path (owner directive, Sep 15):** `FavaHandle::watch(filters)` SHALL be exactly `no_relays().subscribe(filters)` — one subscription code path; the facade's current direct-to-`Events::watch` delegation is removed when `FavaHandle` lands. A subscription whose scope demands no relay work SHALL cost no more than today's raw watch (no routing pass, no network task, no REQ bookkeeping) — that equivalence is the contract that makes the sugar honest; the separate path existed because `subscribe()` overpaid in the no-relay case, and that defect is fixed here.
- **Visibility is expressed only through scope (owner directive, Sep 15):** `Fava::query`/`Fava::count` lose their explicit `sources` argument at the facade; restricting results to relays or to locally accepted events is expressed by the handle's scope (`only`, `local_only`, `scoped(VisibilityPolicy)`), which the facade projects into the internal sources restriction. The internal `EventStore::query(filters, sources)` keeps its parameter — it is the owner-level projection, not an app-facing expression. The interim signatures (`query/count(filters, sources)` landed by `event-ingest-matching`) are replaced here.

- Keep one public scope vocabulary but project it into the narrow inputs each
  owner needs. Event stores and other low-level owners do not depend on
  unrelated account or network fields.
- Define live-context, cache-off replay, cross-scope delivery, authentication
  defaults and locally accepted event behavior completely.
- **BREAKING** remove `Fava::with_account`, `ActingAs`, `Fava::to`, `WriteAt`,
  `Request::from`, `Request::only_from`, `Where` and
  `Publications::publish_as`. `Fava` does not dereference to `FavaHandle` and
  `fava.clone()` remains invalid.

## Capabilities

### New Capabilities

- `scoped-operations`: `Scope`, `FavaHandle`, concise modifiers, nesting, live
  scopes, lifecycle ownership, account/authentication, cache, network and
  visibility behavior.

### Modified Capabilities

- `event-subscriptions`: subscription relays and live source visibility come
  from the handle's scope rather than `Request`.
- `relay-access`: direct and subscription relay work enforces scoped network,
  account and cache policy.
- `event-ingest`: watches follow scoped visibility, cache admission is exact,
  and cache-off relay replay is not timing-dependent.

## Impact

- New `fava-scope` leaf crate and public `Scope`/`FavaHandle` API.
- Changes across `fava`, publications, subscriptions, relay access, routing,
  event matching, event-store source selection, routers, protocol crates and
  examples.
- All old account and relay-selection wrappers are removed in the same
  migration; there is no compatibility layer.
- This change lands after `event-cache-stores` and `event-ingest-matching`, whose
  contracts it revises before implementation.
