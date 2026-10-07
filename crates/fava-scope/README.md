# fava-scope

Partial and resolved operation context shared by Fava's public facade and
orchestration owners.

`Scope` carries an optional account update and nested source updates:

- `relays` enables or disables relay REQs and publication deliveries.
- `on_relays` adds explicit relay URLs to destinations discovered by routers.
- `exclusive_relays` is the complete relay work set and suppresses routers.
  Reads admit provenance or retained publication intent in the union of
  `exclusive_relays` and `on_relays`; publications ignore `on_relays` when
  an exclusive set is supplied.
- `cache` controls historical store reads.

`ResolvedScope::from(scope)` applies a partial scope over root defaults.
`apply` and `merge` replace supplied fields, preserve omitted fields, and never
rewrite either relay set. Clearing exclusivity restores router participation
when relay work is enabled. There is no routing parameter or conflict error.

Scope derives `work_relays()` for network targets, `uses_routers()` for discovery,
and `admitted_relays()` for read admission. An empty exclusive set has no relay
or router demand; a read can still admit `on_relays` attribution and retained
intent. A publication with that empty exclusive set has no delivery path.
Relay URLs are fixed values, never connected relay handles or live values.

The crate is a leaf: it depends only on `nostr` and owns no runtime, stores, or
application resources.
