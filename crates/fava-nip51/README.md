# fava-nip51

The list primitive for NIP-51: public items in an event's tags, encrypted items in its content, and
the edits and reads both need, for an event of any kind. `fava-nip51` owns no kind and no tag name.
A crate for one list concept (simple groups, mutes, bookmarks) spells its kind and its rows and
wraps `List` in its own type.

## Edit and publish a list

`List` is an event draft. It implements `fava_event_builder::Draft` (also `fava::Draft`), so every
event-builder setter works on it: `kind`, `created_at`, `tag` and the rest. It converts into an
`EventBuilder`, so `fava.publish(list)` publishes it, finalized as the publishing session, like any
other draft. It adds `add_item(tag)` and `remove_item(tag)` for the public items, and
`add_private_item(tag)` and `remove_private_item(tag)` for the encrypted ones.

```rust,ignore
use fava::Draft;
use fava_nip51::List;

// Public items: a tag each, applied at once. Publishes offline too, as an unsigned event.
let list = List::new().kind(12345).add_item(Tag::public_key(alice));
fava.publish(list).start()?;

// A private edit returns a PendingList, which cannot be published until it is encrypted.
let list = List::from(&current)
    .add_private_item(Tag::public_key(bob))
    .remove_item(Tag::public_key(carol)) // public edits still apply at once
    .encrypt(&signer)                    // the signer the app logged in with
    .await?;                             // a List again
fava.publish(list).start()?;
```

`List::from(&event)` starts from an existing list; its author, creation time, id and signature are
unset. `List::new()` is the empty list, so the first edit of a list that does not exist yet is the
same call.

- An item matches a tag when the values of one start with all the values of the other:
  `["p", alice]` and `["p", alice, "wss://hint"]` match each other. A row that is only a tag
  name, such as a stray `["p"]`, matches only an identical tag. An add does nothing when its
  section already has a match; a removal removes every match. Each call touches only its own
  section; other tags, such as a set's `d`, stay.
- A public edit does not read the content: it stays byte for byte, whatever it holds, and a
  published `List` carries it as it is.
- `add_private_item` and `remove_private_item` return a `PendingList`: it takes the same four
  edits and every event-builder setter, but it is not an event builder, so `fava.publish(pending)`
  and `fava.sign(pending)` do not compile.
- `PendingList::encrypt(&signer)` is async and returns the `List`. It decrypts the content when
  there is any, applies the private edits in call order, and writes the result back encrypted to
  the signer's own key; when no encrypted item is left the content is empty. The signer's key
  becomes the list's author, so publishing it as another session fails with a signer mismatch.
  It borrows the pending list, so a refusal leaves it editable.

## Read a list

The public items are `event.tags`. The encrypted ones come from `private_items`:

```rust,ignore
let private = fava_nip51::private_items(&event, scope.signer()).await?;
for item in event.tags.iter().chain(&private) {
    println!("{:?}", item.as_slice());
}
```

Empty content has no encrypted items and needs no signer. A row that is not an array of strings is
skipped when read and kept when written.

## Encryption

The encrypted section is the NIP-51 JSON array of tags, encrypted to the author's own key. It is
read as NIP-04 when it contains `?iv=` and as NIP-44 otherwise, and always written with NIP-44. An
old NIP-04 list becomes NIP-44 the first time an encrypted item is added or removed; a public-only
edit leaves it NIP-04.

A signer without NIP-44 refuses an encrypted edit, and one without NIP-04 refuses to read an old
list, before it is asked anything.

## Errors

`fava_nip51::Error` is the crate's only error:

| Variant | Meaning |
| --- | --- |
| `NoSigner` | no signer to read encrypted items |
| `NoEncryption` | the signer lacks NIP-44 (write) or NIP-04 (read an old list) |
| `Signer(SignerError)` | the signer refused, or the text does not decrypt |
| `Content` | the decrypted text is not a JSON array |

A list with no kind fails when it is published, with `PublishError::Build`.

## A typed list

A list concept's crate wraps `List`: a constructor that sets its kind, `From<&Event>`, `Draft`
through one accessor to the inner builder, its domain edits as `add_item` and `remove_item`
calls, and `From<Mutes> for EventBuilder`. A crate with private rows also wraps `PendingList` the
same way, with an `encrypt` that returns its list; the first such crate settles that shape.

```rust,ignore
pub struct Mutes(fava_nip51::List);

impl Draft for Mutes {
    fn draft(&mut self) -> &mut EventBuilder {
        self.0.draft()
    }

    fn draft_ref(&self) -> &EventBuilder {
        self.0.draft_ref()
    }
}

impl Mutes {
    pub fn new() -> Self {
        Self(fava_nip51::List::new().kind(10000))
    }

    pub fn mute_pubkey(self, pubkey: PublicKey) -> Self {
        Self(self.0.add_item(Tag::public_key(pubkey)))
    }
}

impl From<Mutes> for EventBuilder {
    fn from(mutes: Mutes) -> Self {
        Self::from(mutes.0)
    }
}
```
