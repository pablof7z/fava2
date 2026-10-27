# fava-event-builder

Assemble a Nostr event in Rust from chained calls or from a JSON object, then finalize it for an
author. `finalize` fills in the author's public key, the creation time and the event id, and returns
an unsigned `Event`. Drafts can be edited between
finalizations and shown as JSON.

## Build an event

```rust
use fava_event_builder::EventBuilder;
# use fava_primitives::{PublicKey, Tag};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_byte_array([1; 32]);

let event = EventBuilder::new()
    .kind(1000)
    .content("hello world")
    .tag(Tag::hashtag("nostr"))
    .finalize(author)?;

println!("{} by {}", event.id, event.pubkey);
# Ok(())
# }
```

`new()` starts with empty content and no tags. `kind` takes a number or a `Kind`.
`content` sets the content string, `tag` appends one tag, `tags` appends several in order, and
`created_at(Timestamp)` sets an explicit creation time. All return the builder for chaining.

`finalize(&self, author)` borrows the draft and returns `Result<Event, BuildError>`. The event
carries the given author, the explicit `created_at` or else the current time, and the id of the
completed fields. An unset creation time is chosen afresh on each call; an explicit one stays fixed.

## Tag a public key

`tag_pubkey(pubkey)` appends `["p", "<public key hex>"]` unless the draft already has a tag with
the name `p` and that key as its first value, whichever call added it. The existing tag stays as
it is, so a `p` tag that carries a relay hint is not replaced.

```rust
# use fava_event_builder::EventBuilder;
# use fava_primitives::{PublicKey, Tag};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let alice = PublicKey::from_byte_array([1; 32]);
let draft = EventBuilder::new()
    .kind(1)
    .tag(Tag::public_key(alice))
    .tag_pubkey(alice); // already tagged, nothing is added
# let event = draft.finalize(alice)?;
assert_eq!(event.tags.len(), 1);
# Ok(())
# }
```

`tag`, `tags` and `EventBuilder::from` append the rows they are given as written, repeated rows
included: a caller that writes a tag twice gets it twice.

## Tag an event

`tag_event(&event)` appends, in this order, `["a", "<kind>:<pubkey>:<d>"]` when the event is
replaceable or addressable, `["e", "<event id>", "", "<author hex>"]` and `["p", "<author hex>"]`.
The empty third value is the relay hint slot; the builder knows no relay. An ephemeral event gets
the `e` and `p` tags only. A row is skipped when the draft already has a tag with the same name and
first value, so tagging the same event twice, or an event whose author is already tagged, adds only
what is missing and leaves the existing rows as they are.

```rust
# use fava_event_builder::EventBuilder;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let alice = fava_primitives::PublicKey::from_byte_array([1; 32]);
# let bob = fava_primitives::PublicKey::from_byte_array([2; 32]);
let article = EventBuilder::new()
    .kind(30023)
    .tag(fava_primitives::Tag::identifier("my-article"))
    .finalize(alice)?;
let reaction = EventBuilder::new()
    .kind(7)
    .content("+")
    .tag_event(&article) // a, e and alice's p
    .tag_event(&article) // nothing new
    .finalize(bob)?;
assert_eq!(reaction.tags.len(), 3);
# Ok(())
# }
```

On a kind 1 draft, the unmarked `e` tag reads as a reply to that event to NIP-10 readers. To reply
to a note, use `reply`.

## Reply to a note

`EventBuilder::reply(&parent)` starts a kind 1 draft with the NIP-10 tags for a reply to a kind 1
`parent`. Content and creation time stay unset, so set the content and finalize as usual.

```rust
# use fava_event_builder::EventBuilder;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let alice = fava_primitives::PublicKey::from_byte_array([1; 32]);
# let bob = fava_primitives::PublicKey::from_byte_array([2; 32]);
# let carol = fava_primitives::PublicKey::from_byte_array([3; 32]);
let root = EventBuilder::new().kind(1).content("hello").finalize(alice)?;
let first = EventBuilder::reply(&root).content("hi alice").finalize(bob)?;
// ["e", root.id, "", "root", alice], ["p", alice]
let second = EventBuilder::reply(&first).content("hi both").finalize(carol)?;
// ["e", root.id, "", "root", alice], ["e", first.id, "", "reply", bob],
// ["p", bob], ["p", alice]
assert_eq!(second.tags.len(), 4);
# Ok(())
# }
```

A reply to a thread's root has the one row `["e", <root id>, "", "root", <root author>]`. A reply to
any other note has the root row, then `["e", <parent id>, "", "reply", <parent author>]`. The
root is read from the parent's `e` tags: the row marked `root`, else the row marked `reply`, else
the first `e` row (the deprecated positional scheme), else the parent is the root. A root row
that the parent wrote keeps its relay hint, and keeps its author when it has one. The `p` tags are
the parent's author, the root's author when known, and every `p` tag of the parent with its relay
hint, each once. `reply` appends through the same duplicate check as `tag_pubkey`.

`reply` panics for a parent that is not kind 1: the reply to another kind is a NIP-22 comment,
which is not built yet. Setting `kind` afterwards replaces the kind and keeps the tags.

## Start from a JSON object

`EventBuilder::from` takes a `serde_json::Value` object, such as one built with `json!` or parsed
from text the user wrote, and returns a draft that accepts the same edits.

```rust
# use fava_event_builder::EventBuilder;
# use fava_primitives::PublicKey;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let author = PublicKey::from_byte_array([1; 32]);
let draft = EventBuilder::from(serde_json::json!({
    "kind": 1,
    "content": "hello world",
    "tags": [["t", "nostr"]]
}))?
.content("edited");

let event = draft.finalize(author)?;
assert_eq!(event.content, "edited");
# Ok(())
# }
```

- Recognized fields are `kind`, `content`, `tags` and `created_at`; a field of the wrong type is an
  error. Omitted `content` and `tags` take the empty defaults; other fields, including `id`,
  `pubkey` and `sig`, are ignored.
- A draft may lack `kind`. `finalize` then fails with `BuildError::MissingKind`; the draft stays
  available, so set the kind and finalize again.

## Show a draft

A draft implements `serde::Serialize` as `{ kind, content, tags, created_at }`. All four fields
appear, with an unset `kind` or `created_at` as `null`. Passing that value to `EventBuilder::from`
rebuilds the same draft, so a draft can be shown as JSON, edited, and loaded back.

```rust
# use fava_event_builder::EventBuilder;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let shown = serde_json::to_value(EventBuilder::new().content("hello world"))?;
// { "kind": null, "content": "hello world", "tags": [], "created_at": null }
let draft = EventBuilder::from(shown)?;
# let _ = draft;
# Ok(())
# }
```
