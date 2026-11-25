---
audit_concern: Unnecessary work
---

# Two readers can ask the signer to decrypt the same content

Two concurrent readers can both miss the encryption cache, then each ask the signer to decrypt
the same content. A dropped cache write also permits a later retry. Describe the guarantee as
reuse of a stored answer. If remote signers need shared in-flight work, give it one owner near
the decrypt operation.

[Store contract](../../crates/fava-encryption-store/src/lib.rs#L1) ·
[Permitted write failure](../../crates/fava-encryption-store/src/lib.rs#L23) ·
[Read, decrypt, and remember](../../crates/fava/src/lib.rs#L381)
