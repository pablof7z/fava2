//! NIP-01 kind 0 profiles: reading and editing.
#![doc = include_str!("../README.md")]

use std::sync::Arc;

use fava::{Backfill, Fava, Filter, Subscription};
use fava_event_builder::{Draft, EventBuilder};
use fava_live::Live;
use fava_primitives::{Event, KIND_METADATA, PublicKey, RelayUrl, Tag};
use fava_relay::ReqState;
use serde_json::{Map, Value};

#[cfg(test)]
mod live_tests;
#[cfg(feature = "uniffi")]
mod uniffi;

/// Profiles on [`Fava`]: `use fava_profile::FavaProfile;` and call `fava.profile(key)`.
pub trait FavaProfile {
    /// The newest kind 0 of `key` as a live profile, `None` until one is known.
    ///
    /// Rendering a name starts the load: this subscribes to `key`'s kind 0 under the routing of
    /// `self`, so the routers decide where it is asked (with the outbox router installed, the
    /// indexers and, once known, the author's own relays). The events already cached are read
    /// before this returns. The subscription lasts as long as the returned value or a view derived
    /// from it is held and ends when the last is dropped. Several calls for one key group into one
    /// request by the same rule as any subscription. Requires a Tokio runtime.
    ///
    /// ```no_run
    /// # use fava::Fava;
    /// # use fava_primitives::PublicKey;
    /// use fava_profile::FavaProfile;
    /// # fn demo(fava: Fava, author: PublicKey) {
    /// let profile = fava.profile(author);
    /// let name = profile.snapshot().as_ref().as_ref().and_then(|profile| profile.name_to_show());
    /// # }
    /// ```
    fn profile(&self, key: PublicKey) -> Live<Option<Profile>>;
}

impl FavaProfile for Fava {
    fn profile(&self, key: PublicKey) -> Live<Option<Profile>> {
        let (profile, subscription) = read_profile(self, key, false);
        profile.keep_alive(Arc::new(subscription))
    }
}

/// A profile read could not establish a base for editing.
#[derive(Debug)]
pub enum ProfileReadError {
    NoRelays,
    Relay { url: RelayUrl, message: String },
    Closed,
}

impl std::fmt::Display for ProfileReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoRelays => formatter.write_str("No relay is available to read your profile."),
            Self::Relay { url, message } => write!(
                formatter,
                "Could not read your profile from {url}: {message}"
            ),
            Self::Closed => {
                formatter.write_str("The profile read ended before receiving a result.")
            }
        }
    }
}

impl std::error::Error for ProfileReadError {}

/// Gets the best known profile for editing, or a fresh draft once a finished route's initial
/// reads have all answered without an event. Never treats pending routing as an empty profile.
/// As with other profile drafts, author and signing fields remain unset.
pub async fn profile_for_edit(fava: &Fava, key: PublicKey) -> Result<Profile, ProfileReadError> {
    let (profile, subscription) = read_profile(fava, key, true);
    let failures = subscription
        .requests()
        .map(|requests| {
            requests
                .iter()
                .map(|request| {
                    let url = request.relay.url().clone();
                    request.progress.zip(&request.relay.connect_error()).map(
                        move |(progress, error)| {
                            let message = match &progress.state {
                                ReqState::Closed(message) => message.clone(),
                                _ => error.as_ref().as_ref()?.to_string(),
                            };
                            Some((url.clone(), message))
                        },
                    )
                })
                .collect::<Vec<_>>()
        })
        .all();
    // Sample the profile after backfill. The EOSE hook is delivered after prior observations,
    // so an event that completes the read cannot be hidden by an earlier empty snapshot.
    let result = subscription.backfill().zip(&failures).zip(&profile);
    let mut changes = result.changes();
    loop {
        let snapshot = result.snapshot();
        let ((backfill, failures), profile) = (&*snapshot.0, &*snapshot.1);
        if let Some(profile) = profile {
            return Ok(profile.clone());
        }
        match **backfill {
            Backfill::NoRelays => return Err(ProfileReadError::NoRelays),
            Backfill::Complete => return Ok(Profile::new()),
            Backfill::Pending => {}
        }
        if let Some((url, message)) = failures
            .iter()
            .find_map(|failure| failure.as_ref().as_ref())
        {
            return Err(ProfileReadError::Relay {
                url: url.clone(),
                message: message.clone(),
            });
        }
        changes
            .changed()
            .await
            .map_err(|_| ProfileReadError::Closed)?;
    }
}

