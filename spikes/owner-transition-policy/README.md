# Events expiry-blocked policy regression

This independent spike contains one bounded positive public-API regression for
the policy governing a failed explicit expiry recovery. It does not join the
repository workspace or modify production code.

The fixture establishes an older unpublished revision by committing acceptance
while returning `Indeterminate` and making reconciliation unreadable. After the
manual clock advances beyond expiry and reads are restored, explicit recovery
returns `Indeterminate` without committing. The policy assertion requires
`ExpiryBlocked` and zero expiry registrations.

Revision-reporting assertions remain in the frozen four-case
`spikes/owner-transition-errors/` fixture. Keeping them out of this assertion
allows an honest comparison: original production has the correct blocked
policy here even though it does not report the older revision, while the frozen
candidate reports the revision but incorrectly resumes expiry.

Run either source from the repository root:

```sh
spikes/owner-transition-policy/run.sh production
spikes/owner-transition-policy/run.sh candidate
```

The runner is locked, offline, and uses the prepared Cargo home at
`tmp/owner-transition-parent-cargo-home`. Each test execution has a two-second
channel bound and contains no sleeps or polling.
