---
audit_concern: Documentation
audit_crates: ["fava-follows"]
audit_subsystem: "Follow Reads and Publication"
audit_violation: documentation-drift
audit_summary: "The follows guide uses removed calls and tells consumers to choose a signer that ordinary publication already supplies."
audit_severity: Low
---

# The follows design teaches an earlier way to read and publish

The follows guide teaches a removed free read function and asks the app to finalize with a
signer. The public API is `fava.follows(authors)` and the editable list converts to an ordinary
publication draft. Use the crate’s example so apps do not duplicate the signing step.

[Protocol design](../../docs/specs/protocols.md#L1233) ·
[Public follows read](../../crates/fava-follows/src/lib.rs#L12) ·
[Draft conversion](../../crates/fava-follows/src/lib.rs#L153)
