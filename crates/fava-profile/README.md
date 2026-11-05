# fava-profile

Reads and edits a kind 0 profile. `Profile` is an event draft whose content is the profile's JSON
object, with a reader and a setter for each field NIP-01, NIP-24, NIP-05 and NIP-57 name:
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

`Profile` implements `Draft`, so every event-builder setter (`created_at`, `tag`, and the rest)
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

The content JSON is the only copy of the profile. Readers parse it on each call; each setter
rewrites its own key at once and keeps every other key, including ones this crate has no name for
(key order may change). Content that is not a JSON object reads as no field, and the first setter
replaces it with an object. A value of the wrong JSON type reads as `None` from a typed reader;
`get` returns it as it is. `set(key, Value::Null)` writes `null`; there is no removal.

```rust
# use fava_profile::Profile;
let profile = Profile::new().set("pronouns", "they/them");
assert_eq!(profile.get("pronouns"), Some("they/them".into()));
```

## Publish

Hand the finished profile to `fava`. On `master` today `Fava::publish` takes a signed event, so the
profile is signed first:

```text
let event = fava.sign(profile).await?;
fava.publish(Arc::new(event)).start()?;
```

Replacing a profile someone edited elsewhere in the meantime is a publication concern
([fava-publications](../fava-publications/README.md)); `Profile` only builds the next event.
