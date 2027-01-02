//! A DSL and JSON drafts for constructing Nostr events.
#![doc = include_str!("../README.md")]

use std::fmt;

use fava_nip19::Nip19;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_COMMENT, KIND_GENERIC_REPOST, KIND_REPOST,
    KIND_TEXT_NOTE, PublicKey, Signature, SingleLetterTag, Tag, Tags, Timestamp, compute_id,
};
use serde::Serialize;

#[cfg(feature = "uniffi")]
mod uniffi;

/// Content text with mentions written in, as `nostr:` URIs (NIP-21, NIP-27).
///
/// The template is a string literal whose `{}` placeholders take one [`Mention`] each, a
/// `PublicKey` or an `&Event`, in order; `{{` and `}}` are literal braces. The result is a
/// [`Content`] for [`EventBuilder::set_content`] (or [`EventBuilderExt::set_content`]), or the [`fava_nip19::Error`] of an encoding that
/// failed. The tags follow the order of the arguments, not the order of the placeholders in the
/// text, so with explicit indices (`"{1} then {0}"`) the text and the tags can differ in order.
///
/// ```
/// # use fava_event_builder::{EventBuilder, content};
/// # use fava_primitives::PublicKey;
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// # let alice = PublicKey::from_byte_array([1; 32]);
/// let draft = EventBuilder::new().kind(1).set_content(content!("hello {}", alice)?);
/// # Ok(())
/// # }
/// ```
///
/// Placeholders are positional (`{}` or `{0}`); a named capture is rejected at compile time:
///
/// ```compile_fail
/// # use fava_event_builder::content;
/// # let alice = fava_primitives::PublicKey::from_byte_array([1; 32]);
/// let text = content!("hello {alice}");
/// ```
#[macro_export]
macro_rules! content {
    ($template:literal $(, $mention:expr)* $(,)?) => {{
        let mut content = $crate::Content::from("");
        'content: {
            let text = ::std::format!(::core::concat!($template), $(
                match content.__mention($crate::Mention::from($mention)) {
                    ::core::result::Result::Ok(uri) => uri,
                    ::core::result::Result::Err(error) => {
                        break 'content ::core::result::Result::Err(error)
                    }
                }
            ),*);
            content.__finish(text)
        }
    }};
}

/// The value [`EventBuilder::set_content`] sets: text, and the tags its [`content!`] mentions add, or an
/// [`Encrypted`] value waiting for [`EventBuilder::encrypt`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    text: String,
    tags: Vec<Tag>,
    pending: Option<Encrypted>,
}

/// One fragment of a draft composed at runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
pub enum ContentPart {
    /// Literal text, including any desired spacing.
    Text(String),
    /// A public-key reference and its recipient tag.
    Mention(PublicKey),
}

impl<T: Into<String>> From<T> for Content {
    fn from(text: T) -> Self {
        Self {
            text: text.into(),
            tags: Vec::new(),
            pending: None,
        }
    }
}

/// Content still to be encrypted: plaintext and who reads it. Set it with [`EventBuilder::set_content`];
/// [`EventBuilder::finalize`] refuses with [`BuildError::Unencrypted`] until [`EventBuilder::encrypt`]
/// replaces it with NIP-44 ciphertext.
///
/// ```
/// # use fava_event_builder::{BuildError, Encrypted, EventBuilder};
/// # let me = fava_primitives::PublicKey::from_byte_array([1; 32]);
/// let draft = EventBuilder::new().kind(30078).set_content(Encrypted::to_self("secret"));
/// assert_eq!(draft.finalize(me).unwrap_err(), BuildError::Unencrypted);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encrypted {
    peer: Option<PublicKey>,
    plaintext: String,
}

impl Encrypted {
    /// Plaintext only the encrypting key reads: encrypted to the encryptor's own key.
    ///
    /// # Arguments
    ///
    /// * `plaintext` - the text to encrypt
    pub fn to_self(plaintext: impl Into<String>) -> Self {
        Self {
            peer: None,
            plaintext: plaintext.into(),
        }
    }

    /// Plaintext for `peer`: encrypted between the encryptor's key and `peer`'s.
    ///
    /// # Arguments
    ///
    /// * `peer` - the other party
    /// * `plaintext` - the text to encrypt
    pub fn to(peer: PublicKey, plaintext: impl Into<String>) -> Self {
        Self {
            peer: Some(peer),
            plaintext: plaintext.into(),
        }
    }
}

impl From<Encrypted> for Content {
    fn from(encrypted: Encrypted) -> Self {
        Self {
            text: String::new(),
            tags: Vec::new(),
            pending: Some(encrypted),
        }
    }
}

/// What [`EventBuilder::encrypt`] (and [`EventBuilderExt::encrypt`]) encrypts with: `fava::Fava` (its logged-in signer) or a signer.
pub trait Encryptor: Sync {
    /// Why encrypting failed.
    type Error;

    /// The key the encryptor encrypted from, and the NIP-44 ciphertext of `plaintext` from that
    /// key to `peer`.
    ///
    /// # Arguments
    ///
    /// * `peer` - the other party, `None` for the encryptor's own key
    /// * `plaintext` - the text to encrypt
    fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> impl std::future::Future<Output = Result<(PublicKey, String), Self::Error>> + Send;
}

impl<E: Encryptor + ?Sized + Send> Encryptor for std::sync::Arc<E> {
    type Error = E::Error;

    fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> impl std::future::Future<Output = Result<(PublicKey, String), Self::Error>> + Send {
        (**self).encrypt(peer, plaintext)
    }
}

impl Content {
    /// Composes literal text and public-key mentions in order. A mention writes a `nostr:npub…`
    /// URI and contributes its `p` tag when the content is set on a draft.
    pub fn from_parts(
        parts: impl IntoIterator<Item = ContentPart>,
    ) -> Result<Self, fava_nip19::Error> {
        let mut content = Self::from("");
        for part in parts {
            match part {
                ContentPart::Text(text) => content.text.push_str(&text),
                ContentPart::Mention(key) => {
                    let uri = content.reference(Nip19::Npub(key), [Tag::public_key(key)])?;
                    content.text.push_str(&uri);
                }
            }
        }
        Ok(content)
    }

