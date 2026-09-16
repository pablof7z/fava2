## Context

The first version correctly identified accidental WebSocket demand caused by
observing relay state, but assigned one relay's facts to the pool. The superseding
ownership design keeps identity and observations on one stable `Relay` while
separating connection demand from the relay handle.

## Goals / Non-Goals

**Goals:** demand-free observation, stable observation identity across connection
cycles, NIP-11 fetch without WebSocket demand, and no polling in callers.

**Non-goals:** pool-level connection/document APIs, weak relay recreation,
`RelayContext` replacement, or compatibility methods for the rejected shape.

## Decisions

- `Relay` is retained strongly by `RelayPool` and owns `connected()` and `nip11()`.
- `Relay` itself is non-demanding. `Relay::connect()` returns an explicit demand;
  each live REQ/count/send/notice operation retains its own demand.
- The final demand closes only the WebSocket connection. Relay identity and live
  observations remain until relay shutdown.
- Pool shutdown refuses acquisition, stops and awaits every retained relay, and
  relay shutdown closes its observations.
- Fava assembles relay dependencies in the pool's URL-only construction closure.

Rejected: moving individual-relay observations to `RelayPool`, keeping a relay
handle as demand, weak relay storage, or introducing another context/bundle.

## Migration Plan

Implemented and proven as part of `separate-relay-event-ownership`; this change
must not be applied independently.
