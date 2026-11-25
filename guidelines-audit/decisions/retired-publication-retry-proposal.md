---
audit_concern: Documentation
audit_crates: ["fava-publications"]
audit_subsystem: "Unavailable Relay Retry"
audit_violation: documentation-drift
audit_summary: "An old seven-day retry proposal contradicts the implemented rule based on twenty connection attempts and another relay accepting."
audit_severity: Low
---

# An old question proposes a replacement for a settled retry rule

The consolidated questions propose a seven-day retry deadline. The later decision and
implementation give up only after another relay has accepted and the unreachable relay has had
twenty real connection attempts. Retire the superseded deadline proposal and keep open display
questions separate.

[Old question](../../docs/notes/open-questions.md#part-2-questions-for-him) ·
[Roadmap questions](../../docs/notes/roadmap.md#4-open-questions-only-the-user-can-answer) ·
[Current publication rule](../../docs/specs/publications.md#destinations-and-answers) ·
[Current send loop](../../crates/fava-publications/src/lib.rs)