    /// Writes one mention for [`content!`] and keeps the tags it needs.
    #[doc(hidden)]
    pub fn __mention(&mut self, mention: Mention<'_>) -> Result<String, fava_nip19::Error> {
        let (value, tags) = match mention.0 {
            Target::PublicKey(public_key) => (
                Nip19::Nprofile {
                    public_key,
                    relays: Vec::new(),
                },
                vec![Tag::public_key(public_key)],
            ),
            Target::Event(event) => match event.coordinate() {
                Some(coordinate) => (
                    Nip19::Naddr {
                        identifier: coordinate.identifier.clone(),
                        public_key: event.pubkey,
                        kind: u32::from(event.kind),
                        relays: Vec::new(),
                    },
                    vec![
                        Tag::custom("q", [coordinate.to_string()]),
                        Tag::public_key(event.pubkey),
                    ],
                ),
                None => (
                    Nip19::Nevent {
                        id: event.id,
                        relays: Vec::new(),
                        author: Some(event.pubkey),
                        kind: Some(u32::from(event.kind)),
                    },
                    vec![
                        Tag::custom(
                            "q",
                            [event.id.to_hex(), String::new(), event.pubkey.to_hex()],
                        ),
                        Tag::public_key(event.pubkey),
                    ],
                ),
            },
        };
        self.reference(value, tags)
    }

    fn reference(
        &mut self,
        value: Nip19,
        tags: impl IntoIterator<Item = Tag>,
    ) -> Result<String, fava_nip19::Error> {
        let uri = format!("nostr:{}", fava_nip19::encode(&value)?);
        self.tags.extend(tags);
        Ok(uri)
    }

    /// Sets the text of the finished template for [`content!`].
    #[doc(hidden)]
    pub fn __finish(mut self, text: String) -> Result<Self, fava_nip19::Error> {
        self.text = text;
        Ok(self)
    }
}

/// What [`content!`] can mention: a `PublicKey`, or an `&Event`.
#[derive(Clone, Copy, Debug)]
pub struct Mention<'a>(Target<'a>);

#[derive(Clone, Copy, Debug)]
enum Target<'a> {
    PublicKey(PublicKey),
    Event(&'a Event),
}

impl From<PublicKey> for Mention<'_> {
    fn from(public_key: PublicKey) -> Self {
        Self(Target::PublicKey(public_key))
    }
}

impl<'a> From<&'a Event> for Mention<'a> {
    fn from(event: &'a Event) -> Self {
        Self(Target::Event(event))
    }
}

/// Editable event fields, completed for an author by [`Self::finalize`].
///
/// Every field of an [`Event`] can be set; `finalize` fills only the ones left unset. A draft
/// serializes in the event's field order, `{ id, pubkey, created_at, kind, tags, content, sig }`,
/// with every unset field `null`. Serialization is output only: JSON input goes through
/// [`TryFrom<serde_json::Value>`](#impl-TryFrom%3CValue%3E-for-EventBuilder).
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct EventBuilder {
    id: Option<EventId>,
    pubkey: Option<PublicKey>,
    created_at: Option<Timestamp>,
    kind: Option<u16>,
    tags: Vec<Tag>,
    content: String,
    sig: Option<Signature>,
    /// Content waiting for [`EventBuilder::encrypt`]; `content` is empty meanwhile.
    #[serde(skip)]
    pending: Option<Encrypted>,
    /// Why an edit cannot be applied; set by [`EventBuilder::refuse`], and finalization fails with it.
    #[serde(skip)]
    refused: Option<&'static str>,
    /// Monotonic counter incremented whenever [`EventBuilderExt::set_content`] replaces content.
    #[serde(skip)]
    content_revision: u64,
}

/// A draft from a JSON object the caller has already constructed. Recognized fields are the
/// event's: `id`, `pubkey`, `created_at`, `kind`, `tags`, `content` and `sig`; `null` leaves a
/// field unset, other fields are ignored, and a value of the wrong type is the error.
impl TryFrom<serde_json::Value> for EventBuilder {
    type Error = serde_json::Error;

    fn try_from(object: serde_json::Value) -> Result<Self, Self::Error> {
        let object: serde_json::Map<String, serde_json::Value> = serde_json::from_value(object)?;
        let mut builder = Self::new();
        for (field, value) in object {
            match field.as_str() {
                "id" => builder.id = serde_json::from_value(value)?,
                "pubkey" => builder.pubkey = serde_json::from_value(value)?,
                "created_at" => builder.created_at = serde_json::from_value(value)?,
                "kind" => builder.kind = serde_json::from_value(value)?,
                "tags" => builder.tags = serde_json::from_value(value)?,
                "content" => builder.content = serde_json::from_value(value)?,
                "sig" => builder.sig = serde_json::from_value(value)?,
                _ => {}
            }
        }
        Ok(builder)
    }
}

/// A draft of a new event from an existing one: its kind, tags and content, with the id, author,
/// creation time and signature unset, so finalizing makes a new event for its own author.
impl From<&Event> for EventBuilder {
    fn from(event: &Event) -> Self {
        Self {
            kind: Some(event.kind),
            tags: event.tags.iter().cloned().collect(),
            content: event.content.clone(),
            ..Self::default()
        }
    }
}

/// The same draft as [`From<&Event>`](#impl-From%3C%26Event%3E-for-EventBuilder), for an event
/// the caller is done with.
impl From<Event> for EventBuilder {
    fn from(event: Event) -> Self {
        Self::from(&event)
    }
}

