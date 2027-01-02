# fava-profile

Reads and edits a kind 0 profile. `Profile` is an event draft that holds the profile twice, as the
content's JSON object and as one tag per field (`["name", "Pablo"]`, as
[nips#1770](https://github.com/nostr-protocol/nips/pull/1770) proposes), with a reader and a setter for each field NIP-01, NIP-24, NIP-05 and NIP-57 name:
`name`, `display_name`, `about`, `picture`, `banner`, `website`, `nip05` and `lud16`. `get` and
`set` reach any other key.

## Build a profile

```rust
use fava_event_builder::EventBuilder;
use fava_profile::Profile;
use fava_test_support::TestAccount;

let me = TestAccount::new("me").public_key();
let profile = Profile::new()
    .set_name("Pablo")
    .set_picture("https://example.com/me.png")
    .set_banner("https://example.com/banner.png")
    .set_nip05("f7z.io"); // a bare domain is stored as "_@f7z.io"

let event = EventBuilder::from(profile).finalize(me).unwrap();
assert_eq!(event.kind, 0);
```

`Profile` implements `EventBuilderExt`, so every event-builder setter (`created_at`, `tag`, and the rest)
works on it. `EventBuilder::from(profile)` is the one way out: finalize it, or pass the profile to
anything that takes `impl Into<EventBuilder>`.

## Edit and read a profile

`Profile::from(&event)` (also `From<Event>`) starts from an existing profile: its content and tags
stay, the kind is forced to 0, and the author, creation time, id and signature are unset. It is
also how to read one.

```rust
# use fava_event_builder::EventBuilder;
# use fava_profile::Profile;
# use fava_test_support::TestAccount;
# let me = TestAccount::new("me").public_key();
# let event = EventBuilder::from(Profile::new().set_name("Pablo")).finalize(me).unwrap();
let profile = Profile::from(&event);
assert_eq!(profile.name().as_deref(), Some("Pablo"));

let edited = profile.set_about("my new bio");
assert_eq!(edited.name().as_deref(), Some("Pablo"));
```

Readers read the first tag of that name, then the content. Each setter writes its own key in the
content and replaces its tags with one `[key, text]` (a string as it is, anything else as JSON text:
`true` is `"true"`), and keeps every other key, including ones this crate has no name for (key
order may change). `set(key, Value::Null)` writes `null` and no tag; there is no removal. `get`
returns a tag value as a string and a content value as it is; a typed reader returns `None` for
anything that is not text. Content that is not a JSON object reads as no content field, and the
first setter replaces it with an object.

`From<&Event>` changes nothing. `EventBuilder::from(profile)` syncs the two encodings: a field in
only one is written to the other (tags win when they differ), and fields where they agree are left
alone. Raw `tag` and `retain_tags` stay raw, so a `name` tag removed with `retain_tags` returns
from the content at that point. Tags without a value, such as `["bot"]`, are not read.

```rust
# use fava_profile::Profile;
let profile = Profile::new().set("pronouns", "they/them");
assert_eq!(profile.get("pronouns"), Some("they/them".into()));
```

## Publish

Hand the finished profile to `fava`. Publishing finalizes it as the publishing session and signs
it:

```rust,no_run
# use fava::Fava;
# use fava_profile::Profile;
# fn demo(fava: Fava) -> Result<(), Box<dyn std::error::Error>> {
let profile = Profile::new().set_name("Pablo");
fava.publish(profile).start()?;
# Ok(())
# }
```

Replacing a profile someone edited elsewhere in the meantime is a publication concern
([fava-publications](../fava-publications/README.md)); `Profile` only builds the next event.

## Read a key's profile live

`fava.profile(key)` (`use fava_profile::FavaProfile;`) returns a lazy `LatestQuery<Profile>`
(`#[must_use]`): nothing starts until `.start()`. Chain relay, session, cache, staleness, or
`close_on_eose` options before starting, then call `.start().live()` for a `Live<Option<Profile>>`
(`None` until a kind 0 is known). Under `fava`'s routers, `fava-router-outbox` uses indexers to
resolve the author's relay list and reads kind 0 from the author's own write relays. Dropping the
started `LatestSubscription<Profile>` keeps the subscription open while any clone of `.live()` or a
view derived from it is held. It needs a Tokio runtime.

`name_to_show()` is the name an app draws: `display_name`, else `name` (NIP-24), skipping a value
that is empty or only whitespace, read from the content once. It is `None` when neither has text,
and the app then draws its own placeholder, such as a shortened npub: the user ruled that
shortening is the app's choice.

```rust,no_run
# use fava::Fava;
# use fava_primitives::PublicKey;
use fava_profile::FavaProfile;
# fn demo(fava: Fava, author: PublicKey) {
let profile = fava.profile(author).start().live();
let name = profile.snapshot().as_ref().as_ref().and_then(|profile| profile.name_to_show());
# }
```

## Swift

With the `uniffi` feature `fava.profile(_:)` returns the key's profile as a live object whose
snapshot is a `Profile` or `nil` until a kind 0 is known; `Profile` has the readers `nameToShow()`,
`name()`, `displayName()`, `about()`, `picture()`, `banner()`, `website()`, `nip05()` and
`lud16()`. An app draws `profile?.nameToShow() ?? <its placeholder>`. Use `Profile().setName("Pablo").setPicture("https://example.com/me.png").draft()` to get a new profile draft for `fava.publish(.builder(draft)).start()`. The profile read is exposed through `swift/FavaProfile.swift`. `swift/` also makes the live object an `Observed` source, which `@Live` holds per
view. See [Swift bindings](../../docs/specs/swift-bindings.md).
