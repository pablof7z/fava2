# fava-event-builder

A Rust DSL for assembling Nostr events from fields or JSON objects. Edit the draft through
`EventBuilder`, then finalize for an author's public key to receive a `fava_primitives::Event`.
`fava-event-builder` owns the DSL and finalization; `fava-primitives` owns the event type and its
canonical id calculation.

This README defines the intended API. Implementation is pending.

## Build an event

```rust
use fava_event_builder::EventBuilder;

let builder = EventBuilder::new()
    .kind(1000)
    .content("hello world")
    .tag(Tag::hashtag("nostr"));

let event = builder.finalize(pubkey)?;
```

`new()` starts a draft. `kind` and `content` set their fields; `tag` appends a tag, and `tags`
appends several in order. `created_at(Timestamp::from_secs(seconds))` sets an explicit creation
time. These methods return the builder for chaining.

`finalize(pubkey)` sets the author, uses the supplied `created_at` or the current time, and asks
`fava-primitives` to calculate the id from the completed fields. It returns an event with
`sig == None`, ready for the caller's separate signing step.

## Start from a JSON object

`EventBuilder::from` receives an already constructed `serde_json::Value` object and converts its
fields into an editable draft. `serde_json::json!` builds such an object directly:

```rust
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
```

When input arrives as text, the caller parses it into a JSON value before passing the object to
`from`. This constructor returns a `Result`. A missing `kind` is allowed in the draft and
reported when it is finalized. The JSON fields populate the same draft, which accepts the same
DSL edits as a new draft.

`finalize` borrows the builder and returns a `Result<Event, _>`. A failed attempt leaves the
draft available for correction, as above.