/// What a publication starts from: an event builder, which publishing finalizes for the publishing
/// session's key, or an event, published as it is with its id and signature (signed or not).
///
/// An [`EventBuilderExt`] that converts into an [`EventBuilder`] is a builder: an `EventBuilder` or a type that
/// wraps one (a profile, say). An `Event` or an `Arc<Event>` is the event itself. An `&Event` is
/// neither, so it cannot be re-authored by mistake: a new event from it is
/// `EventBuilder::from(&event)`.
///
/// ```
/// # use std::sync::Arc;
/// # use fava_event_builder::{EventBuilder, Publishable};
/// # use fava_primitives::PublicKey;
/// # let me = PublicKey::from_byte_array([1; 32]);
/// let draft = EventBuilder::new().kind(1).set_content("hello");
/// let event = draft.finalize(me).unwrap();
/// assert!(matches!(Publishable::from(draft), Publishable::Builder(_)));
/// assert!(matches!(Publishable::from(EventBuilder::from(&event)), Publishable::Builder(_)));
/// assert!(matches!(Publishable::from(event.clone()), Publishable::Event(_)));
/// assert!(matches!(Publishable::from(Arc::new(event)), Publishable::Event(_)));
/// ```
///
/// ```compile_fail
/// # use fava_event_builder::{EventBuilder, Publishable};
/// # let event = EventBuilder::new().kind(1).finalize(fava_primitives::PublicKey::from_byte_array([1; 32])).unwrap();
/// let derived = Publishable::from(&event);
/// ```
#[derive(Clone, Debug)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
// Public Rust API and `uniffi::Enum` (`by_value!(EventBuilder)`) carry `EventBuilder` by value.
#[allow(clippy::large_enum_variant)]
pub enum Publishable {
    /// A draft, finalized when it is published.
    Builder(EventBuilder),
    /// An event, published as it is.
    Event(std::sync::Arc<Event>),
}

impl<T: EventBuilderExt + Into<EventBuilder>> From<T> for Publishable {
    fn from(builder: T) -> Self {
        Self::Builder(builder.into())
    }
}

impl From<Event> for Publishable {
    fn from(event: Event) -> Self {
        Self::Event(std::sync::Arc::new(event))
    }
}

impl From<std::sync::Arc<Event>> for Publishable {
    fn from(event: std::sync::Arc<Event>) -> Self {
        Self::Event(event)
    }
}

impl EventBuilder {
    /// Starts a draft with empty content, no tags, and every other field unset.
    pub fn new() -> Self {
        Self::default()
    }

    /// A reply to `parent`, tagged for its kind. A kind 1 parent gets a kind 1 note with NIP-10
    /// tags; any other parent gets a kind 1111 NIP-22 comment. Content and creation time stay unset
    /// and every setter still applies; a later [`Self::kind`] replaces the kind and keeps the tags.
    ///
    /// # Kind 1 parent: NIP-10
    ///
    /// The thread root comes from the parent's `e` tags that start with an event id: the row marked
    /// `root`, else the row marked `reply`, else the first row not marked `mention` (the deprecated
    /// positional scheme), else the parent is the root. A reply to the root has the single row
    /// `["e", <parent id>, "", "root", <parent author>]`; any other reply has `["e", <root id>,
    /// <root relay hint>, "root"]` (with the root author when the parent's row has one: the fifth
    /// value of a marked row, the fourth value of an unmarked row, when it is a public key) and
    /// `["e", <parent id>, "", "reply", <parent author>]`. The `p` tags are the parent's author, the
    /// root author when known, and every `p` tag of the parent whose value is a public key, with its
    /// relay hint, each only once. Ids and public keys are written in lowercase hex.
    ///
    /// # Any other parent: NIP-22
    ///
    /// The root scope comes first, in uppercase. A parent that is a comment with a readable `E`, `A`
    /// or `I` row passes on its readable root-scope rows in parent order, keeping one root identity
    /// family (the first readable `I`, or at most one `A` and at most one `E` — first readable
    /// family wins), at most one readable `K`, and deduplicated `P` rows: `E` needs an event id,
    /// `A` a coordinate and `P` a public key and are written in canonical form, `I` and `K` need a
    /// non-empty value. An `E` row keeps its id and hint and, when its fourth value is a public
    /// key, that author in canonical form; nothing after it is kept. The later values of the other
    /// rows are kept as written. Any other parent is the root: `["A", <coordinate>]` when it is
    /// replaceable or addressable, else `["E", <id>, "", <author>]`, then `["K", <parent kind>]`
    /// and `["P", <author>]`. The parent follows, in lowercase: `["a", <coordinate>]` when it is
    /// replaceable or addressable, `["e", <id>, "", <author>]`, `["k", <parent kind>]` and
    /// `["p", <author>]`. The parent's own `p` rows are not copied.
    pub fn reply(parent: &Event) -> Self {
        if parent.kind == KIND_TEXT_NOTE {
            Self::reply_to_note(parent)
        } else {
            Self::comment_on(parent)
        }
    }

    /// A NIP-18 repost of `target`: kind 6 ([`KIND_REPOST`]) for a kind 1 text note, or kind 16
    /// ([`KIND_GENERIC_REPOST`]) for any other kind.
    ///
    /// Tags `target` through [`Self::tag_event`] (`a` when replaceable or addressable, 4-cell `e`,
    /// and `p` for `target`'s author only — never copying thread tags or other `p` tags from
    /// `target`), appends `["k", "<target.kind>"]` when `target` is not kind 1, and sets `content`
    /// to the serialized JSON of `target` unless `target` is unsigned or carries a NIP-70
    /// protected tag (`["-"]`). Every setter still applies.
    pub fn repost(target: &Event) -> Self {
        let is_note = target.kind == KIND_TEXT_NOTE;
        let kind = if is_note {
            KIND_REPOST
        } else {
            KIND_GENERIC_REPOST
        };
        let mut draft = Self::new().kind(kind).tag_event(target);
        if !is_note {
            draft = draft.tag_unless_referenced(Tag::custom("k", [target.kind.to_string()]));
        }
        let is_protected = target.tags.iter().any(|row| row.kind() == "-");
        if target.sig.is_some() && !is_protected {
            let json = serde_json::to_string(target)
                .expect("serializing a valid Nostr event does not fail");
            draft = draft.set_content(json);
        }
        draft
    }

