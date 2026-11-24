# Assembly, scope, and built-in router findings

These findings come from the ownership and operation review of `fava`, `fava-scope`,
`fava-router-app`, `fava-router-fallback`, and `fava-router-outbox`.
[Coverage](../../coverage/assembly.md)

- [Outbox asks indexers before reading the lists it already has](outbox-asks-before-reading-the-cache.md)
- [Outbox indexer edits can leave network work for a removed relay](outbox-indexer-edits-apply-out-of-order.md)
- [The outbox map stays above its limit after routes close](outbox-retains-over-capacity-after-close.md)
- [A publication builder holds the reading owners](builders-hold-unrelated-owners.md)
- [A session change wakes readers before both views agree](session-transition-wakes-mid-update.md)
- [A filter reads values just to identify the field being set](filter-setters-read-values-to-identify-the-field.md)
- [Two readers can start the same nested query before either retains it](nested-query-start-is-claimed-too-late.md)
- [A nested query cannot explicitly inherit everything except extra relays](nested-query-empty-relays-inherit.md)
- [A query sorts every child result to use its first value](bind-first-sorts-the-whole-child.md)
- [An already supplied Swift live source still requires a library environment](swift-live-source-needs-unused-environment.md)
