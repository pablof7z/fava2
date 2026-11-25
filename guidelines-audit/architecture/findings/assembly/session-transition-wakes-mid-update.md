---
audit_concern: Lifetime and state
audit_crates: ["fava"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: split-state
audit_summary: "Login and logout notify under lock before the signer and key agree."
audit_severity: High
---

# A session change wakes readers before both views agree

Login or logout notifies session readers under `session_lock` before setting the key. A reader can
see `can_sign` with the old key. An inline waker can re-enter logout, and resolving the signer key
under the same lock can run caller code. These paths were traced without a runtime reproduction.

Resolve the key before locking, install both views, and use deferred `fava-live` notifications after
unlock. Preserve separate signer and key-only wakes.

[Login and transition](../../../../crates/fava/src/lib.rs#L250-L305) ·
[Signer dispatch](../../../../crates/fava-scope/src/lib.rs#L23-L37) ·
[Immediate notification](../../../../crates/fava-live/src/lib.rs#L368-L419) ·
[Deferred notification](../../../../crates/fava-live/src/lib.rs#L413-L451) ·
[Key wake example](../../../../crates/fava/src/lib.rs#L1368-L1393)