    /// The NIP-10 reply to a kind 1 `parent`.
    fn reply_to_note(parent: &Event) -> Self {
        let root = thread_root(parent);
        let mut draft = Self::new().kind(KIND_TEXT_NOTE);
        match &root {
            None => {
                draft = draft.tag_unless_referenced(marked_event(parent, "root"));
            }
            Some(ThreadTarget::Event {
                id, author, hint, ..
            }) => {
                let mut row = vec![
                    id.to_hex(),
                    hint.clone().unwrap_or_default(),
                    "root".to_owned(),
                ];
                row.extend(author.map(|author| author.to_hex()));
                draft = draft
                    .tag_unless_referenced(Tag::custom("e", row))
                    .tag_unless_referenced(marked_event(parent, "reply"));
            }
            Some(_) => unreachable!("kind 1 thread_root always yields ThreadTarget::Event"),
        }
        draft = draft.tag_pubkey(parent.pubkey);
        if let Some(author) = root.and_then(|root| root.author()) {
            draft = draft.tag_pubkey(author);
        }
        for row in parent.tags.iter().filter(|row| row.kind() == "p") {
            let Some(key) = row
                .content()
                .and_then(|value| PublicKey::from_hex(value).ok())
            else {
                continue;
            };
            let hint = row.as_slice().get(2).filter(|hint| !hint.is_empty());
            draft = draft.tag_unless_referenced(Tag::custom(
                "p",
                std::iter::once(key.to_hex()).chain(hint.cloned()),
            ));
        }
        draft
    }

    /// The NIP-22 comment on a `parent` that is not a kind 1 note.
    fn comment_on(parent: &Event) -> Self {
        let author = parent.pubkey.to_hex();
        let kind = parent.kind.to_string();
        let coordinate = parent.coordinate();
        let scope = if parent.kind == KIND_COMMENT {
            nip22_scope_rows(parent, true)
        } else {
            Vec::new()
        };
        let mut draft = Self::new().kind(KIND_COMMENT);
        if !scope.is_empty() {
            draft = scope.into_iter().fold(draft, Self::tag_unless_referenced);
        } else {
            let root = match &coordinate {
                Some(coordinate) => Tag::custom("A", [coordinate.to_string()]),
                None => Tag::custom("E", [parent.id.to_hex(), String::new(), author.clone()]),
            };
            draft = draft
                .tag_unless_referenced(root)
                .tag_unless_referenced(Tag::custom("K", [kind.clone()]))
                .tag_unless_referenced(Tag::custom("P", [author.clone()]));
        }
        if let Some(coordinate) = &coordinate {
            draft = draft.tag_unless_referenced(Tag::coordinate(coordinate, None));
        }
        draft
            .tag_unless_referenced(Tag::custom(
                "e",
                [parent.id.to_hex(), String::new(), author.clone()],
            ))
            .tag_unless_referenced(Tag::custom("k", [kind]))
            .tag_unless_referenced(Tag::custom("p", [author]))
    }

    /// Appends `tag` unless a row with the same name and first value is already in the draft.
    /// The existing row stays as it is.
    fn tag_unless_referenced(mut self, tag: Tag) -> Self {
        if !self.references(&tag) {
            self.tags.push(tag);
        }
        self
    }

    /// Whether a row has the same name and first value as `tag` (NIP-01 indexes only the first
    /// value of a tag). Names and values compare exactly.
    fn references(&self, tag: &Tag) -> bool {
        self.tags
            .iter()
            .any(|row| row.kind() == tag.kind() && row.content() == tag.content())
    }

    /// Builds the event, leaving the draft available for further edits. Every field the draft
    /// has is kept as it is; finalization fills only the unset ones: the author with `pubkey`,
    /// the creation time with the current time, and the id with the hash of the event's fields.
    /// The signature stays `None` unless the draft has one.
    ///
    /// A draft whose content is an [`Encrypted`] value still to encrypt fails with
    /// [`BuildError::Unencrypted`]; [`Self::encrypt`] encrypts it.
    pub fn finalize(&self, pubkey: PublicKey) -> Result<Event, BuildError> {
        let kind = self.kind.ok_or(BuildError::MissingKind)?;
        if let Some(reason) = self.refused {
            return Err(BuildError::Refused(reason));
        }
        if self.pending.is_some() {
            return Err(BuildError::Unencrypted);
        }
        let pubkey = self.pubkey.unwrap_or(pubkey);
        let created_at = self.created_at.unwrap_or_else(Timestamp::now);
        let tags = Tags::from_list(self.tags.clone());
        let id = self
            .id
            .unwrap_or_else(|| compute_id(&pubkey, &created_at, kind, &tags, &self.content));
        Ok(Event {
            id,
            pubkey,
            created_at,
            kind,
            tags,
            content: self.content.clone(),
            sig: self.sig,
        })
    }

    /// The draft's tags, in order.
    pub fn tags(&self) -> &[Tag] {
        EventBuilderExt::tags(self)
    }

    /// The draft's content string; empty while the content is an [`Encrypted`] value still to
    /// encrypt.
    pub fn content(&self) -> &str {
        EventBuilderExt::content(self)
    }

    /// Monotonic counter incremented on every [`Self::set_content`] call (not on [`Self::encrypt`]).
    /// Wrappers caching parsed content can compare against it to detect raw content overwrites.
    pub fn content_revision(&self) -> u64 {
        self.content_revision
    }

    /// Whether the draft holds an [`Encrypted`] payload waiting for [`Self::encrypt`].
    pub fn has_pending_encryption(&self) -> bool {
        self.pending.is_some()
    }

