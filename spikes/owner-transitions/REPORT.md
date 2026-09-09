# Transition-audit regression report

## Outcome

Ten positive, bounded public-API regressions reproduce failures in ten
transition cases against the source fingerprint recorded under
`logs/before-source-sha256.txt`.
The frozen full baseline is `logs/before-full-test-10.log`: 0 passed, 10 failed,
completed in 18.07 seconds. The tests encode the desired behavior and contain no
before-fix expectations, so they are intended to pass unchanged after the
owner-transition fix.

| Regression | Before-fix observation | Classification |
| --- | --- | --- |
| Accounts observer reenters Accounts | callback entered; callback return timed out | reproduced deadlock |
| Events observer reenters Events | callback entered; callback return timed out | reproduced deadlock |
| Publications observer reenters Publications | callback entered; callback return timed out | reproduced deadlock |
| `add_signer` drops a replaced Signer whose destructor reenters Accounts | destructor entered; destructor return timed out | reproduced deadlock |
| `replace_signer` drops a replaced Signer whose destructor reenters Accounts | destructor entered; destructor return timed out | reproduced deadlock |
| `remove_account` drops its Signer whose destructor reenters Accounts | destructor entered; destructor return timed out | reproduced deadlock |
| Signer availability callback reenters Accounts during refresh | callback entered; callback return timed out | reproduced deadlock |
| Events observer reenters Publications during handoff | callback entered; callback return timed out | reproduced cross-owner deadlock |
| Delayed Events handoff overlaps independent publication | independent admission timed out until Events was released | reproduced cross-owner delay |
| Indeterminate admission overlaps concurrent admission | concurrent call returned `Admitted`, not `Failed` | reproduced state fault |

## Bounds and ordering

- Every liveness failure is capped by a two-second channel deadline.
- Deadlocked workers own isolated fixtures and are terminated with the test
  process; there are no child processes or external resources.
- Custom public `Signer`, `EventStore`, and `PublicationStore` implementations
  expose exact entry/release handshakes.
- No test uses sleeps, polling loops, networking, private fields, test-only
  production hooks, or source modification.
- The admission/failure regression gates the first store commit, starts the
  overlapping public admission, and then releases an ordinary indeterminate
  result. A large valid diagnostic makes the existing post-unlock error clone
  observable without a timing sleep.

## Evidence

- `logs/before-full-test-10.log`: authoritative frozen ten-test red baseline.
- `logs/frozen-fixture-sha256.txt`: identity of the handed-back test fixture.
- `logs/before-full-test.log`: earlier seven-test red baseline retained for
  provenance.
- `logs/before-admission-failure-test.log`: isolated admission/failure failure.
- `logs/before-six-test.log`: initial six-test baseline before the admission
  regression was added.
- `logs/before-head.txt`, `logs/before-source-sha256.txt`, and
  `logs/before-recorded-at.txt`: checkout and exact mutable-source identity.
- `logs/before-build-cache-failure.log`: environment-only failure from the
  supplied app-construction Cargo home. Its `cc 1.4.5` source was incomplete;
  this is not classified as a Fava fault. The successful build stayed offline
  and reused the app-construction target with complete machine-wide sources.

## Source-only concerns not claimed as regressions

Juno's audit also describes Subscriptions acquisition before snapshot
validation, duplicated relay-authentication transition locals, and shutdown
without completion acknowledgement. This spike does not claim runtime proof
for those concerns because they are outside the requested owner-transition
cases and no bounded public-API witness was established here.

## Run

From the repository root:

```sh
spikes/owner-transitions/run.sh
```
