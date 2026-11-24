# A partial relay answer can be remembered as complete

**Known gap with a stated owner.** Some relays cap the number of authors they will accept in one
filter. A relay can show the stored results for the part it actually read and then send its normal
end-of-history message. `fava-subscriptions` records the requested checks based on that message,
so it can remember authors the relay did not check. A later read that accepts a recent check can
skip those authors.

The user explicitly placed splitting an oversized request in `fava-relay`, where it can remain
transparent to `fava-subscriptions`. The specification records that work as unimplemented. This
is a documented behavioral gap with the intended division of work already ruled on. Its effects
depend on the relay's limit and on the later read opting to accept a recent check.
[Known gap and user decision](../../docs/specs/relays.md#L1024)
[Subscription checks](../../crates/fava-subscriptions/src/lib.rs#L437)
[Request planning](../../crates/fava-relay/src/relay.rs#L628)

## Advice

Keep the fix with the existing low-level request owner. Prove that authors beyond a relay's cap
are reached and remembered through the same public subscription. Preserve the distinction between
one logical read and the requests needed to serve it. Constitution I and II apply.