    /// Marks the draft as an edit that cannot be applied: [`Self::finalize`] fails with
    /// [`BuildError::Refused`] and `reason`, whatever is edited afterwards.
    pub fn refuse(self, reason: &'static str) -> Self {
        EventBuilderExt::refuse(self, reason)
    }

    /// Sets the event kind.
    pub fn kind(self, kind: u16) -> Self {
        EventBuilderExt::kind(self, kind)
    }

    /// Sets the content, and adds each tag its mentions need unless the draft references it.
    /// Text sets the content string and nothing else; a [`Content`] from [`content!`] also adds
    /// its tags. An [`Encrypted`] value is kept for [`Self::encrypt`], and the draft does not
    /// finalize until then. A second call replaces the text or the value and leaves earlier tags
    /// in place.
    pub fn set_content(self, content: impl Into<Content>) -> Self {
        EventBuilderExt::set_content(self, content)
    }

    /// Appends one tag.
    pub fn tag(self, tag: Tag) -> Self {
        EventBuilderExt::tag(self, tag)
    }

    /// Appends tags in order.
    pub fn add_tags(self, tags: impl IntoIterator<Item = Tag>) -> Self {
        EventBuilderExt::add_tags(self, tags)
    }

    /// Removes every tag `keep` rejects, keeping the others in order.
    pub fn retain_tags(self, keep: impl FnMut(&Tag) -> bool) -> Self {
        EventBuilderExt::retain_tags(self, keep)
    }

    /// Appends `["p", <hex>]` unless the draft already has a `p` row for that key, however the
    /// existing row was added. Rows added with [`Self::tag`], [`Self::add_tags`], from JSON or
    /// from an event are never deduplicated themselves.
    pub fn tag_pubkey(self, pubkey: PublicKey) -> Self {
        EventBuilderExt::tag_pubkey(self, pubkey)
    }

    /// Tags another event, in this order and each row only if the draft does not reference it:
    /// `["a", "<kind>:<pubkey>:<d>"]` when the event is replaceable or addressable,
    /// `["e", "<id>", "", "<author>"]` and `["p", "<author>"]`. The empty third value is the
    /// relay hint slot: the builder knows no relay, and NIP-01 puts the author after it.
    pub fn tag_event(self, event: &Event) -> Self {
        EventBuilderExt::tag_event(self, event)
    }

    /// Sets the creation time; finalization uses the current time otherwise.
    pub fn created_at(self, created_at: Timestamp) -> Self {
        EventBuilderExt::created_at(self, created_at)
    }

    /// Sets the id; finalization keeps it instead of computing the id of the fields, so an id that
    /// is not their hash makes an event that fails [`Event::verify`] with `Id`.
    pub fn id(self, id: EventId) -> Self {
        EventBuilderExt::id(self, id)
    }

    /// Sets the author; finalization keeps it instead of the public key it is given.
    pub fn pubkey(self, pubkey: PublicKey) -> Self {
        EventBuilderExt::pubkey(self, pubkey)
    }

    /// Sets the signature; finalization keeps it as it is and never checks it.
    pub fn sig(self, sig: Signature) -> Self {
        EventBuilderExt::sig(self, sig)
    }

    /// Encrypts content set as an [`Encrypted`] value with `encryptor`'s NIP-44 and sets the
    /// ciphertext as the content. The key it encrypted from becomes the author, replacing a preset
    /// one: only that key and the peer read the content, so publishing it as another session
    /// fails instead of publishing content its author cannot read. A draft with nothing to
    /// encrypt is returned as it is and the encryptor is not asked.
    ///
    /// ```text
    /// let draft = EventBuilder::new().kind(30078).set_content(Encrypted::to_self(settings));
    /// fava.publish(draft.encrypt(&fava).await?).start()?;
    /// ```
    ///
    /// # Arguments
    ///
    /// * `encryptor` - `fava::Fava` or a signer
    pub fn encrypt<E: Encryptor + ?Sized>(
        self,
        encryptor: &E,
    ) -> impl std::future::Future<Output = Result<Self, E::Error>> + Send {
        EventBuilderExt::encrypt(self, encryptor)
    }
}

/// Every setter and reader of an [`EventBuilder`], written once over
/// [`EventBuilderExt::event_builder_mut`] and [`EventBuilderExt::event_builder`], so types that
/// wrap an `EventBuilder` (a list or profile, say) inherit the same methods, each returning its
/// own type.
///
/// [`EventBuilder`] also exposes all of these methods inherently, so plain `EventBuilder` callers
/// need no extra trait import. Import `EventBuilderExt` when calling builder methods on a wrapper
/// type or writing generic `T: EventBuilderExt` code. Constructors and `finalize` belong to the
/// types themselves.
pub trait EventBuilderExt: Sized {
    /// The builder the setters edit. For implementing the trait, not for callers.
    #[doc(hidden)]
    fn event_builder_mut(&mut self) -> &mut EventBuilder;

    /// The builder the readers read. For implementing the trait, not for callers.
    #[doc(hidden)]
    fn event_builder(&self) -> &EventBuilder;

    /// The draft's tags, in order.
    fn tags(&self) -> &[Tag] {
        &self.event_builder().tags
    }

    /// The draft's content string; empty while the content is an [`Encrypted`] value still to
    /// encrypt.
    fn content(&self) -> &str {
        &self.event_builder().content
    }

    /// Marks the draft as an edit that cannot be applied: [`EventBuilder::finalize`] fails with
    /// [`BuildError::Refused`] and `reason`, whatever is edited afterwards.
    fn refuse(mut self, reason: &'static str) -> Self {
        self.event_builder_mut().refused = Some(reason);
        self
    }

    /// Sets the event kind.
    fn kind(mut self, kind: u16) -> Self {
        self.event_builder_mut().kind = Some(kind);
        self
    }