fn read_profile(
    fava: &Fava,
    key: PublicKey,
    finite: bool,
) -> (Live<Option<Profile>>, Subscription) {
    let newest = fava_live::Value::new(None::<Arc<Event>>);
    let read = fava
        .subscribe(Filter::new().kinds(KIND_METADATA).authors(key))
        .on_change({
            let newest = newest.clone();
            move |change| {
                let mut best = (*newest.snapshot()).clone();
                for id in change.removed {
                    if best.as_ref().is_some_and(|event| event.id == id) {
                        best = None;
                    }
                }
                for event in change.added_or_updated {
                    let newer = best.as_ref().is_none_or(|held| {
                        (event.created_at, event.id) > (held.created_at, held.id)
                    });
                    if newer {
                        best = Some(event);
                    }
                }
                let _ = newest.set(best);
            }
        });
    let subscription = if finite { read.close_on_eose() } else { read }.start();
    let profile = newest
        .live()
        .map(|event| event.as_deref().map(Profile::from));
    (profile, subscription)
}

/// A kind 0 profile being edited: an [`EventBuilder`] whose content is the profile's JSON object.
///
/// The profile is held in two encodings, the content's JSON object and one tag per field
/// (`["name", "Pablo"]`, `["bot", "true"]`), as NIP-24 PR 1770 proposes. Readers parse on each
/// call and read the first tag of that name before the content; each setter rewrites only its own
/// key in both at once, so keys this crate has no name for are kept (key order may change).
/// Leaving the profile (`EventBuilder::from`) syncs the two. Content that is not a JSON object
/// reads as no field at all, and the first setter replaces it with an object. A value of the
/// wrong JSON type reads as `None` through the typed readers; [`Profile::get`] returns a content
/// value as it is and a tag value as a string.
///
/// A fresh profile is [`Profile::new`]; an existing one is edited from `Profile::from(&event)`.
/// Event-builder setters such as `created_at` work through [`Draft`]. Finish it with
/// `EventBuilder::from(profile)`, or hand it to anything that takes `impl Into<EventBuilder>`.
///
/// # Examples
///
/// ```
/// use fava_event_builder::EventBuilder;
/// use fava_profile::Profile;
/// use fava_test_support::TestAccount;
///
/// let me = TestAccount::new("me").public_key();
/// let profile = Profile::new().set_name("Pablo").set_picture("https://example.com/me.png");
/// let event = EventBuilder::from(profile).finalize(me).unwrap();
///
/// let edited = Profile::from(&event).set_about("my new bio");
/// assert_eq!(edited.name().as_deref(), Some("Pablo"));
/// assert_eq!(edited.about().as_deref(), Some("my new bio"));
/// ```
#[derive(Clone, Debug)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct Profile(EventBuilder);

impl Default for Profile {
    fn default() -> Self {
        Self::new()
    }
}

impl Draft for Profile {
    fn draft(&mut self) -> &mut EventBuilder {
        &mut self.0
    }

    fn draft_ref(&self) -> &EventBuilder {
        &self.0
    }
}

/// The profile to edit from an existing event: its content and tags, the kind forced to 0, with
/// the author, creation time, id and signature unset.
impl From<&Event> for Profile {
    fn from(event: &Event) -> Self {
        Self(EventBuilder::from(event).kind(KIND_METADATA))
    }
}

impl From<Event> for Profile {
    fn from(event: Event) -> Self {
        Self::from(&event)
    }
}

/// The one way out of a profile: the event draft, to finalize or to publish. Content and tags
/// are synced first, so the event carries every field in both encodings.
impl From<Profile> for EventBuilder {
    fn from(profile: Profile) -> Self {
        profile.synced().0
    }
}

/// The fields the NIPs name; the exit copies these from the tags into the content.
const NAMED_KEYS: [&str; 8] = [
    "name",
    "display_name",
    "about",
    "picture",
    "banner",
    "website",
    "nip05",
    "lud16",
];

/// The tag text of a value: a string as it is, anything else as JSON text. `null` has none.
fn tag_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

macro_rules! fields {
    ($($key:literal: $reader:ident, $setter:ident;)*) => {
        impl Profile {
            $(
                #[doc = concat!("The `", $key, "` field as text, or `None` if it is absent or not text.")]
                pub fn $reader(&self) -> Option<String> {
                    match self.get($key)? {
                        Value::String(text) => Some(text),
                        _ => None,
                    }
                }

                #[doc = concat!("Sets the `", $key, "` field.")]
                pub fn $setter(self, value: impl Into<String>) -> Self {
                    self.set($key, value.into())
                }
            )*
        }
    };
}

