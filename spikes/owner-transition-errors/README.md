# Events transition-error regressions

This independent spike contains four bounded positive public-API regressions
for Events commit outcomes, revision publication, expiry scheduling, and
recovery. It does not join the repository workspace or modify production code.

The scripted `EventStore` controls transaction outcomes, not read counts. Its
successful-commit fixture makes all later reads unavailable, so a corrected
implementation can delete redundant post-commit reads and use the transaction
outcome directly. The manual clock uses an explicitly woken future; tests use
channel deadlines for bounds and contain no sleeps or polling.

Run from the repository root:

```sh
spikes/owner-transition-errors/run.sh
```

The runner is locked, offline, and uses the prepared Cargo home at
`tmp/owner-transition-parent-cargo-home`.
