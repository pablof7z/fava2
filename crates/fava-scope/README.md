# fava-scope

Partial and resolved operation context shared by Fava's public facade and
orchestration owners.

`Scope` carries an optional account update and nested source updates:

- `relays` enables or disables relay REQs and publication deliveries.
- `on_relays` is the explicit set of relay URLs on which to do that work.
- `exclusive_relays` limits admitted event sources to those relays and the app's
  own events, and limits publication destinations to those relays.
- `cache` controls historical store reads.
- `routing` lets routers add relay URLs.

Supplying `exclusive_relays` without `on_relays` uses the same URLs for both.
Supplying either URL field defaults routing to false unless the same Scope
explicitly enables it. A resolved scope cannot combine `exclusive_relays` with
enabled routing: `ResolvedScope::apply` returns
`ScopeError::ExclusiveRelaysWithRouting`, and a failed apply leaves the resolved
value unchanged. `on_relays` without exclusivity remains compatible with
routing. Relay URLs are ordinary snapshot values, never connected relay handles
or live values.

Normalization writes ordinary patch values. Once applied, an `on_relays` or
`routing` value derived from exclusivity is indistinguishable from the same
explicit value. A later Scope that clears `exclusive_relays` does not undo the
earlier `on_relays` write or restore an earlier routing value; because that
Scope supplies a relay-field update, it writes routing false when routing is
omitted. Ordering remains significant: an `on_relays`-only Scope after
`routing: true` writes routing false again. Callers reset these fields by
explicitly supplying the desired `on_relays` and `routing` values, together in
one Scope when the final combination must be atomic.

The crate is a leaf: it depends only on `nostr` and owns no runtime, stores, or
application resources.
