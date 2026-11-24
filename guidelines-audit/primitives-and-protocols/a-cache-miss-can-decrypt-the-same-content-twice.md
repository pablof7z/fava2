# Two readers can ask the signer to decrypt the same content

**Confirmed behavior with an open requirement.** The encryption store describes its role as
keeping each payload so it is decrypted once. `fava` checks whether the answer exists, asks the
signer on a miss, then stores the answer. Two readers asking together can both see the miss
before either answer is stored. The store also expressly allows a failed write to be dropped, and
the next read asks the signer again. These are different guarantees from “once.”
[Store contract](../../crates/fava-encryption-store/src/lib.rs#L1) ·
[Permitted write failure](../../crates/fava-encryption-store/src/lib.rs#L23) ·
[Read, decrypt, and remember](../../crates/fava/src/lib.rs#L381)

**Advice.** Describe today's contract as reuse of a saved answer. If sharing one in-flight
request matters for remote signers, settle that behavior with the user and give it a single owner
near the decrypt operation. Test two overlapping reads only if that guarantee is accepted. Keep
storage responsible for remembering answers. This concerns principles I, II, and IV.
