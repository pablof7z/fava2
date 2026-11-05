# fava-profile

Reading and editing a kind 0 profile: `Profile`, an event draft whose content is the profile's JSON
object.

## Requested

> I want to have a fava-profile crate that gives me a nice dsl around reading someone's profile and editing my profile, something like
> let myProfile = fava_profile::new()
> .name("Pablo")
> .image("<some-url>")
> .banner("<some-url>")
> it should be possible to edit my profile like with
> let myProfile = fava_profile::from(some_existing_event)
> myProfile.bio("my new bio")
> fava.publish(myProfile)
> it should be based on event builder so it inherits the same properties it does
> to read the profile ideally I would be able to do something like
> let profile = fava_profile::wrap(some_profile_event)
> println(profile.name)
> explore, and propose a dsl that is rust idiomatic and coherent

2026-11-05 14:31, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`. The spellings are
examples; the user asked the agent to propose the DSL.

> add a generic get/set

The same session.

An agent asked whether the fields are named `about`/`picture` or `bio`/`image`; the user answered:

> whatever the nip says, I think it is about/picture, yes

An agent asked whether `set_nip05("f7z.io")` stores `_@f7z.io`; the user answered:

> yeah

> can't it like inherit from EventBuilder so that if a new method is added to it `Profile` automatically gets it?

The same session. Rust's form of this is the `Draft` trait; every `EventBuilder` method a wrapper
should have lives on it ([fava-event-builder](event-builder.md) A22), so `impl Draft for Profile`
inherits all of them, readers included.

Adjacent demands that apply: a protocol crate decodes its protocol and checks nothing else, and
broken events still work ([Protocols](protocols.md)); builders do not pin an author
([Protocols](protocols.md)).

## Assumptions

- A1. `Profile` wraps an `EventBuilder` and implements `Draft`, so every event-builder setter works
  on it, as for `fava_follows::FollowList`.
- A2. The content JSON is the only copy of the profile. Readers parse it on each call; each setter
  rewrites only its own key at once. Unknown keys are kept; key order may change.
- A3. Content that is not a JSON object reads as no field, and the first setter replaces it with an
  object. A value of the wrong JSON type reads as `None` from a typed reader; `get` returns it as
  it is.
- A4. The named fields are the NIP keys: `name`, `display_name`, `about`, `picture`, `banner`,
  `website`, `nip05`, `lud16` (NIP-01, NIP-24, NIP-05, NIP-57). Each has a reader `name()` and a
  setter `set_name(..)`; both are `get` and `set` with their key.
- A5. `set(key, Value::Null)` writes `null`. There is no removal.
- A6. `set_nip05` stores a bare domain (no `@`) as `_@domain`; text with an `@` is stored as given.
  Reading returns the stored text.
- A7. `Profile::from(&event)` and `From<Event>` keep the event's content and tags, force the kind to
  0 and leave the author, creation time, id and signature unset, as `FollowList::from` does.
- A8. `From<Profile> for EventBuilder` is the one way out. `Profile` has no `finalize`; the
  consumer finalizes the builder or hands the profile to a call that takes `impl Into<EventBuilder>`.
- A9. Not included: `lud06`, removing a key, a live profile query.
- A10. A profile edited elsewhere in the meantime is not merged: the edit is a complete builder from
  the best version known and is published like any event ([fava-publications](publications.md) A24).
  `fava-profile` builds nothing for it.
- A11. The consumer target is `fava.publish(profile).start()?`. While `Fava::publish` takes a signed
  `Arc<Event>`, the profile is signed with `fava.sign(profile)` first, and the README shows that.

## Design

`fava-profile` depends on `fava-event-builder`, `fava-primitives` and `serde_json`, and on no
other fava crate. It owns the kind 0 field names and nothing else: signing, publishing and
querying profiles belong to their owners.

```rust
pub struct Profile(EventBuilder);
impl Profile {
    pub fn new() -> Self;                       // kind 0, content "{}"
    pub fn get(&self, key: &str) -> Option<serde_json::Value>;
    pub fn set(self, key: impl Into<String>, value: impl Into<serde_json::Value>) -> Self;
    pub fn name(&self) -> Option<String>;
    pub fn set_name(self, value: impl Into<String>) -> Self;
    // the same pair for display_name, about, picture, banner, website, nip05, lud16
}
impl From<&Event> for Profile {}  impl From<Event> for Profile {}
impl From<Profile> for EventBuilder {}
impl Draft for Profile {}
```

```rust
let profile = Profile::from(&event).set_about("my new bio");
let event = fava.sign(profile).await?;
fava.publish(Arc::new(event)).start()?;
let name = Profile::from(&other_event).name();
```
