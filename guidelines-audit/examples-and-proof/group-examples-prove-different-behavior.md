---
audit_concern: Verification
audit_crates: ["fava-repl", "fava-groups-native", "fava-simple-groups"]
audit_subsystem: "Group Policy Scenarios"
audit_violation: verification-gap
audit_summary: "The terminal fixtures show request delivery while the iPhone proof covers only selected relay-enforced group behavior."
audit_severity: Low
---

# The group examples prove different things

The terminal fixtures confirm signed requests were sent and accepted. They do not apply NIP-29
group policy. The iPhone test used an enforcing relay and established public reads, member
posts, and open joins. Authenticated private reads, invites, moderation, and phone performance
remain outside that run.

[Terminal management example](../../examples/fava-repl/showcase/simple-groups-management/README.md#L3) ·
[Terminal test fixture](../../examples/fava-repl/modules/fava_simple_groups/tests/scripts.rs#L26) ·
[iPhone test results](../../docs/measurements/nip29-iphone-proof.md#simulator-results) ·
[Limits of the iPhone run](../../docs/measurements/nip29-iphone-proof.md#scope)
