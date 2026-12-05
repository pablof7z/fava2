# fava-nip51

The list primitive for NIP-51: public items in an event's tags, encrypted items in its content, and
the edits and reads both need, for an event of any kind. `fava-nip51` owns no kind and no tag name,
and decrypts nothing. A crate for one list concept (simple groups, mutes, bookmarks) spells its kind
and its rows and wraps `List` in its own type.

## Edit and publish a list

`List` is an event draft. It implements `fava_event_builder::EventBuilderExt` (also `fava::EventBuilderExt`), so every
event-builder setter works on it: `kind`, `created_at`, `tag`, `encrypt` and the rest. It converts
into an `EventBuilder`, so `fava.publish(list)` publishes it, finalized as the publishing session,
like any other draft. It adds `add_item(tag)` and `remove_item(tag)` for the public items, and
`add_private_item(tag)` and `remove_private_item(tag)` for the encrypted ones.

```rust,ignore
use fava::EventBuilderExt;
use fava_nip51::List;

// Public items: a tag each. Publishes offline too, as an unsigned event.
let list = List::new().kind(12345).add_item(Tag::public_key(alice));
fava.publish(list).start()?;

// Private items: start from the decrypted list, edit, encrypt, publish.
let current = fava.decrypt(&event).await?;
let list = List::from(&current)
    .add_private_item(Tag::public_key(bob))
    .remove_item(Tag::public_key(carol))
    .encrypt(&fava) // NIP-44 to the logged-in key, which becomes the author
    .await?;
fava.publish(list).start()?;
```

`List::from(&decrypted)` starts from a decrypted list and knows its encrypted items.
`List::from(&event)` starts from an event that was not decrypted, for public edits. In both the
author, creation time, id and signature are unset. `List::new()` is the empty list, so the first edit
of a list that does not exist yet is the same call.

- Default matching uses one rule in both sections:
  - A tag of length `<= 1`, such as a stray `["p"]`, matches only an identical tag.
  - A single-letter NIP-01 tag (`p`, `e`, `a`, `t`, `r`, …) compares `[..2]` (tag name and primary
    value), ignoring differing optional hints in cells `2+`: `["e", id, "wss://a"]` and
    `["e", id, "wss://b"]` match each other.
  - A multi-letter tag uses one-way prefix matching (`item.starts_with(tag)`), so longer rows with
    trailing metadata match while shorter malformed rows neither block adds nor get removed.
  - For domain-specific equivalence (such as canonical URL equality), use `add_item_matching`,
    `remove_items_matching`, `add_private_item_matching`, and `remove_private_items_matching`.
  An add does nothing when its section already has a match; a removal removes every match. Each
  call touches only its own section; other tags, such as a set's `d`, stay.
- No edit decrypts. A public edit leaves the content byte for byte, and so does a list whose
  encrypted items were not edited.
- A private edit sets the encrypted items as content to encrypt (`Encrypted::to_self`), or empty
  content when none is left. Until `encrypt` runs, publishing fails with
  `PublishError::Build(BuildError::Unencrypted)`.
- On a `List::from(&event)` whose content is not empty, the encrypted items are unknown: a private
  edit is refused: the list stops finalizing with `BuildError::Refused`, so publishing fails and no
  private item is dropped. Public edits still work and leave the content untouched. Edit private
  items from `List::from(&decrypted)`.

## Read a list

The public items are `event.tags`. The encrypted ones come from the decrypted list:

```rust,ignore
let private = List::from(&fava.decrypt(&event).await?).private_items().unwrap_or_default();
for item in event.tags.iter().chain(&private) {
    println!("{:?}", item.as_slice());
}
```

`private_items()` is `None` when the items are unknown: a list from an event that was not decrypted
and has content, or plaintext that is not a JSON array. A row that is not an array of strings is
skipped when read and kept when written.

## Encryption

The encrypted section is the NIP-51 JSON array of tags, encrypted to the author's own key.
`fava.decrypt` reads NIP-04 and NIP-44; `encrypt` always writes NIP-44, so an old NIP-04 list becomes
NIP-44 the first time an encrypted item is added or removed, and a public-only edit leaves it NIP-04.

## A typed list

A list concept's crate wraps `List`: a constructor that sets its kind, `From<&Event>` and
`From<&Decrypted>`, `EventBuilderExt` through one accessor to the inner builder, its domain edits as item
calls, and `From<Mutes> for EventBuilder`.

```rust,ignore
pub struct Mutes(fava_nip51::List);

impl EventBuilderExt for Mutes {
    fn event_builder_mut(&mut self) -> &mut EventBuilder {
        self.0.event_builder_mut()
    }

    fn event_builder(&self) -> &EventBuilder {
        self.0.event_builder()
    }
}

impl Mutes {
    pub fn new() -> Self {
        Self(fava_nip51::List::new().kind(10000))
    }

    pub fn mute_pubkey(self, pubkey: PublicKey) -> Self {
        Self(self.0.add_item(Tag::public_key(pubkey)))
    }

    pub fn mute_pubkey_privately(self, pubkey: PublicKey) -> Self {
        Self(self.0.add_private_item(Tag::public_key(pubkey)))
    }
}

impl From<Mutes> for EventBuilder {
    fn from(mutes: Mutes) -> Self {
        Self::from(mutes.0)
    }
}
```
