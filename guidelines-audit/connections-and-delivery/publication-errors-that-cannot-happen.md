# Stopping a publication advertises an error it cannot return

**Confirmed mismatch between API and policy.** A publication must be saved before admission.
After admission, a failed save leaves memory and delivery running and the write can be lost on
restart. `fava-publications` follows that policy but still declares that stopping or recording a
relay's answer can return a store error. Both always return success, and the delivery loop has
branches for impossible errors.

This spreads to the app. `fava` and its Swift-facing interface require callers to handle a stop
failure that cannot arrive. The owner already spells out the mismatch in the comments on
`answer` and `stop`. [Storage decision A17](../../docs/specs/publications.md#L1672)
[Stop, answer and save](../../crates/fava-publications/src/lib.rs#L719)
[Delivery callers](../../crates/fava-publications/src/lib.rs#L1080)
[App stop](../../crates/fava/src/lib.rs#L470)
[Swift-facing stop](../../crates/fava/src/uniffi.rs#L157)

## Advice

Make later changes return only results the caller can receive and remove the unreachable branches.
Keep the initial write failure on admission. This is a clean interface break under Constitution IV
and V, with the settled storage policy preserved.
