---
audit_concern: Unnecessary work
audit_crates: ["fava", "fava-encryption-store"]
audit_subsystem: "Concurrent Decryption"
audit_violation: unnecessary-work
audit_summary: "Concurrent cache misses can ask a signer to decrypt the same content twice."
audit_severity: Medium
---

# Two readers can ask the signer to decrypt the same content

Two concurrent readers can both miss the encryption cache, then each ask the signer to decrypt
the same content. A dropped cache write also permits a later retry. Describe the guarantee as
reuse of a stored answer. If remote signers need shared in-flight work, give it one owner near
the decrypt operation.

[Store contract](../../crates/fava-encryption-store/src/lib.rs#L1) ·
[Permitted write failure](../../crates/fava-encryption-store/src/lib.rs#L23) ·
[Read, decrypt, and remember](../../crates/fava/src/lib.rs#L381)