fields! {
    "name": name, set_name;
    "display_name": display_name, set_display_name;
    "about": about, set_about;
    "picture": picture, set_picture;
    "banner": banner, set_banner;
    "website": website, set_website;
    "lud16": lud16, set_lud16;
}

impl Profile {
    /// An empty kind 0 profile: content `{}`, no author.
    pub fn new() -> Self {
        Self(EventBuilder::new().kind(KIND_METADATA).set_content("{}"))
    }

    /// The value of `key`: the text of the first tag named `key` as a `Value::String`, else the
    /// value in the content's JSON object, whatever its type. `None` if neither has it. Tags win
    /// ([NIP-24 PR 1770](https://github.com/nostr-protocol/nips/pull/1770)).
    pub fn get(&self, key: &str) -> Option<Value> {
        if let Some(text) = self.first_tag_text(key) {
            return Some(Value::String(text.to_owned()));
        }
        match serde_json::from_str::<Value>(self.0.content()).ok()? {
            Value::Object(mut fields) => fields.remove(key),
            _ => None,
        }
    }

    /// Sets `key` in the content and in the tags, and keeps every other key. The content gets the
    /// value; every tag named `key` is replaced by one `[key, text]`, the text being a string as
    /// it is and any other value as its JSON text (`true` is `"true"`). `Value::Null` writes
    /// `null` in the content and no tag; there is no removal. Content that is not a JSON object
    /// is replaced by an object holding only this key.
    pub fn set(self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        let key = key.into();
        let value = value.into();
        let mut fields = match serde_json::from_str::<Value>(self.0.content()) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        let text = tag_text(&value);
        fields.insert(key.clone(), value);
        let mut profile = Self(self.0.set_content(Value::Object(fields).to_string()));
        profile = profile.retain_tags(|tag| tag.kind() != key);
        match text {
            Some(text) => profile.tag(Tag::custom(key, [text])),
            None => profile,
        }
    }

    /// The first value of the first tag named `key`.
    fn first_tag_text(&self, key: &str) -> Option<&str> {
        self.tags().iter().find(|tag| tag.kind() == key)?.content()
    }

    /// Makes content and tags carry the same fields, for the exit. Each content key whose first
    /// tag is missing or differs, and each named key present only in the tags, goes through
    /// `set` with the value `get` returns, so tags win as they do when reading. Keys where the
    /// two already agree are untouched.
    fn synced(self) -> Self {
        let content = match serde_json::from_str::<Value>(self.0.content()) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        let mut profile = self;
        for (key, value) in &content {
            if profile.first_tag_text(key) != tag_text(value).as_deref() {
                let winner = profile.get(key).unwrap_or(Value::Null);
                profile = profile.set(key.clone(), winner);
            }
        }
        for key in NAMED_KEYS {
            if !content.contains_key(key) && profile.first_tag_text(key).is_some() {
                let winner = profile.get(key).unwrap_or(Value::Null);
                profile = profile.set(key, winner);
            }
        }
        profile
    }

    /// The name an app draws for this profile: `display_name`, else `name` (NIP-24), skipping a
    /// value that is empty or only whitespace. `None` when neither has text, so the app draws its
    /// own placeholder (a shortened npub, say, which is the app's to choose). It reads the content
    /// once.
    ///
    /// ```
    /// use fava_profile::Profile;
    ///
    /// let profile = Profile::new().set_display_name("").set_name("pablo");
    /// assert_eq!(profile.name_to_show().as_deref(), Some("pablo"));
    /// assert_eq!(Profile::new().name_to_show(), None);
    /// ```
    pub fn name_to_show(&self) -> Option<String> {
        let fields = match serde_json::from_str::<Value>(self.0.content()) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        ["display_name", "name"].into_iter().find_map(|key| {
            let text = match self.first_tag_text(key) {
                Some(text) => text.to_owned(),
                None => match fields.get(key)? {
                    Value::String(text) => text.clone(),
                    _ => return None,
                },
            };
            (!text.trim().is_empty()).then_some(text)
        })
    }

