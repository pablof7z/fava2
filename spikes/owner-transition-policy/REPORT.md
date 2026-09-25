# Events expiry-blocked policy regression report

## Outcome

One positive public-API regression reproduces the policy fault against the
frozen bad candidate. After a non-committing `Indeterminate` recovery, the
candidate exposes `Running` and registers an already-past expiry deadline; the
contract requires `ExpiryBlocked` and no registration.

Original production passes this policy-only test. That result is deliberately
narrow: production returns the recovery error without reconciling the older
unpublished revision, so it still has the separate revision-reporting defect
captured by `spikes/owner-transition-errors/`.

| Source | Runtime result | Observed policy | Classification |
| --- | --- | --- | --- |
| Frozen bad candidate | FAIL, 0 passed / 1 failed | `Running`, one expiry registration | reproduced policy fault |
| Original production | PASS, 1 passed / 0 failed | `ExpiryBlocked`, zero expiry registrations | policy correct; reporting remains separately faulty |

The authoritative runtime traces are `logs/bad-candidate-test.log` and
`logs/original-production-test.log`. Source identities are retained in
`logs/source-sha256.txt`.

## Fixture and assertion boundary

- Acceptance commits revision 1, returns `Indeterminate`, and makes the
  immediate reconciliation read fail.
- The manual clock advances from 100 to 102, beyond expiry 101; reads are then
  restored.
- Explicit recovery proposes expiry but the store discards its mutation and
  returns `Indeterminate`. The fixture verifies exactly one durable commit.
- The policy assertion covers only public `EventsCondition` and public clock
  registration. It does not duplicate the already-frozen revision notification
  assertions.
- The candidate does reconcile the older stored revision; its failure is the
  subsequent transition to `Running` and expiry restart. Production passes the
  policy assertion by returning the error while remaining blocked, but does not
  perform that reconciliation.

## Bounds and evidence quality

- The test has a two-second channel deadline and completed in 0.00 seconds in
  both recorded runs.
- The clock is manual; its wait future remains pending. There are no sleeps or
  polling loops.
- The fixture uses only public `Events`, `EventStore`, `Clock`, condition, and
  Nostr event APIs. There are no production test hooks.
- `logs/bad-candidate-test.log` is before-fix runtime evidence for the frozen
  candidate. `logs/original-production-test.log` is runtime evidence only for
  original production's narrower blocked-policy behavior.
- `logs/prior-fourteen-frozen-check.txt` verifies that the ten-case owner
  transition fixture and four-case Events error fixture were unchanged before
  this case was frozen.
