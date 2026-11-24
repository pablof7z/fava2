# An unchanged private list needs encryption again

**Reproduced through the public list and draft operations.** `fava-nip51` can tell that an add
matches a row already present. A remove can likewise retain every row. Both still enter
`edit_private`, which rewrites the draft as content waiting for encryption even when the known
rows did not change. The untouched draft retains its old ciphertext. Both nominal edits lose
that property and fail finalization with `BuildError::Unencrypted`.
[Private add, remove, and staging](../../../../crates/fava-nip51/src/lib.rs#L132-L168) ·
[Draft finalization](../../../../crates/fava-event-builder/src/lib.rs#L499-L514) ·
[List behavior](../../../../docs/specs/nip51.md#L151-L185)

**Keep or cut.** If an edit changes no known row, retain the existing draft and its encryption
state. Keep refusing edits on unknown rows, since the list cannot establish whether those edits
would change anything. The shared list owner can make both decisions without consulting a signer
or making typed-list callers precheck their own rows.

## Reproduction

A temporary Bazel `rust_test` at `c64ee034` depended on `fava-nip51`, `fava-event-builder`, and
`fava-primitives`. It used an in-memory `Decrypted` input and did not invoke a signer. The test
passed assertions of current behavior. The existing private-section preservation test uses a
public edit or removes a present private row, so neither case exercises this path.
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