    /// The `nip05` field as stored text, or `None` if it is absent or not text.
    pub fn nip05(&self) -> Option<String> {
        match self.get("nip05")? {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    /// Sets the `nip05` field. A bare domain, `f7z.io`, is stored as `_@f7z.io`; text with an
    /// `@` is stored as given.
    pub fn set_nip05(self, value: impl Into<String>) -> Self {
        let value = value.into();
        let value = if value.contains('@') {
            value
        } else {
            format!("_@{value}")
        };
        self.set("nip05", value)
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use fava_primitives::{KIND_TEXT_NOTE, PublicKey, Timestamp};
    use fava_test_support::TestAccount;
    use serde_json::json;

    use super::*;

    fn author() -> PublicKey {
        TestAccount::new("author").public_key()
    }

    fn event_with(kind: u16, content: &str) -> Event {
        EventBuilder::new()
            .kind(kind)
            .set_content(content)
            .tag(Tag::identifier("keep"))
            .finalize(author())
            .unwrap()
    }

    fn content(profile: Profile) -> Value {
        let event = EventBuilder::from(profile).finalize(author()).unwrap();
        serde_json::from_str(&event.content).unwrap()
    }

    #[test]
    fn new_is_an_empty_kind_0_object() {
        let event = EventBuilder::from(Profile::new())
            .finalize(author())
            .unwrap();
        assert_eq!(event.kind, KIND_METADATA);
        assert_eq!(event.content, "{}");
        assert_eq!(Profile::default().name(), None);
    }

    #[test]
    fn the_name_to_show_is_the_display_name_then_the_name_and_skips_blanks() {
        let both = Profile::new().set_name("pablo").set_display_name("Pablo F");
        assert_eq!(both.name_to_show().as_deref(), Some("Pablo F"));
        let blank_display = Profile::new().set_name("pablo").set_display_name("  ");
        assert_eq!(blank_display.name_to_show().as_deref(), Some("pablo"));
        let only_name = Profile::new().set_name("pablo");
        assert_eq!(only_name.name_to_show().as_deref(), Some("pablo"));
        assert_eq!(Profile::new().set_name("").name_to_show(), None);
        let wrong_type = Profile::from(event_with(KIND_METADATA, r#"{"name": 5}"#));
        assert_eq!(wrong_type.name_to_show(), None);
        let not_an_object = Profile::from(event_with(KIND_METADATA, "[]"));
        assert_eq!(not_an_object.name_to_show(), None);
    }

    #[test]
    fn setters_write_the_nip_keys_and_readers_read_them() {
        let profile = Profile::new()
            .set_name("Pablo")
            .set_display_name("Pablo F")
            .set_about("bio")
            .set_picture("p")
            .set_banner("b")
            .set_website("w")
            .set_lud16("pablo@f7z.io");
        assert_eq!(
            content(profile.clone()),
            json!({"name": "Pablo", "display_name": "Pablo F", "about": "bio", "picture": "p",
                   "banner": "b", "website": "w", "lud16": "pablo@f7z.io"})
        );
        assert_eq!(profile.name().as_deref(), Some("Pablo"));
        assert_eq!(profile.display_name().as_deref(), Some("Pablo F"));
        assert_eq!(profile.about().as_deref(), Some("bio"));
        assert_eq!(profile.picture().as_deref(), Some("p"));
        assert_eq!(profile.banner().as_deref(), Some("b"));
        assert_eq!(profile.website().as_deref(), Some("w"));
        assert_eq!(profile.lud16().as_deref(), Some("pablo@f7z.io"));
        assert_eq!(profile.nip05(), None);
    }

    #[test]
    fn editing_keeps_unknown_keys_tags_and_forces_kind_0() {
        let event = event_with(
            KIND_TEXT_NOTE,
            r#"{"name":"old","custom":{"a":1},"lud06":"x"}"#,
        );
        let profile = Profile::from(&event).set_name("new");
        let draft = EventBuilder::from(profile.clone());
        assert!(draft.tags().contains(&Tag::identifier("keep")));
        assert_eq!(draft.finalize(author()).unwrap().kind, KIND_METADATA);
        assert_eq!(
            content(profile),
            json!({"name": "new", "custom": {"a": 1}, "lud06": "x"})
        );
        assert_eq!(Profile::from(event).name().as_deref(), Some("old"));
    }

    #[test]
    fn non_object_content_reads_as_none_and_the_first_setter_replaces_it() {
        for text in ["", "not json", "[1,2]", "\"name\"", "null"] {
            let profile = Profile::from(&event_with(0, text));
            assert_eq!(profile.name(), None);
            assert_eq!(profile.get("name"), None);
            assert_eq!(content(profile.set_name("x")), json!({"name": "x"}));
        }
    }

    #[test]
    fn a_wrong_typed_value_reads_none_from_the_typed_reader_and_as_is_from_get() {
        let profile = Profile::from(&event_with(0, r#"{"name":5,"about":null}"#));
        assert_eq!(profile.name(), None);
        assert_eq!(profile.get("name"), Some(json!(5)));
        assert_eq!(profile.about(), None);
        assert_eq!(profile.get("about"), Some(Value::Null));
    }

    #[test]
    fn generic_get_and_set_work_on_any_key_and_null_is_written() {
        let profile = Profile::new()
            .set("pronouns", "they/them")
            .set("age", 3)
            .set("name", Value::Null);
        assert_eq!(profile.get("pronouns"), Some(json!("they/them")));
        assert_eq!(profile.get("missing"), None);
        assert_eq!(
            content(profile),
            json!({"pronouns": "they/them", "age": 3, "name": null})
        );
    }

    fn tags(profile: Profile) -> Vec<Vec<String>> {
        let event = EventBuilder::from(profile).finalize(author()).unwrap();
        event
            .tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect()
    }

    fn row(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn set_writes_content_and_one_tag_replacing_older_ones() {
        let profile = Profile::new()
            .tag(Tag::custom("name", ["a"]))
            .tag(Tag::custom("name", ["b"]))
            .set_name("Pablo")
            .set("bot", true)
            .set("age", 3)
            .set("gone", Value::Null);
        assert_eq!(
            tags(profile.clone()),
            [
                row(&["name", "Pablo"]),
                row(&["bot", "true"]),
                row(&["age", "3"])
            ]
        );
        assert_eq!(
            content(profile),
            json!({"name": "Pablo", "bot": true, "age": 3, "gone": null})
        );
    }

    #[test]
    fn set_null_drops_the_tag() {
        let profile = Profile::new().set_name("Pablo").set("name", Value::Null);
        assert!(tags(profile.clone()).is_empty());
        assert_eq!(content(profile), json!({"name": null}));
    }

    #[test]
    fn get_prefers_the_first_tag_and_returns_it_as_a_string() {
        let event = EventBuilder::new()
            .kind(0)
            .set_content(r#"{"name":"content","bot":false,"age":3}"#)
            .tag(Tag::custom("name", ["first", "x"]))
            .tag(Tag::custom("name", ["second"]))
            .tag(Tag::custom("bot", ["true"]))
            .finalize(author())
            .unwrap();
        let profile = Profile::from(&event);
        assert_eq!(profile.name().as_deref(), Some("first"));
        assert_eq!(profile.get("bot"), Some(json!("true")));
        assert_eq!(profile.get("age"), Some(json!(3)));
    }

    #[test]
    fn the_exit_syncs_tags_into_content_and_content_into_tags() {
        let event = EventBuilder::new()
            .kind(0)
            .set_content(r#"{"name":"old","about":"bio","custom":{"a":1}}"#)
            .tag(Tag::custom("name", ["new"]))
            .tag(Tag::custom("name", ["extra"]))
            .tag(Tag::custom("picture", ["p"]))
            .tag(Tag::custom("unnamed", ["u"]))
            .finalize(author())
            .unwrap();
        let profile = Profile::from(&event);
        let synced = tags(profile.clone());
        assert!(synced.contains(&row(&["name", "new"])));
        assert!(!synced.contains(&row(&["name", "extra"])));
        assert!(synced.contains(&row(&["about", "bio"])));
        assert!(synced.contains(&row(&["picture", "p"])));
        assert!(synced.contains(&row(&["custom", r#"{"a":1}"#])));
        assert!(synced.contains(&row(&["unnamed", "u"])));
        assert_eq!(
            content(profile),
            json!({"name": "new", "about": "bio", "custom": {"a": 1}, "picture": "p"})
        );
    }

    #[test]
    fn keys_already_in_agreement_are_left_alone() {
        let event = EventBuilder::new()
            .kind(0)
            .set_content(r#"{"name":"same"}"#)
            .tag(Tag::custom("name", ["same"]))
            .tag(Tag::custom("name", ["extra"]))
            .finalize(author())
            .unwrap();
        assert_eq!(
            tags(Profile::from(&event)),
            [row(&["name", "same"]), row(&["name", "extra"])]
        );
    }

    #[test]
    fn nip05_completes_a_bare_domain_only() {
        assert_eq!(
            Profile::new().set_nip05("f7z.io").nip05().as_deref(),
            Some("_@f7z.io")
        );
        assert_eq!(
            Profile::new().set_nip05("pablo@f7z.io").nip05().as_deref(),
            Some("pablo@f7z.io")
        );
    }

    #[test]
    fn event_builder_setters_pass_through() {
        let profile = Profile::new().created_at(Timestamp::from_secs(7));
        let event = EventBuilder::from(profile).finalize(author()).unwrap();
        assert_eq!(event.created_at, Timestamp::from_secs(7));
    }
}