    /// Sets the content, and adds each tag its mentions need unless the draft references it.
    /// Text sets the content string and nothing else; a [`Content`] from [`content!`] also adds
    /// its tags. An [`Encrypted`] value is kept for [`EventBuilderExt::encrypt`], and the draft does not
    /// finalize until then. A second call replaces the text or the value and leaves earlier tags
    /// in place.
    fn set_content(mut self, content: impl Into<Content>) -> Self {
        let Content {
            text,
            tags,
            pending,
        } = content.into();
        let draft = self.event_builder_mut();
        draft.content = text;
        draft.pending = pending;
        draft.content_revision = draft.content_revision.wrapping_add(1);
        for tag in tags {
            if !draft.references(&tag) {
                draft.tags.push(tag);
            }
        }
        self
    }

    /// Appends one tag.
    fn tag(mut self, tag: Tag) -> Self {
        self.event_builder_mut().tags.push(tag);
        self
    }

    /// Appends tags in order.
    fn add_tags(mut self, tags: impl IntoIterator<Item = Tag>) -> Self {
        self.event_builder_mut().tags.extend(tags);
        self
    }

    /// Removes every tag `keep` rejects, keeping the others in order.
    fn retain_tags(mut self, keep: impl FnMut(&Tag) -> bool) -> Self {
        self.event_builder_mut().tags.retain(keep);
        self
    }

    /// Appends `["p", <hex>]` unless the draft already has a `p` row for that key, however the
    /// existing row was added. Rows added with [`EventBuilderExt::tag`], [`EventBuilderExt::add_tags`], from JSON or
    /// from an event are never deduplicated themselves.
    fn tag_pubkey(mut self, pubkey: PublicKey) -> Self {
        let draft = self.event_builder_mut();
        let tag = Tag::public_key(pubkey);
        if !draft.references(&tag) {
            draft.tags.push(tag);
        }
        self
    }

    /// Tags another event, in this order and each row only if the draft does not reference it:
    /// `["a", "<kind>:<pubkey>:<d>"]` when the event is replaceable or addressable,
    /// `["e", "<id>", "", "<author>"]` and `["p", "<author>"]`. The empty third value is the
    /// relay hint slot: the builder knows no relay, and NIP-01 puts the author after it.
    fn tag_event(mut self, event: &Event) -> Self {
        let draft = self.event_builder_mut();
        let mut rows = Vec::new();
        if let Some(coordinate) = event.coordinate() {
            rows.push(Tag::coordinate(&coordinate, None));
        }
        rows.push(Tag::custom(
            "e",
            [event.id.to_hex(), String::new(), event.pubkey.to_hex()],
        ));
        rows.push(Tag::public_key(event.pubkey));
        for tag in rows {
            if !draft.references(&tag) {
                draft.tags.push(tag);
            }
        }
        self
    }

    /// Sets the creation time; finalization uses the current time otherwise.
    fn created_at(mut self, created_at: Timestamp) -> Self {
        self.event_builder_mut().created_at = Some(created_at);
        self
    }

    /// Sets the id; finalization keeps it instead of computing the id of the fields, so an id that
    /// is not their hash makes an event that fails [`Event::verify`] with `Id`.
    fn id(mut self, id: EventId) -> Self {
        self.event_builder_mut().id = Some(id);
        self
    }

    /// Sets the author; finalization keeps it instead of the public key it is given.
    fn pubkey(mut self, pubkey: PublicKey) -> Self {
        self.event_builder_mut().pubkey = Some(pubkey);
        self
    }

    /// Sets the signature; finalization keeps it as it is and never checks it.
    fn sig(mut self, sig: Signature) -> Self {
        self.event_builder_mut().sig = Some(sig);
        self
    }

    /// Encrypts content set as an [`Encrypted`] value with `encryptor`'s NIP-44 and sets the
    /// ciphertext as the content. The key it encrypted from becomes the author, replacing a preset
    /// one: only that key and the peer read the content, so publishing it as another session
    /// fails instead of publishing content its author cannot read. A draft with nothing to
    /// encrypt is returned as it is and the encryptor is not asked.
    ///
    /// ```text
    /// let draft = EventBuilder::new().kind(30078).set_content(Encrypted::to_self(settings));
    /// fava.publish(draft.encrypt(&fava).await?).start()?;
    /// ```
    ///
    /// # Arguments
    ///
    /// * `encryptor` - `fava::Fava` or a signer
    fn encrypt<E: Encryptor + ?Sized>(
        mut self,
        encryptor: &E,
    ) -> impl std::future::Future<Output = Result<Self, E::Error>> + Send
    where
        Self: Send,
    {
        let pending = self.event_builder_mut().pending.take();
        async move {
            if let Some(Encrypted { peer, plaintext }) = pending {
                let (author, ciphertext) = encryptor.encrypt(peer, &plaintext).await?;
                let draft = self.event_builder_mut();
                draft.content = ciphertext;
                draft.pubkey = Some(author);
            }
            Ok(self)
        }
    }
}

impl EventBuilderExt for EventBuilder {
    fn event_builder_mut(&mut self) -> &mut EventBuilder {
        self
    }

    fn event_builder(&self) -> &EventBuilder {
        self
    }
}

