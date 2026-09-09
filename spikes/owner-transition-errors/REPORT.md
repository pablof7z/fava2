# Events transition-error regression report

## Outcome

Four positive public-API regressions reproduce failures against the untouched
Events source recorded in `logs/before-source-sha256.txt`. The authoritative
baseline is `logs/before-test.log`: 0 passed, 4 failed, completed in 8.04
seconds. The fixtures and expected assertions are frozen in
`logs/frozen-fixture-sha256.txt` for unchanged use after the production fix.

| Regression | Confirmed durable outcome | Before-fix public outcome | Classification |
| --- | --- | --- | --- |
| Successful accept followed by unavailable reads | committed revision 1 | returned Store error; no wake; public revision remained 0; expiry deadline was not scheduled | reproduced outcome loss |
| Autonomous expiry commits but returns Indeterminate; reconciliation remains readable | committed revision 2 | revision wake timed out | reproduced missed revision |
| Explicit recovery commits but returns Indeterminate | committed revision 2 | returned Indeterminate but revision wake timed out | reproduced missed revision |
| Autonomous expiry commits Indeterminate and reconciliation is unreadable; later no-change recovery after restoration | committed revision 2; recovery observed `NoChange(2)` | recovery returned success but revision wake timed out | reproduced deferred-reporting loss |

## Contract shape

- A known successful transaction keeps its successful operation result,
  publishes the committed revision, and schedules the returned next expiry.
- A readable committed-but-Indeterminate result publishes the reconciled
  durable revision immediately.
- If the Indeterminate outcome cannot be read, Events may enter
  `ExpiryBlocked`; after storage restoration, explicit recovery publishes any
  durable revision newer than the last publicly reported revision even when
  its own expiry decision is `NoChange`.
- The fixture changes read availability at the transaction outcome boundary.
  It neither counts nor requires redundant post-commit reads.

## Bounds and evidence quality

- Every asynchronous expectation has a two-second channel deadline.
- A custom clock future is advanced and woken explicitly; there are no sleeps
  or polling loops.
- Tests use only public `Events`, `EventStore`, `Clock`, watch receiver, and
  Nostr event APIs. There are no production test hooks.
- `logs/before-test.log` is runtime evidence. The earlier
  `logs/fixture-compile-failure.log` is preserved development history and is
  not runtime evidence.
- `logs/previous-frozen-fixture-check.txt` proves the prior ten-case fixture
  still matched its frozen hashes while this spike was created.
