---
audit_concern: Unnecessary work
audit_crates: ["fava-nip51"]
audit_subsystem: "Private List No-Op Edits"
audit_violation: unnecessary-work
audit_summary: "An unchanged private-list edit discards existing ciphertext and requires encryption again."
audit_severity: Medium
---

# An unchanged private list needs encryption again

`fava-nip51` restages private plaintext after adding an existing row or removing an absent one. The
untouched draft retains the ciphertext. Both no-op edits fail finalization with
`BuildError::Unencrypted`. [Private add, remove, and
staging](../../../../crates/fava-nip51/src/lib.rs#L132-L168) · [Draft
finalization](../../../../crates/fava-event-builder/src/lib.rs#L499-L514) · [List
behavior](../../../../docs/specs/nip51.md#L151-L185)

Keep the existing draft when known rows are unchanged. Continue refusing edits on unknown rows.

## Reproduction

A temporary Bazel test at `c64ee034` used an in-memory `Decrypted` input without a signer. The
existing preservation test covers a public edit and removal of a present private row.
[Existing preservation test](../../../../crates/fava-nip51/src/tests.rs#L171-L182)

```rust
use fava_event_builder::{BuildError, Draft, EventBuilder};
use fava_nip51::List;
use fava_primitives::{Decrypted, PublicKey, Tag};

fn main() {
    let author = PublicKey::from_byte_array([3; 32]);
    let item = Tag::public_key(author);
    let stored = EventBuilder::new().kind(12345).set_content("stored ciphertext");
    let decrypted = Decrypted {
        event: stored.finalize(author).unwrap(),
        plaintext: format!(r#"[["p","{}"]]"#, author.to_hex()),
    };
    let unchanged = EventBuilder::from(List::from(&decrypted)).finalize(author).unwrap();
    assert_eq!(unchanged.content, "stored ciphertext");
    let existing = List::from(&decrypted).add_private_item(item.clone());
    let absent = List::from(&decrypted).remove_private_item(Tag::public_key(
        PublicKey::from_byte_array([4; 32]),
    ));
    assert_eq!(existing.private_items(), Some(vec![item.clone()]));
    assert_eq!(absent.private_items(), Some(vec![item]));
    let existing = EventBuilder::from(existing).finalize(author);
    let absent = EventBuilder::from(absent).finalize(author);
    println!("same rows: duplicate add = {existing:?}, absent remove = {absent:?}");
    assert_eq!(existing, Err(BuildError::Unencrypted));
    assert_eq!(absent, Err(BuildError::Unencrypted));
}
```
