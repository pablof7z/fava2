# fava-event-builder

A Rust DSL for assembling Nostr events from fields or JSON objects. Edit the draft through
`EventBuilder`, then finalize for an author's public key to receive a `fava_primitives::Event`.
`fava-event-builder` owns the DSL and finalization; `fava-primitives` owns the event type and its
canonical id calculation.

## Build an event

```rust
use fava_event_builder::EventBuilder;
# use fava_primitives::{PublicKey, Tag};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let pubkey = PublicKey::from_hex("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798")?;

let builder = EventBuilder::new()
    .kind(1000)
    .content("hello world")
    .tag(Tag::hashtag("nostr"));

let event = builder.finalize(pubkey)?;
# assert_eq!(event.kind.as_u16(), 1000);
# Ok(())
# }
```

`new()` starts a draft with empty content and no tags. `kind` accepts a kind number or a
`fava_primitives::Kind`; `content` sets the content string. `tag` appends a tag, and `tags`
appends several in order. `created_at(Timestamp::from_secs(seconds))` sets an explicit creation
time. These methods return the builder for chaining.

`finalize(pubkey)` sets the author, uses the supplied `created_at` or the current time, and asks
`fava-primitives` to calculate the id from the completed fields. It returns an event with
`sig == None`, ready for the caller's separate signing step.

## Start from a JSON object

`EventBuilder::from` receives an already constructed `serde_json::Value` object and converts its
fields into an editable draft. `serde_json::json!` builds such an object directly:

```rust
# use fava_event_builder::EventBuilder;
# use fava_primitives::PublicKey;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let pubkey = PublicKey::from_hex("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798")?;
let builder = EventBuilder::from(serde_json::json!({
    "content": "hello world",
    "created_at": 10000,
    "tags": [["hello"]]
}))?;

let error = builder.finalize(pubkey).unwrap_err();
println!("{error}"); // identifies the missing required `kind`

let builder = builder.kind(1);
let event = builder.finalize(pubkey)?;

assert_eq!(event.created_at.as_secs(), 10000);
assert_eq!(event.pubkey, pubkey);
# Ok(())
# }
```

When input arrives as text, the caller parses it into a JSON value before passing the object to
`from`. This constructor returns a `Result`. A missing `kind` is allowed in the draft and
reported as `BuildError::MissingKind` when it is finalized. Field conversion uses the existing
serde implementations; omitted content and tags use the empty defaults.
Other JSON fields are ignored. The JSON fields populate the same draft, which accepts the same
DSL edits as a new draft.

`finalize` borrows the builder and returns a `Result<Event, _>`. A failed attempt leaves the
draft available for correction, as above.

An unset creation time is chosen afresh for each call to `finalize`; an explicit time stays fixed.

## Inspect a draft

`EventBuilder` implements `serde::Serialize` for output only. A draft serializes as
`{ kind, content, tags, created_at }`; all four fields always appear, and an unset `kind` or
`created_at` is `null`. JSON input still goes through `EventBuilder::from`, so a serialized draft
passed back to `from` rebuilds the same draft.

```rust
# use fava_event_builder::EventBuilder;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let draft = EventBuilder::new().content("hello world");
let shown = serde_json::to_value(&draft)?;
assert_eq!(
    shown,
    serde_json::json!({ "kind": null, "content": "hello world", "tags": [], "created_at": null })
);
let same = EventBuilder::from(shown)?;
# let _ = same;
# Ok(())
# }
```
