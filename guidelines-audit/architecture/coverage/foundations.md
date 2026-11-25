# Foundations, live state, and signers

## Ownership

- `fava-primitives` owns event identity, tags, filters, and relay URLs. `fava-events` decides when to verify received events. [Primitives](../../../crates/fava-primitives/src/lib.rs) · [Admission verification](../../../crates/fava-events/src/verify.rs)
- `fava-event-builder` owns draft construction and finalization. `fava-signer` defines signing and encryption, and `fava-signer-local` implements it for local keys. `fava-nip19` handles encoded keys and references. `fava-nip49` handles encrypted key export. [Event builder](../../../crates/fava-event-builder/src/lib.rs) · [Signer](../../../crates/fava-signer/src/lib.rs) · [Local signer](../../../crates/fava-signer-local/src/lib.rs) · [fava-nip19](../../../crates/fava-nip19/src/lib.rs) · [fava-nip49](../../../crates/fava-nip49/src/lib.rs)
- `fava-encryption-store` defines decrypted-payload storage. `fava-encryption-store-fs` implements file retention. [Store](../../../crates/fava-encryption-store/src/lib.rs) · [Filesystem adapter](../../../crates/encryption-store/fs/src/lib.rs)
- `fava-live` owns values, retention, change cursors, and waking. Callers own the state and decide when to change it. [State and wake](../../../crates/fava-live/src/lib.rs#L400-L485) · [Change cursor](../../../crates/fava-live/src/lib.rs#L733-L784)

## Design issues

- [Event construction repeats tag insertion policy](../findings/foundations/builder-repeats-tag-insertion-policy.md)
- [Derived live values repeat the dependency walk](../findings/foundations/derived-snapshots-repeat-the-dependency-walk.md)

[Foundations findings](../findings/foundations/README.md)
