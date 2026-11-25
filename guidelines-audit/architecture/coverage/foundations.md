# Foundations, live state, and signers

## Findings

The [findings](../findings/foundations/README.md) cover duplicated tag insertion, needless event copies and filter work, repeated live-state calculation, and relay URL formatting.

## Ownership

- `fava-primitives` owns event identity, tags, filters, and relay URLs. `fava-events` decides when to verify received events. [Primitives](../../../crates/fava-primitives/src/lib.rs) · [Admission verification](../../../crates/fava-events/src/verify.rs)
- `fava-event-builder` owns draft construction and finalization. `fava-signer` defines signing and encryption, and `fava-signer-local` implements it for local keys. `fava-nip19` handles encoded keys and references. `fava-nip49` handles encrypted key export. [Event builder](../../../crates/fava-event-builder/src/lib.rs) · [Signer](../../../crates/fava-signer/src/lib.rs) · [Local signer](../../../crates/fava-signer-local/src/lib.rs) · [fava-nip19](../../../crates/fava-nip19/src/lib.rs) · [fava-nip49](../../../crates/fava-nip49/src/lib.rs)
- `fava-encryption-store` defines decrypted-payload storage. `fava-encryption-store-fs` implements file retention. [Store](../../../crates/fava-encryption-store/src/lib.rs) · [Filesystem adapter](../../../crates/encryption-store/fs/src/lib.rs)
- `fava-live` owns values, retention, change cursors, and waking. Callers own the state and decide when to change it. [State and wake](../../../crates/fava-live/src/lib.rs#L400-L485) · [Change cursor](../../../crates/fava-live/src/lib.rs#L733-L784)

## Verification and remaining limits

Bazel tests and Swift-enabled Rust builds passed. Public-library exercises reproduced [relay URL address changes](../findings/foundations/relay-url-text-changes-its-address.md) and [unread input evaluation](../findings/foundations/collecting-live-views-computes-an-unread-input.md). Generated Swift coverage, device behavior, and the cost of repeated work remain unmeasured.
