# fava-scope

Partial and resolved operation context shared by Fava's public facade and
orchestration owners.

`Scope` carries an optional account update and nested source updates:

- `relays` enables or disables relay REQs and publication deliveries.
- `on_relays` is the explicit set of relay URLs on which to do that work.
- `exclusive_relays` filters read provenance and publication destinations.
- `cache` controls historical store reads.
- `routing` lets routers add relay URLs.

Supplying `exclusive_relays` without `on_relays` uses the same URLs for both.
Supplying either URL field defaults routing to false unless the same Scope
explicitly enables it. Relay URLs are ordinary snapshot values, never connected
relay handles or live values.

The crate is a leaf: it depends only on `nostr` and owns no runtime, stores, or
application resources.
