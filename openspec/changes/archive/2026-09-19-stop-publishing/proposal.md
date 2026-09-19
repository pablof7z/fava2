## Why

A caller cannot stop one publication without shutting down the full app. Once a
publication is admitted, routing, signing, and unanswered relay sends continue
until they settle even when the caller no longer wants that work.

## What Changes

- Add idempotent `Publication::stop()` and persist one publication-level stopped fact.
- Abort signing, routing, and runtime send tasks for that publication only.
- Preserve its retained Event, destination set, and every relay answer already received.
- Represent an unanswered destination only by the absence of an answer; stopping
  does not synthesize an answer or another per-destination state.
- Retain `routing` as the fact that keeps a destination set open; stopping closes
  routed growth and makes that publication terminal.
- Give each publication one owner-closing change wait without a raw channel.

This plan is reconciled with `separate-relay-event-ownership`: it uses destination
URLs plus relay answers and introduces no delivery record or waiting enum.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `observable-states`: one publication can stop while retaining factual progress.

## Impact

`fava-publications`, facade routing, examples, tests, and documentation gain the
stop operation and per-publication change wait. The publication wire stores the
stopped fact alongside destination URLs and relay answers.
