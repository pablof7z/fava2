# routed-read milestone

## Boundary

The explorer uses public Fava, query, routing and router APIs. It does not
construct route answers, execute router support work itself, inspect private
router state, read stores directly or reproduce engine composition.

All fixture writes target disposable loopback relays. Optional public inputs
remain bounded read-only kind-1 queries and are not part of routing proof.

## Controlled data

The launcher owns isolated indexer, ordinary and fallback relays. It publishes:

1. one author's kind-1 note to the ordinary relay;
2. that author's kind-10002 list to the fixed indexer;
3. another author's kind-1 note to fallback, with no list at the indexer.

Each routed case uses a fresh `MemoryEventStore`; cached seeding data cannot
satisfy it.

## Cases

```text
accepted kind-10002 ordinary hit
  Outbox fixed-source query -> RouterOutput { ordinary }
  Routing                  -> SelectedDestination { ordinary, exact filter }
  Subscriptions            -> actual note occurrence from ordinary

successful empty indexer response
  Outbox fixed-source query -> RouterOutput { empty, Succeeded }
  Routing fallback gate     -> SelectedDestination { fallback, exact filter }
  Subscriptions             -> actual note occurrence from fallback
```

The app prints only case, selected relay/filter, event role/id/timestamp and
factual occurrences. Router names, router counts, policy reasons and internal
checking state are not consumer observations.

## Ownership proved

- `Fava::install_routers` installs ordinary and fallback routers into one shared
  `Routing` engine after routers receive weak access to Subscriptions.
- Outbox owns its fixed-indexer discovery subscription.
- Routing owns fragmentation, ordinary/fallback composition, accumulated
  selection and Route lifetime.
- Subscriptions consumes only selected relay/filter fragments and obtains query
  results from Events/Relays.
- `RouteState` exposes only id, revision and selected destinations.
- `EventRecord::occurrences` remains the source of factual relay provenance.

Failed discovery must not count as successful empty discovery. That distinction
is proven in `fava-routing` engine tests, where router outputs are controlled
without sleeps. It is intentionally absent from the consumer-facing Route.

## Verification

The directory launcher retains its bounded process ownership, deadline and
cleanup checks. Local/public run logs remain evidence for the prior live runs;
the current source-level gates compile this explorer with the new API. A fresh
external-relay rerun is operational evidence, not required to expose routing
engine internals through the public consumer model.
