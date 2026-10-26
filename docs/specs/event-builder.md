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

## Assumptions

- A1. **Dependency.** `fava-event-builder` depends on `fava-primitives`, which does not depend on
  or re-export `fava-event-builder`. Both JSON input and the DSL populate one draft; finalization
  uses the canonical id operation from `fava-primitives`.
- A2. **Rust API.** `EventBuilder::new() -> Self` starts a draft. `kind(u16)` and
  `content(impl Into<String>)` set fields; `created_at(Timestamp)` sets the time. Existing
  `tag(Tag)` and `tags(impl IntoIterator<Item = Tag>)` append tags in order. Setters consume and
  return `Self`. `finalize(&self, pubkey: PublicKey) -> Result<Event, _>` borrows the draft so
  failure leaves it editable. Error type names remain undefined at this documentation step.
- A3. **JSON object.** `EventBuilder::from(object: serde_json::Value) -> Result<Self, _>` is an
  inherent, fallible constructor, not the infallible `std::convert::From` trait. The caller
  supplies an already constructed object, for example with `serde_json::json!`, and owns any
  preceding text parsing. A missing `kind` is accepted in the draft; finalization reports the
  missing required field. No extra JSON conversion API is introduced. The conversion's
  fallibility remains an agent API assumption; validation timing for other invalid input is
  not decided here.
- A4. **Event result.** Finalization returns the ordinary `fava_primitives::Event` with
  `sig == None`. Signing stays a separate operation, as previously requested.
- A5. **Open JSON and omission details.** Defaults or requirements for omitted `content` and
  `tags`, unknown JSON fields, and supplied `id`, `pubkey` or `sig` are not decided. The README
  examples provide `content` and `tags`; the supplied author at finalization and freshly computed
  id remain the requested output contract.

## Design

`fava-event-builder` owns event drafts, their DSL and JSON input, and finalization.
`fava-primitives` owns `Event`, its field types and the canonical id calculation. Protocol
construction composes the DSL; signing receives the resulting event through its separate owner.

A draft can be incomplete. Callers either start empty and set fields through chained methods or
supply a JSON object and continue editing through those same methods. Finalization requires `kind`,
sets the author's public key, chooses the explicit creation time or the current time, and calls
the id operation from `fava-primitives`. Failure identifies the missing `kind` and leaves the
draft available to complete and finalize again.

This step defines the contract in the README and specifications. Moving the implementation and
updating its consumers remain pending; current code still exports `EventBuilder` from
`fava-primitives`.
