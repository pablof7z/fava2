# fava-event-builder

The event-construction DSL and JSON draft input. `fava-event-builder` finalizes drafts into the
`Event` owned by [fava-primitives](primitives.md), which owns canonical id calculation. The
consumer contract is in the [README](../../crates/fava-event-builder/README.md).

## Requested

> it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like
>
> let event_builder = EventBuilder::new()
>   .kind(1000)
>   .a_bunch_of_dsl_things()
>
> let event = event_builder.finalize(pubkey) => sets created_at (unless it was already provided via .created_at() DSL), pubkey and calls something to calculate the id of the event.
>
> also should be possible to do let event_builder = EventBuilder::from(<some-random-json>) which will be useful if for example the app wants to provide something for the user to like ltierally write any text in json format and parse that into an event builder, for example maybe
>
> let event_builder = EventBuilder::from({ content: 'hello world', created_at: 10000, tags: [ [ "hello" ] ] })
> event_builder.finalize(<my-pubkey>) // this would fail saying that the event_builder doesn't have a required `kind`
> event_builder.kind(1)
> event_builder.finalize(pubkey) // this would set the pubkey and id
>
> start defining by writing its $write-readme

2026-10-26, current Codex conversation; exact session and UTC message time unavailable. The user
decides the crate boundary after an agent recommended keeping `EventBuilder` in
`fava-primitives`. The code is illustrative syntax. This replaces `primitives.md` A3's builder
ownership and constructor shape. The authorized work starts with documentation.

> EventBuilder::from shouldn't parse the json; it should just receive a json object -- is that possible in rust?

2026-10-26, current Codex conversation; exact session and UTC message time unavailable. This
corrects the agent's JSON-text interpretation in A3: the caller supplies a JSON object, and
`EventBuilder::from` does not own text parsing.

The agent offered to implement the defined JSON-object contract; the user authorized it:

> do it

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The plan
was an agent's; the user directed that it be implemented. For this crate it asks for output-only
`Serialize` showing `kind`, `content`, `tags` and `created_at`, always present, with an absent
kind and creation time as `null`, and no new setters. The e2e REPL's edits go through
`EventBuilder::from` and this serialization ([E2E apps](e2e-apps.md) A56). Semantic tagging of
accounts and events (`p`, `e`, `a`, author tags) belongs to this crate and is deferred.

## Assumptions

- A1. **Dependency.** `fava-event-builder` depends on `fava-primitives`, which does not depend on
  or re-export `fava-event-builder`. Both JSON input and the DSL populate one draft; finalization
  uses the canonical id operation from `fava-primitives`.
- A2. **Rust API.** `EventBuilder::new() -> Self` starts a draft. `kind(impl Into<Kind>)` and
  `content(impl Into<String>)` set fields; `created_at(Timestamp)` sets the time. Existing
  `tag(Tag)` and `tags(impl IntoIterator<Item = Tag>)` append tags in order. Setters consume and
  return `Self`. `finalize(&self, pubkey: PublicKey) -> Result<Event, BuildError>` borrows the
  draft so failure leaves it editable. `BuildError::MissingKind` identifies the required field.
- A3. **JSON object.** `EventBuilder::from(object: serde_json::Value) -> Result<Self, serde_json::Error>` is an
  inherent, fallible constructor, not the infallible `std::convert::From` trait. The caller
  supplies an already constructed object, for example with `serde_json::json!`, and owns any
  preceding text parsing. A missing `kind` is accepted in the draft; finalization reports the
  missing required field. `serde_json::from_value` converts the existing field types during
  construction and returns their serde errors. The object is read as a JSON map before its
  fields are converted; `EventBuilder` has no `Deserialize` implementation or JSON text
  constructor.
- A4. **Event result.** Finalization returns the ordinary `fava_primitives::Event` with
  `sig == None`. Signing stays a separate operation, as previously requested.
- A5. **Draft defaults and JSON fields.** Empty content and no tags are the defaults for both
  `new()` and omitted JSON fields. Kind and creation time remain unset until supplied or, for
  creation time, chosen by finalization. Deserialization ignores other JSON fields, including
  supplied `id`, `pubkey` and `sig`; finalization supplies the author, canonical id and `None`
  signature. This uses the draft defaults and the existing serde field conversions.
- A6. **Borrowed finalization.** Finalization clones the draft's content and tags. With an
  unset creation time, each invocation chooses the current time anew; an explicit time remains
  fixed. `fava-primitives::compute_id` is the public pure operation called by both construction
  and `Event::compute_id`.
- A7. **Output-only serialization (2026-10-27).** `EventBuilder` implements `serde::Serialize`
  and nothing else of serde. It serializes as `{ kind, content, tags, created_at }`, the four
  fields in that order, all always present; an unset kind and creation time are `null`, and tags
  keep their order. It has no `Deserialize` and no JSON text constructor: input stays
  `EventBuilder::from` (A3), which reads the serialized form back into the same draft. A caller
  that inspects a draft or edits it as JSON uses this serialization instead of a second copy of
  the fields; no setters were added for it.

## Design

`fava-event-builder` owns event drafts, their DSL and JSON input, and finalization.
`fava-primitives` owns `Event`, its field types and the canonical id calculation. Protocol
construction composes the DSL; signing receives the resulting event through its separate owner.

A draft can be incomplete. Callers either start empty and set fields through chained methods or
supply a JSON object and continue editing through those same methods. Finalization requires `kind`,
sets the author's public key, chooses the explicit creation time or the current time, and calls
the id operation from `fava-primitives`. Failure identifies the missing `kind` and leaves the
draft available to complete and finalize again.

`EventBuilder` is exported only by `fava-event-builder`; `fava-primitives` has no builder module
or re-export. Apps and protocol construction import the DSL from its owning crate.

A draft can be shown: its `Serialize` output is the four editable fields (A7). Showing a draft
and rebuilding it through `EventBuilder::from` are the whole of the crate's JSON surface.
