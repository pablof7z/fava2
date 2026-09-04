# Reactive feed: one query, one handle

This is the approved app-facing target for a query whose inputs change while it remains open. It is architecture evidence, not a claim that the runtime plan is implemented.

The app asks for the current NIP-29 state of every simple group bookmarked by people followed by the current account:

```rust
let groups = simple_groups::bookmarked_by(
    follows::followed_by(CurrentAccount::key()),
);
let states: Query<SimpleGroupState> = simple_groups::state_of(groups);
let subscription = fava.subscribe(states);

render(subscription.current());
loop {
    subscription.changed().await;
    render(subscription.current());
}
```

The app opens one final `Query` synchronously, renders current local state and thereafter responds only to the handle's edge signal by rereading its latest complete level state. It never opens an intermediate Subscription, copies a snapshot into another query, manages an array of child queries or polls.

## Required behavior

- `CurrentAccount::key()` and both protocol combinators remain nodes in the final query's closed structural plan.
- A follow-list change adds or retracts only the values, selections and results that lose their last contributor.
- Each usable kind `10009` `group` row yields one complete `(group id, relay)` value.
- `state_of` binds both `d` and `only_from` from that value. Equal group ids at different relays remain distinct, and every explicit selection bypasses Routing.
- The typed projection receives one bound match containing the exact group value and matching event. It does not infer the relay from a raw event list, source entry, semantic selection or wire filter.
- Cached accepted events appear immediately. A pending Publication may contribute only materialized fields, and no pending stage satisfies `only_from`.
- After Events accepts a locally signed candidate, the same handle exposes the Events-owned match once during any overlap with Publications. It remains excluded from `only_from` until the required relay occurrence exists.
- Every update commits a complete `SubscriptionState` before signalling. The scenario advances through owner state changes and signals, never timers or polling.

## Proof sequence

1. The current account follows Alice. Alice's kind `10009` names `photos` at `r1`; only `r1` is asked for the state kinds, and cached qualifying records render immediately.
2. Following Bob adds only Bob's list and groups on the same handle.
3. `photos@r2` remains distinct from `photos@r1`; neither relay's state can be attributed to the other value.
4. Unfollowing Alice retracts Alice-only work and results. Values still contributed by Bob or another Subscription remain.
5. An unsigned matching Publication is visible locally, signing adds only its candidate id, Events acceptance replaces it without a duplicate or gap, and a forced crash during the overlap recovers the same one-visible-match state.

Implementation is done only when this shape runs through ordinary Fava assembly and scripted relay fixtures with the router-bypass, contribution, retraction, promotion and no-poll assertions above.