/// The thread root or direct reply parent parsed from an event's NIP-10 (`kind: 1`) or
/// NIP-22 (`kind: 1111`) tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadTarget {
    /// A Nostr event referenced by id (`e` / `E` tag).
    Event {
        /// The referenced event id.
        id: EventId,
        /// The event's kind (`Some(KIND_TEXT_NOTE)` for NIP-10; parsed `u16` from the first
        /// readable `K` / `k` tag for NIP-22, `None` when absent or non-numeric).
        kind: Option<u16>,
        /// The event's author (NIP-10 `e` tag author slot; NIP-22 first readable `P`/`p` tag,
        /// falling back to the `E`/`e` tag's author slot).
        author: Option<PublicKey>,
        /// Relay hint carried by the tag, `None` when absent or empty.
        hint: Option<String>,
    },
    /// A replaceable or addressable event referenced by coordinate (`a` / `A` tag), optionally
    /// paired with a specific version id (`e` / `E` tag).
    ///
    /// Its kind and author are `coordinate.kind` and `coordinate.public_key`.
    Coordinate {
        /// The target's replaceable or addressable coordinate.
        coordinate: Coordinate,
        /// Specific event id paired with the coordinate (`e` / `E` tag), when present.
        id: Option<EventId>,
        /// Relay hint carried by the `a`/`A` tag (or paired `e`/`E` tag), `None` when absent or empty.
        hint: Option<String>,
    },
    /// An external identifier referenced by a NIP-22 `I` / `i` tag (NIP-73).
    External {
        /// The external identifier value (for example a URL or ISBN).
        id: String,
        /// External resource type from the first readable `K` / `k` tag (for example `"web"`).
        kind: Option<String>,
        /// Source hint carried by the `i`/`I` tag, `None` when absent or empty.
        hint: Option<String>,
    },
}

impl ThreadTarget {
    /// The author public key, when known: `author` for [`Self::Event`],
    /// `Some(coordinate.public_key)` for [`Self::Coordinate`], and `None` for [`Self::External`].
    pub fn author(&self) -> Option<PublicKey> {
        match self {
            Self::Event { author, .. } => *author,
            Self::Coordinate { coordinate, .. } => Some(coordinate.public_key),
            Self::External { .. } => None,
        }
    }

    /// The relay or source hint carried by the target tag, when present and non-empty.
    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::Event { hint, .. }
            | Self::Coordinate { hint, .. }
            | Self::External { hint, .. } => hint.as_deref(),
        }
    }

    /// The Nostr event id, when known (`Event { id, .. }` or `Coordinate { id: Some(id), .. }`).
    pub fn event_id(&self) -> Option<EventId> {
        match self {
            Self::Event { id, .. } => Some(*id),
            Self::Coordinate { id, .. } => *id,
            Self::External { .. } => None,
        }
    }

    /// The coordinate, when this target is a [`Self::Coordinate`].
    pub fn coordinate(&self) -> Option<&Coordinate> {
        match self {
            Self::Coordinate { coordinate, .. } => Some(coordinate),
            Self::Event { .. } | Self::External { .. } => None,
        }
    }
}

/// The root of the thread `event` belongs to, parsed from NIP-10 `e` tags (`kind: 1`) or
/// NIP-22 uppercase root tags (`kind: 1111`), or `None` when `event` names no thread root.
pub fn thread_root(event: &Event) -> Option<ThreadTarget> {
    match event.kind {
        KIND_TEXT_NOTE => nip10_target(event, false),
        KIND_COMMENT => nip22_target(event, true),
        _ => None,
    }
}

/// The direct parent `event` replies to, parsed from NIP-10 `e` tags (`kind: 1`) or
/// NIP-22 lowercase parent tags (`kind: 1111`), or `None` when `event` names no parent.
pub fn thread_parent(event: &Event) -> Option<ThreadTarget> {
    match event.kind {
        KIND_TEXT_NOTE => nip10_target(event, true),
        KIND_COMMENT => nip22_target(event, false),
        _ => None,
    }
}

/// A filter matching replies to `target`: NIP-10 kind 1 replies for a text note, or NIP-22
/// kind 1111 comments otherwise.
pub fn reply_filter(target: &Event) -> FilterSnapshot {
    if target.kind == KIND_TEXT_NOTE {
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).event(target.id)
    } else if let Some(coordinate) = target.coordinate() {
        FilterSnapshot::new()
            .kind(KIND_COMMENT)
            .custom_tag(SingleLetterTag::UPPERCASE_A, coordinate.to_string())
    } else if target.kind == KIND_COMMENT {
        FilterSnapshot::new().kind(KIND_COMMENT).event(target.id)
    } else {
        FilterSnapshot::new()
            .kind(KIND_COMMENT)
            .custom_tag(SingleLetterTag::UPPERCASE_E, target.id.to_hex())
    }
}

/// `["e", <id>, "", <marker>, <author>]`, the NIP-10 marked row for `event`.
fn marked_event(event: &Event, marker: &str) -> Tag {
    Tag::custom(
        "e",
        [
            event.id.to_hex(),
            String::new(),
            marker.to_owned(),
            event.pubkey.to_hex(),
        ],
    )
}

/// One NIP-22 scope row (`E`/`A`/`I`/`K`/`P` when `uppercase`, else `e`/`a`/`i`/`k`/`p`) in
/// canonical form, or `None` when `row` is not in that scope or its first value cannot be read.
fn nip22_scope_row(row: &Tag, uppercase: bool) -> Option<Tag> {
    let value = row.content()?;
    let (e_tag, a_tag, i_tag, k_tag, p_tag) = if uppercase {
        ("E", "A", "I", "K", "P")
    } else {
        ("e", "a", "i", "k", "p")
    };
    let name = row.kind();
    let canonical = if name == e_tag {
        EventId::from_hex(value).ok()?.to_hex()
    } else if name == a_tag {
        value.parse::<Coordinate>().ok()?.to_string()
    } else if name == p_tag {
        PublicKey::from_hex(value).ok()?.to_hex()
    } else if (name == i_tag || name == k_tag) && !value.is_empty() {
        value.to_owned()
    } else {
        return None;
    };
    let rest = &row.as_slice()[2..];
    let later: Vec<String> = if name == e_tag {
        let author = rest.get(1).and_then(|text| PublicKey::from_hex(text).ok());
        rest.iter()
            .take(1)
            .cloned()
            .chain(author.map(|key| key.to_hex()))
            .collect()
    } else {
        rest.to_vec()
    };
    Some(Tag::custom(name, std::iter::once(canonical).chain(later)))
}

enum Nip22Family {
    Nostr { has_a: bool, has_e: bool },
    External,
}

