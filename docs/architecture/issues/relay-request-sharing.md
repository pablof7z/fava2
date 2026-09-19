# OWN-06: query identity substitutes for relay resource identity

Status: closed in `04df027`, including independent claim identity, real narrow
cache/history, terminal/fresh behavior and cross-consumer replacement. See
[final evidence](../resource-demand-plan.md#final-integrated-acceptance).
Baseline and candidate checkpoints below are historical.

Contract: [query demand and sharing](../resource-demand.md#example-one-request-two-routed-fragments).

## Baseline flow and evidence

This section describes `bdc0d1e`, before physical REQ grouping.

`fava-subscriptions` already [shares query nodes](../../../crates/fava-subscriptions/src/lib.rs#L1972)
through a registry keyed by `QueryId`. Multiple observations of the same query
can therefore reuse execution.

At the relay-read boundary, [read_id](../../../crates/fava-subscriptions/src/lib.rs#L919)
hashes originating query identity, relay, and filter index.
[Node::read_demand](../../../crates/fava-subscriptions/src/lib.rs#L928) uses that
ID and retains the originating query as contributor.

[RelayLevels::reconcile](../../../crates/fava-subscriptions/src/lib.rs#L81)
keys retained handles by demand ID. Matching relay/filter content preserves a
handle under that same ID; it does not discover equivalent work under different
IDs. Each new entry calls `Relays::read`, which creates a fresh operation.

Consequently two distinct query identities requiring the same compatible
relay/filter operation do not generally share that REQ. Query execution sharing
and relay operation sharing are different capabilities.

## Example of the missing boundary

```text
query Q1 needs Alice's metadata on relay A -> claim 1
query Q2 needs Alice's metadata on relay A -> claim 2

relay operation owner: one compatible REQ, two independent claims
drop Q1: claim 2 keeps the REQ alive
drop Q2: no claims remain, so close the REQ
```

The resource owner must recognize the shared operation without requiring the
app to reuse one `Query` object or coordinate query identities. Consumers still
need independent result/source attribution and lifetimes.

## Responsibility correction

Subscriptions retains each logical consumer's relay-read requirements. Relay
operation management within `fava-relays` owns compatible wire REQ sharing and
its wire identity. Keep consumer identity distinct from resource compatibility.
No literal counter or particular map key is prescribed.

The settled target includes equivalent filters, active author-set containment,
and pending author union when other native fields match, with no response limit.
An active Alice/Carol REQ can cover Alice. Pending Alice and Bob fragments can
compile into one Alice/Bob REQ. Arbitrary overlapping-filter optimization is not
required. Textual filter equality alone does not prove equivalent acquisition:
authentication, source/occurrence semantics, limits, and initial-response
requirements can affect whether an existing operation satisfies a new consumer.

The first pending arrival fixes its grouping deadline; later arrivals never
extend it. Generic connection demand starts immediately and independently.
At deadline send immediately if ready, otherwise on later readiness without
another window. Sent filters never rewrite to absorb new authors or shrink after
partial release. Last-consumer release cancels pending work or CLOSEs the whole
sent REQ, without waiting for EOSE. Consumer identity remains distinct from the
shared operation ID and connection/wire attempt identities.

Remove the query-derived key as the physical sharing boundary; keep attribution
and logical identity. Execution: [milestone 2](../resource-demand-plan.md#milestone-ladder).

## Closure criteria

- Independently constructed queries with distinct IDs and compatible
  relay/filter requirements produce one observable wire REQ.
- Dropping one consumer leaves the other's events and observation working;
  dropping the last closes the REQ and releases its connection claim.
- With a controlled illustrative 20-ms window, Alice at 0 and Bob at 5 ms produce
  one Alice/Bob REQ at 20 ms when connected. Connection establishment starts at 0
  if disconnected; overdue work sends on readiness with no restarted deadline.
- Bob at 5 seconds gets another REQ on the shared connection; Alice's sent REQ
  is not rewritten. A late Alice claim joins active Alice/Carol coverage without
  wire work, preserving narrow results and the broad provider's lifetime.
- Attaching after EOSE satisfies the new consumer's declared initial-response
  contract; an old EOSE is not blindly reused as proof of its acquisition.
- Logical-request replacement removes only that request's claims, preserving
  other consumers and attribution. Router preference changes alone remove none.
- Incompatible requirements do not share in a way that alters either result.
- Connection reuse and REQ reuse are tested separately: different REQs may
  share a connection without being merged into the same REQ.
- Terminal read observations keep their identity and do not reopen on ordinary
  wakes or unchanged demand. A fresh acquisition has a new resource identity.

Related: [OWN-05](connection-demand-ownership.md) owns connection aggregation;
[OWN-07](routing-filter-fragments.md) supplies correctly assigned fragments.

## Candidate and focused proof

`fava-relays::req` now owns physical groups and independent consumer registrations.
Admission checks sealed coverage first, then compatible pending author union.
The original 20-ms deadline seals even offline; connection demand starts at the
first arrival. Uncovered late claims get new providers, and sent filters never
reshape. Final consumer release declares CLOSE; connectivity only orders cleanup.

`RelayReadState` carries the narrow consumer filters separately from provider
identity and filters. A covering late consumer inherits provider-attributed
attempt/EOSE history, not a fabricated new response. The existing Queries response
vocabulary carries those same facts without a dependency on Relays.

Controlled tests cover 5-ms/5-second arrivals, offline sealing/readiness, native
limits, late covered EOSE, pending withdrawal and final release while a grouped
REQ write is held. Focused relay/query/transport gates pass 57 tests; exact commands
and runs are in the [plan](../resource-demand-plan.md#req-grouping-and-relay-completion-focused-candidate-proof).
This is not yet a complete app-query integration or whole-foundation claim.

Final closure review found a consumer-identity defect above Relays: leaf-only
`read_id` let one execution's terminal claim shadow a fresh distinct query.
Including the owning logical execution fixes that without moving physical
sharing back into Subscriptions. The failing-before fresh-acquisition witness
now passes, alongside no-reopen-on-ordinary-wake and actual Alice/Carol cached
history with Alice-only source-qualified late results. A public Fava replacement
test also proves independent Alice delivery survives another query changing to
Bob, with exact provider identity and final CLOSEs. Final stable integration
remains required; see the [plan](../resource-demand-plan.md#integration-acceptance-checkpoint).
