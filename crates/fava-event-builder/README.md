# fava-event-builder

A Rust DSL and JSON input for assembling Nostr events. Start with event fields, edit them through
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

## Start from JSON text

`EventBuilder::from` parses JSON text into an editable draft. An app can pass the text a user
wrote directly:

```rust
let builder = EventBuilder::from(r#"{
    "content": "hello world",
    "created_at": 10000,
    "tags": [["hello"]]
}"#)?;

let error = builder.finalize(pubkey).unwrap_err();
println!("{error}"); // identifies the missing required `kind`

let builder = builder.kind(1);
let event = builder.finalize(pubkey)?;

assert_eq!(event.created_at.as_secs(), 10000);
assert_eq!(event.pubkey, pubkey);
```

`from(json: &str)` is a fallible constructor, returning a `Result`; malformed JSON is a parse
error. A missing `kind` is allowed in the draft and reported when it is finalized. The JSON
fields populate the same draft, which accepts the same DSL edits as a new draft.

`finalize` borrows the builder and returns a `Result<Event, _>`. A failed attempt leaves the
draft available for correction, as above.
