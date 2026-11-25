---
audit_concern: Duplicated policy
audit_crates:
  - fava-feed
audit_subsystem: Subscriptions & Feeds
audit_violation: duplicated-policy
audit_summary: "Merging sources from different library instances can overwrite a signed event with an unsigned copy."
audit_severity: Medium
---

# Merging feed sources can replace a signed event with an unsigned copy

On a matching ID with a different pointer, `fava-feed` replaces the selected event with the
incoming copy. Builders from separate `fava` instances can have different interners, so a later
unsigned copy can displace a signed one.

Settle whether the feed supports independent builders. If it does, reuse the existing signed-copy
preference and keep selection membership from both sources.

[Feed merge](../../../../crates/fava-feed/src/lib.rs#L1830-L1868) ·
[Builders start independently](../../../../crates/fava-feed/src/sources.rs#L19-L32) ·
[One interner per event owner](../../../../crates/fava-events/src/lib.rs#L31-L56) ·
[Interner construction](../../../../crates/fava-events/src/lib.rs#L88-L109) ·
[Feed update contract](../../../../docs/specs/feed.md#L439-L447)
