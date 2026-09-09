# OWN-06: query identity substitutes for relay resource identity

Status: open structural gap. Source-confirmed registration and operation
creation paths; no shared-wire regression is claimed to have been run here.

Contract: [query demand and sharing](../resource-demand.md#example-one-query-two-routed-fragments).

## Current flow and evidence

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

Start with a defined compatibility contract for equivalent requirements.
Arbitrary overlapping-filter merging is not necessary to solve this issue.
Conversely, textual filter equality alone does not prove equivalent acquisition:
authentication, source/occurrence semantics, limits, and initial-response
requirements can affect whether an existing operation satisfies a new consumer.

## Closure criteria

- Independently constructed queries with distinct IDs and compatible
  relay/filter requirements produce one observable wire REQ.
- Dropping one consumer leaves the other's events and observation working;
  dropping the last closes the REQ and releases its connection claim.
- Attaching after EOSE satisfies the new consumer's declared initial-response
  contract; an old EOSE is not blindly reused as proof of its acquisition.
- Route replacement removes only the obsolete consumer claim, preserving
  other consumers and their attribution.
- Incompatible requirements do not share in a way that alters either result.
- Connection reuse and REQ reuse are tested separately: different REQs may
  share a connection without being merged into the same REQ.

Related: [OWN-05](connection-demand-ownership.md) owns connection aggregation;
[OWN-07](routing-filter-fragments.md) supplies correctly assigned fragments.