/// Extracts canonical NIP-22 scope rows from `event` in parent order while enforcing a single
/// identity family (`I`/`i` alone, or at most one `A`/`a` and at most one `E`/`e` — first
/// readable family wins) and at most one readable `K`/`k`. Returns an empty `Vec` when no
/// readable `E`/`A`/`I` (or `e`/`a`/`i`) row exists.
fn nip22_scope_rows(event: &Event, uppercase: bool) -> Vec<Tag> {
    let (e_tag, a_tag, i_tag, k_tag) = if uppercase {
        ("E", "A", "I", "K")
    } else {
        ("e", "a", "i", "k")
    };
    let mut family: Option<Nip22Family> = None;
    let mut has_k = false;
    let mut kept = Vec::new();
    for row in event
        .tags
        .iter()
        .filter_map(|row| nip22_scope_row(row, uppercase))
    {
        let name = row.kind();
        if name == i_tag {
            if family.is_some() {
                continue;
            }
            family = Some(Nip22Family::External);
        } else if name == a_tag {
            match &mut family {
                None => {
                    family = Some(Nip22Family::Nostr {
                        has_a: true,
                        has_e: false,
                    });
                }
                Some(Nip22Family::Nostr { has_a, .. }) if !*has_a => *has_a = true,
                _ => continue,
            }
        } else if name == e_tag {
            match &mut family {
                None => {
                    family = Some(Nip22Family::Nostr {
                        has_a: false,
                        has_e: true,
                    });
                }
                Some(Nip22Family::Nostr { has_e, .. }) if !*has_e => *has_e = true,
                _ => continue,
            }
        } else if name == k_tag {
            if has_k {
                continue;
            }
            has_k = true;
        }
        kept.push(row);
    }
    if family.is_none() { Vec::new() } else { kept }
}

fn nip22_target(event: &Event, uppercase: bool) -> Option<ThreadTarget> {
    let rows = nip22_scope_rows(event, uppercase);
    if rows.is_empty() {
        return None;
    }
    let (e_tag, a_tag, i_tag, k_tag, p_tag) = if uppercase {
        ("E", "A", "I", "K", "P")
    } else {
        ("e", "a", "i", "k", "p")
    };
    let hint_of = |row: &Tag| {
        row.as_slice()
            .get(2)
            .filter(|hint| !hint.is_empty())
            .cloned()
    };
    let a_row = rows.iter().find(|row| row.kind() == a_tag);
    let e_row = rows.iter().find(|row| row.kind() == e_tag);
    let i_row = rows.iter().find(|row| row.kind() == i_tag);
    let k_val = rows
        .iter()
        .find(|row| row.kind() == k_tag)
        .and_then(Tag::content);
    let p_key = rows
        .iter()
        .find(|row| row.kind() == p_tag)
        .and_then(Tag::content)
        .and_then(|value| PublicKey::from_hex(value).ok());

    if let Some(a_row) = a_row {
        let coordinate = a_row.content()?.parse::<Coordinate>().ok()?;
        let id = e_row
            .and_then(Tag::content)
            .and_then(|value| EventId::from_hex(value).ok());
        let hint = hint_of(a_row).or_else(|| e_row.and_then(hint_of));
        Some(ThreadTarget::Coordinate {
            coordinate,
            id,
            hint,
        })
    } else if let Some(e_row) = e_row {
        let id = EventId::from_hex(e_row.content()?).ok()?;
        let e_author = e_row
            .as_slice()
            .get(3)
            .and_then(|value| PublicKey::from_hex(value).ok());
        Some(ThreadTarget::Event {
            id,
            kind: k_val.and_then(|value| value.parse::<u16>().ok()),
            author: p_key.or(e_author),
            hint: hint_of(e_row),
        })
    } else if let Some(i_row) = i_row {
        Some(ThreadTarget::External {
            id: i_row.content()?.to_owned(),
            kind: k_val.map(str::to_owned),
            hint: hint_of(i_row),
        })
    } else {
        None
    }
}

fn nip10_target(event: &Event, direct_parent: bool) -> Option<ThreadTarget> {
    let rows = || {
        event
            .tags
            .iter()
            .filter(|row| row.kind() == "e")
            .filter_map(|row| Some((row, EventId::from_hex(row.content()?).ok()?)))
    };
    fn marker(row: &Tag) -> Option<&str> {
        row.as_slice().get(3).map(String::as_str)
    }
    let marked = |name: &str| rows().find(|(row, _)| marker(row) == Some(name));
    let found_marked = if direct_parent {
        marked("reply").or_else(|| marked("root"))
    } else {
        marked("root").or_else(|| marked("reply"))
    };
    let ((row, id), author_slot) = match found_marked {
        Some(found) => (found, 4),
        // The deprecated positional scheme; a row marked `mention` (removed from NIP-10) is no root or parent.
        None => {
            let mut positional = rows().filter(|(row, _)| marker(row) != Some("mention"));
            let found = if direct_parent {
                positional.next_back()?
            } else {
                positional.next()?
            };
            (found, 3)
        }
    };
    Some(ThreadTarget::Event {
        id,
        kind: Some(KIND_TEXT_NOTE),
        author: row
            .as_slice()
            .get(author_slot)
            .and_then(|text| PublicKey::from_hex(text).ok()),
        hint: row
            .as_slice()
            .get(2)
            .filter(|hint| !hint.is_empty())
            .cloned(),
    })
}

/// Why a draft cannot yet be finalized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// The draft needs an event kind.
    MissingKind,
    /// The content is an [`Encrypted`] value that [`EventBuilder::encrypt`] has not encrypted.
    Unencrypted,
    /// An edit was refused by [`EventBuilder::refuse`], with its reason.
    Refused(&'static str),
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKind => formatter.write_str("event builder is missing required kind"),
            Self::Unencrypted => formatter.write_str("event builder content is not encrypted yet"),
            Self::Refused(reason) => write!(formatter, "event builder edit refused: {reason}"),
        }
    }
}

impl std::error::Error for BuildError {}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
