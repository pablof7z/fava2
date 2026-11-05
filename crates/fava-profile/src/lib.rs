//! NIP-01 kind 0 profiles: reading and editing.
#![doc = include_str!("../README.md")]

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{Event, KIND_METADATA};
use serde_json::{Map, Value};

/// A kind 0 profile being edited: an [`EventBuilder`] whose content is the profile's JSON object.
///
/// The content is the only copy of the profile. Readers parse it on each call and each setter
/// rewrites only its own key at once, so keys this crate has no name for are kept (key order may
/// change). Content that is not a JSON object reads as no field at all, and the first setter
/// replaces it with an object. A value of the wrong JSON type reads as `None` through the typed
/// readers; [`Profile::get`] returns it as it is.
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

/// The one way out of a profile: the event draft, to finalize or to publish.
impl From<Profile> for EventBuilder {
    fn from(profile: Profile) -> Self {
        profile.0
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

    /// The value of `key` in the profile's JSON object, whatever its type, or `None` if the
    /// content is not an object or has no such key.
    pub fn get(&self, key: &str) -> Option<Value> {
        match serde_json::from_str::<Value>(self.0.content()).ok()? {
            Value::Object(mut fields) => fields.remove(key),
            _ => None,
        }
    }

    /// Sets `key` and keeps every other key. `Value::Null` writes `null`; there is no removal.
    /// Content that is not a JSON object is replaced by an object holding only this key.
    pub fn set(self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        let mut fields = match serde_json::from_str::<Value>(self.0.content()) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        fields.insert(key.into(), value.into());
        Self(self.0.set_content(Value::Object(fields).to_string()))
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
        let value = if value.contains('@') { value } else { format!("_@{value}") };
        self.set("nip05", value)
    }
}

#[cfg(test)]
mod tests {
    use fava_primitives::{KIND_TEXT_NOTE, PublicKey, Tag, Timestamp};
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
        let event = EventBuilder::from(Profile::new()).finalize(author()).unwrap();
        assert_eq!(event.kind, KIND_METADATA);
        assert_eq!(event.content, "{}");
        assert_eq!(Profile::default().name(), None);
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
        let event = event_with(KIND_TEXT_NOTE, r#"{"name":"old","custom":{"a":1},"lud06":"x"}"#);
        let profile = Profile::from(&event).set_name("new");
        let draft = EventBuilder::from(profile.clone());
        assert_eq!(draft.tags(), event.tags.iter().cloned().collect::<Vec<_>>());
        assert_eq!(draft.finalize(author()).unwrap().kind, KIND_METADATA);
        assert_eq!(content(profile), json!({"name": "new", "custom": {"a": 1}, "lud06": "x"}));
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
        let profile = Profile::new().set("pronouns", "they/them").set("age", 3).set("name", Value::Null);
        assert_eq!(profile.get("pronouns"), Some(json!("they/them")));
        assert_eq!(profile.get("missing"), None);
        assert_eq!(content(profile), json!({"pronouns": "they/them", "age": 3, "name": null}));
    }

    #[test]
    fn nip05_completes_a_bare_domain_only() {
        assert_eq!(Profile::new().set_nip05("f7z.io").nip05().as_deref(), Some("_@f7z.io"));
        assert_eq!(Profile::new().set_nip05("pablo@f7z.io").nip05().as_deref(), Some("pablo@f7z.io"));
    }

    #[test]
    fn event_builder_setters_pass_through() {
        let profile = Profile::new().created_at(Timestamp::from_secs(7));
        let event = EventBuilder::from(profile).finalize(author()).unwrap();
        assert_eq!(event.created_at, Timestamp::from_secs(7));
    }
}
