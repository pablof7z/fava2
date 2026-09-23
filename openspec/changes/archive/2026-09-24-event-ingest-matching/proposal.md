> Reconciled with `one-event-level`. That change owns public observation, result
> shape, deletion/replacement/expiry reduction, publication integration and the
> facade watch API. This change retains the already-landed ingest matcher,
> bounded watch/subscription delivery, sharing and measurement work.

## Why

Incoming Events fan in from many relay REQs and fan out to many observers. The
same Event may arrive from several relays, while most open observations do not
match it. Delivery must therefore cost what changed and who receives it, not the
number of unrelated observations, and a stalled reader must not retain an
unbounded history or delay anyone else.

## What Changes

- Accept relay bursts in bounded batches, verify each attributable copy, save in
  input order and deliver the batch head without waiting for the full burst.
- Index accepted-Event matching so one Event examines only candidate watches;
  filters equal apart from time and limit fields share the expensive match work.
- Give each accepted `fava-events::Watch` one current map and a net-per-id change
  queue. `drain()` returns changes and the corresponding current map from one
  acquisition; `refilter` queries only genuinely added filter space.
- Apply accepted changes incrementally to subscription results, share identical
  subscriptions, retain at most one unread event transition per id per reader,
  and keep relay EOSE/CLOSED items ordered.
- Apply a changed request and reset the affected relay execution state as one
  current-state transition, ignoring replies for obsolete REQs.
- Keep app acceptance attributable only to the app; relay provenance enters only
  through the relay ingress path.
- Measure fan-in, fan-out, observer latency, stalled readers and memory. The
  remaining measurements run on `EventRecord` and the one event level after
  `one-event-level` lands; they do not preserve a second publication overlay.

## Relationship to one-event-level

`one-event-level` replaces the subscription reduction and facade portions of
this change. It consumes the accepted Watch implemented here, removes limits
and source admission before combining accepted records with retained
publication Events, and owns support filters, deletion, coordinate selection,
expiry and final limits. This change keeps no competing public result shape or
observation path.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `event-ingest`: accepted batches verify and save independently, deliver to
  matching watches without waiting on readers, and keep bounded net changes.
- `event-subscriptions`: accepted matching avoids unrelated observers;
  identical observations share work; stalled readers remain bounded; changed
  requests expose coherent relay execution state; accepted updates cost what
  changed.

## Impact

The retained work affects `fava-events`, relay ingress, `fava-subscriptions`,
`fava-live`, facade acceptance, routers, examples, tests and performance
fixtures. Public observation migrations now belong to `one-event-level`.
