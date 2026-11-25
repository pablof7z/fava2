# fava-profile

Reading and editing a kind 0 profile: `Profile`, an event draft that holds the profile as a JSON
object in the content and as one tag per field.

## Requested

> I'm thinking of a `/profile` command that publishes a kind:0 for example

2026-11-25, current Codex conversation. The approved
[profile command plan](../../specs/002-fava-repl-profile-command/plan.md) describes both entry
points and uses this crate's read and patch behavior.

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

> btw, there was a PR on the nips repo proposing putting the json contents of kind:0s as tags as
> well in the event since that is more correct. I want the fava-profile to read/write both as
> json-stringified content as well as tags

The same session. The PR is nostr-protocol/nips#1770 (open): it deprecates the content, says
"Clients SHOULD write metadata as both tags and legacy stringified JSON", and writes `bot` as the
tag text `true` or `false`.

> whenever ANYTHING renders on the screen something that would be a pubkey, there should be an attempt to load the kind:0 from the indexer relays and (when known) from the relays the pubkey publishes to

2026-05-25 10:21, Claude Code session `86221d39-67d3-484d-8979-b91cf75a5a72`, NMP. *Adjacent*: the
words are about NMP, and the same rule is wanted here ([Wanted capabilities](../notes/wanted-capabilities.md)).

> the tokenizer shouldn't trigger the retrieval, instead the presentation later (swift, android, tui, etc) should say "hey, I want to render the name of the user, give me the name) which should trigger the whole flow the I outlined -- does that make sense?

2026-05-25 10:32, same session. *Adjacent*: a view asking for a name starts the kind 0 load, so the
crate has a live profile query (A15).

Adjacent demands that apply: a protocol crate decodes its protocol and checks nothing else, and
broken events still work ([Protocols](protocols.md)); builders do not pin an author
([Protocols](protocols.md)).

## Assumptions

- A20. **Base for a profile edit (2026-11-25, approved plan).** The editor starts from the
  best known profile when one is available. A first profile requires a completed routed
  backfill; unresolved routing, failed reads, and no destination are distinct from an empty
  profile. The reader returns the normal unpinned draft. The command names the account as
  author at submission, so normal publish validation handles an account mismatch.

- A1. `Profile` wraps an `EventBuilder` and implements `Draft`, so every event-builder setter works
  on it, as for `fava_follows::FollowList`.
- A2. The profile is held in two encodings, the content JSON object and one tag per field
  (`["name", "Pablo"]`), as nips#1770 proposes. Readers parse on each call; each setter rewrites
  only its own key, in both, at once. Unknown keys are kept; key order may change.
- A3. Content that is not a JSON object reads as no field from the content, and the first setter
  replaces it with an object. `get(key)` returns the first tag named `key` as a `Value::String`,
  else the content value of any JSON type, `null` included. A typed reader returns `None` for a
  value that is not a string.
- A4. The named fields are the NIP keys: `name`, `display_name`, `about`, `picture`, `banner`,
  `website`, `nip05`, `lud16` (NIP-01, NIP-24, NIP-05, NIP-57). Each has a reader `name()` and a
  setter `set_name(..)`; both are `get` and `set` with their key.
- A5. `set(key, v)` writes `v` in the content, drops every tag named `key` and appends
  `[key, text]`: a string as it is, any other value as its JSON text (`true` is `"true"`).
  `set(key, Value::Null)` writes `null` in the content and no tag. There is no removal.
- A6. `set_nip05` stores a bare domain (no `@`) as `_@domain`; text with an `@` is stored as given.
  Reading returns the stored text.
- A7. `Profile::from(&event)` and `From<Event>` keep the event's content and tags untouched, force
  the kind to 0 and leave the author, creation time, id and signature unset, as `FollowList::from`
  does. Nothing is synced on the read path.
- A8. `From<Profile> for EventBuilder` is the one way out. `Profile` has no `finalize`; the
  consumer finalizes the builder or hands the profile to a call that takes `impl Into<EventBuilder>`.
  The exit syncs the two encodings (A13).
- A9. Not included: `lud06`, removing a key, a multi-value tag API, and presence-only tags such as
  `["bot"]` (a tag without a value is not read). A live profile query was excluded too; A15 adds it.
- A15. `fava.profile(key) -> Live<Option<Profile>>` (the `FavaProfile` extension trait, imported
  with `use fava_profile::FavaProfile`; it was the free function `profile(&fava, key)` until the
  Swift review, [Swift bindings](swift-bindings.md) A20) is the key's newest kind 0 as a live value,
  `None` until one is known. It is one `fava.subscribe` of `{kinds: [0], authors: [key]}` under the
  routers installed on `fava`, so the load goes where they send a kind 0 for that author (with the
  outbox router: the indexers and, once known, the author's write relays); `fava-profile` names no
  relay. A callback keeps the newest event the subscription selects (kind 0 is replaceable, so
  there is one), and the value maps it through `Profile::from`. The subscription is held by the
  returned `Live` (`keep_alive`), so it ends when that value and every view derived from it are
  dropped. Several calls for one key are separate subscriptions that `fava` groups like any
  others. It needs a Tokio runtime and adds `fava` and `fava-live` as dependencies, as
  `fava-follows` has `fava`. Tested in the crate against a fixed-relay router and a scripted
  transport: the REQ carries the kind and author, the relay's answer and its replacement show, and
  dropping the value sends CLOSE.
- A10. A profile edited elsewhere in the meantime is not merged: the edit is a complete builder from
  the best version known and is published like any event ([fava-publications](publications.md) A24).
  `fava-profile` builds nothing for it.
- A11. The consumer line is `fava.publish(profile).start()?`: `Fava::publish` takes an event
  builder and finalizes it ([fava-publications](publications.md) A43). The README's example of it
  is compiled, so `fava` is a dev-dependency.

- A12. Tags win when reading (nips#1770 calls them the more correct encoding and deprecates the
  content). Events in the wild carry only the content, so a missing tag falls back to it.
- A13. The exit syncs once, built from `get` and `set` so one rule decides the winner: each content
  key whose first tag is missing or differs is set to what `get` returns (the tag's text if there
  is one); each of the eight named keys present in the tags but not the content is set the same
  way. Keys where the content and the first tag already agree are left alone, so extra same-named
  tags survive. Syncing at the exit and not on read keeps `From<&Event>` free of work.
- A14. Raw `Draft::tag` and `retain_tags` stay raw. Removing a `name` tag with `retain_tags` brings
  it back from the content at the exit.
- A19. `Profile::name_to_show() -> Option<String>` is the name an app draws, the user's "give me
  the name" (2026-05-25 10:32, [Swift bindings](swift-bindings.md) A22): `display_name`, else
  `name` (NIP-24), where tags win as in `get`, skipping a value that is empty or only whitespace
  and a value that is not text. `None` when neither has text, so the app draws its own placeholder
  (the user: how a pubkey is shortened is the app's call). It reads the content once. The profile
  is the editing draft, so the parse is not cached in it.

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
fava.publish(profile).start()?;
let name = Profile::from(&other_event).name();
```
