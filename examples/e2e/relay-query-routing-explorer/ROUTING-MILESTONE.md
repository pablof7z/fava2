# routed-read milestone

## Boundary

The explorer uses public Fava, subscription, routing and router APIs. It does
not construct route answers, run router lookups itself, inspect private router
state, read stores directly or reproduce engine composition.

All fixture writes target disposable loopback relays. Optional public inputs
remain bounded read-only kind-1 REQs and are not part of routing proof.

## Controlled data

The launcher owns isolated indexer, ordinary and fallback relays. It publishes:

1. one author's kind-1 note to the ordinary relay;
2. that author's kind-10002 list to the fixed indexer;
3. another author's kind-1 note to fallback, with no list at the indexer.

Each routed case uses a fresh SQLite event store; cached seeding data cannot
satisfy it.

## Cases

Routers run in the order the app lists them: `Outbox`, then `Fallback`.

```text
accepted kind-10002 ordinary hit
  route opens      Outbox covers no one (empty cache); Fallback covers the author
                   -> Results::relays = { fallback }
  list arrives     Outbox covers the author on its write relay
                   -> ordinary added to Results::relays
                   -> fallback stays: routes only grow
  Subscription     -> both relays EOSE; the note's occurrence is ordinary only

no relay list at the indexer
  route opens      Fallback covers the author
                   -> Results::relays = { fallback }
  Subscription     -> fallback EOSE; the note's occurrence is fallback
```

Both cases check that the first relays the subscription asks are the fallback
alone, then wait until it asks exactly the final relay set and each of those
relays has sent EOSE. A CLOSED message from any relay fails the case.

The app prints only case, the relays asked when the route opened, each final
relay's reply, event role/id/timestamp, factual occurrences and the number of
kind-1 notes in the cache. That count must be one: a relay asked with anything
broader than the exact author filter would send the other author's note (the
ordinary relay also holds the earlier scenarios' notes, and fallback holds the
other case's note). Router names, router counts, route revisions and
router-internal state are not consumer observations.

## Ownership proved

- `Fava::builder(..).build()?.routers(..)` hands the Fava being built to the router list
  and installs Outbox then Fallback into one shared `Routing` engine.
- Outbox owns its indexer lookup and reads relay lists from the local cache.
- Routing owns ordered passes, grow-only selection and Route lifetime.
- The subscription asks only routed relays and reports each one's EOSE and
  CLOSED in `Results::relays`; its events come from the cache, which the
  relays fill.
- `EventRecord::occurrences` remains the source of factual relay provenance.

Fallback does not wait for discovery, so failed and empty discovery produce the
same route. Neither case needs to tell them apart.

## Verification

The directory launcher retains its bounded process ownership, deadline and
cleanup checks. The retained run logs predate ordered routers and the
streaming subscriptions and show the earlier fallback-after-discovery cases;
`tools/bazelw test //examples/e2e/relay-query-routing-explorer/...` with the
owned fixtures runs the current source.
