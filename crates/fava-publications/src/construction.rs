//! Pure event construction: typed targets and references, tag values, and the
//! reply and repost builders. Nothing here publishes, signs or routes.

use std::fmt;

use fava_event_model::{EventRecord, Source};
use nostr::prelude::{Event, EventBuilder, Kind, PublicKey, RelayUrl, Tag};

use crate::has_zero_signature;

/// A complete event target plus its only justified relay information.
/// Multiple factual occurrences intentionally do not choose a preferred relay;
/// callers may supply one explicit hint instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventTarget {
    pub(crate) event: Event,
    pub(crate) relay_hint: Option<RelayUrl>,
}

impl EventTarget {
    /// Builds a reference from one event record.
    ///
    /// When the record has exactly one relay source, that relay becomes the hint.
    pub fn from_record(record: &EventRecord) -> Self {
        let mut relays = record.sources().iter().filter_map(|source| match source {
            Source::Relay(relay) => Some(relay),
            Source::Local => None,
        });
        let first = relays.next().cloned();
        Self {
            event: record.event().clone(),
            relay_hint: first.filter(|_| relays.next().is_none()),
        }
    }

    /// Overrides the relay hint used in protocol tags.
    ///
    /// # Arguments
    ///
    /// * `relay` - The relay that should be encoded with this reference.
    pub fn with_relay_hint(mut self, relay: RelayUrl) -> Self {
        self.relay_hint = Some(relay);
        self
    }

    /// Returns the referenced event.
    pub fn event(&self) -> &Event {
        &self.event
    }

    /// Returns the optional protocol relay hint.
    pub fn relay_hint(&self) -> Option<&RelayUrl> {
        self.relay_hint.as_ref()
    }

    fn coordinate(&self) -> Option<String> {
        if self.event.kind.is_replaceable() {
            Some(format!(
                "{}:{}:",
                self.event.kind.as_u16(),
                self.event.pubkey.to_hex()
            ))
        } else if self.event.kind.is_addressable() {
            self.event
                .tags
                .iter()
                .find_map(|tag| {
                    let row = tag.as_slice();
                    (row.first().is_some_and(|name| name == "d"))
                        .then(|| row.get(1))
                        .flatten()
                        .filter(|identifier| !identifier.is_empty())
                })
                .map(|identifier| {
                    format!(
                        "{}:{}:{identifier}",
                        self.event.kind.as_u16(),
                        self.event.pubkey.to_hex()
                    )
                })
        } else {
            None
        }
    }

    fn relay_or_empty(&self) -> String {
        self.relay_hint
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    fn required_relay(&self) -> Result<&RelayUrl, ConstructionError> {
        self.relay_hint
            .as_ref()
            .ok_or(ConstructionError::MissingRelayHint)
    }
}

/// A complete target whose canonical id and signature are safe to embed in
/// repost content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepostTarget(EventTarget);

impl TryFrom<EventTarget> for RepostTarget {
    type Error = ConstructionError;

    /// Rejects a target still carrying the placeholder signature of an
    /// unsigned local publication. The event already passed ingest, so its id
    /// and signature are not checked again.
    fn try_from(target: EventTarget) -> Result<Self, Self::Error> {
        if has_zero_signature(&target.event) {
            return Err(ConstructionError::UnsignedTarget);
        }
        Ok(Self(target))
    }
}

/// Optional NIP-10 marker applied to a typed event reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadMarker {
    Root,
    Reply,
}

impl ThreadMarker {
    fn as_str(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Reply => "reply",
        }
    }
}

/// The single tagging input surface for ordinary `nostr::EventBuilder` values.
/// Protocol crates may implement this trait for their own pure values.
pub trait TagValue {
    /// Converts this typed value into the Nostr tags it represents.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError>;
}

impl TagValue for Tag {
    /// Uses this tag unchanged.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError> {
        Ok(vec![self])
    }
}

impl TagValue for PublicKey {
    /// Encodes this key as a `p` tag.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError> {
        Ok(vec![tag(["p".to_owned(), self.to_hex()])])
    }
}

/// A full target reference optionally marked for a NIP-10 thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventReference {
    target: EventTarget,
    marker: Option<ThreadMarker>,
}

impl EventReference {
    /// Creates an unmarked reference to an event.
    ///
    /// # Arguments
    ///
    /// * `target` - The event and optional relay hint to encode.
    pub fn new(target: EventTarget) -> Self {
        Self {
            target,
            marker: None,
        }
    }

    /// Creates a NIP-10 root or reply reference to an event.
    ///
    /// # Arguments
    ///
    /// * `target` - The event and optional relay hint to encode.
    /// * `marker` - Whether the target is the thread root or reply parent.
    pub fn marked(target: EventTarget, marker: ThreadMarker) -> Self {
        Self {
            target,
            marker: Some(marker),
        }
    }
}

impl TagValue for EventReference {
    /// Encodes the event, author, and replaceable-coordinate tags for this reference.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError> {
        let target = self.target;
        let relay = target.relay_or_empty();
        let mut event = vec!["e".to_owned(), target.event.id.to_string(), relay.clone()];
        if let Some(marker) = self.marker {
            event.push(marker.as_str().to_owned());
            event.push(target.event.pubkey.to_hex());
        }
        let mut tags = vec![
            tag(event),
            tag(["p".to_owned(), target.event.pubkey.to_hex()]),
        ];
        if let Some(coordinate) = target.coordinate() {
            tags.push(tag(["a".to_owned(), coordinate, relay]));
        }
        Ok(tags)
    }
}

/// Extension methods that keep `nostr::EventBuilder` as the sole builder
/// representation through protocol construction, Accounts and Publications.
pub trait EventBuilderExt: Sized {
    /// Adds all tags represented by a typed value to this event builder.
    ///
    /// # Arguments
    ///
    /// * `value` - The typed protocol value to encode as tags.
    fn tag_value(self, value: impl TagValue) -> Result<Self, ConstructionError>;
}

impl EventBuilderExt for EventBuilder {
    /// Adds the value's generated tags to this builder.
    fn tag_value(self, value: impl TagValue) -> Result<Self, ConstructionError> {
        Ok(self.tags(value.tags()?))
    }
}

/// Explains why construction of protocol tags or a derived event failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstructionError {
    MissingRelayHint,
    MissingCommentRoot,
    InvalidTag,
    /// A repost target that has no signature yet.
    UnsignedTarget,
    Codec(String),
}

impl fmt::Display for ConstructionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingRelayHint => formatter.write_str("target has no relay hint"),
            Self::MissingCommentRoot => formatter.write_str("comment target has no root"),
            Self::InvalidTag => formatter.write_str("invalid tag"),
            Self::UnsignedTarget => formatter.write_str("repost target is not signed"),
            Self::Codec(reason) => write!(formatter, "encoding failed: {reason}"),
        }
    }
}

impl std::error::Error for ConstructionError {}

pub(crate) fn tag(values: impl IntoIterator<Item = String>) -> Tag {
    Tag::parse(values).expect("Fava constructs valid string tag rows")
}

fn marked_event_tag(target: &EventTarget, marker: ThreadMarker) -> Tag {
    tag([
        "e".to_owned(),
        target.event.id.to_string(),
        target.relay_or_empty(),
        marker.as_str().to_owned(),
        target.event.pubkey.to_hex(),
    ])
}

fn comment_event_tag(target: &EventTarget, upper: bool) -> Tag {
    tag([
        if upper { "E" } else { "e" }.to_owned(),
        target.event.id.to_string(),
        target.relay_or_empty(),
        target.event.pubkey.to_hex(),
    ])
}

fn comment_coordinate_tag(target: &EventTarget, upper: bool) -> Result<Tag, ConstructionError> {
    let coordinate = target
        .coordinate()
        .ok_or(ConstructionError::MissingCommentRoot)?;
    Ok(tag([
        if upper { "A" } else { "a" }.to_owned(),
        coordinate,
        target.relay_or_empty(),
    ]))
}

fn comment_kind_tag(kind: Kind, upper: bool) -> Tag {
    tag([
        if upper { "K" } else { "k" }.to_owned(),
        kind.as_u16().to_string(),
    ])
}

fn comment_author_tag(target: &EventTarget, upper: bool) -> Tag {
    tag([
        if upper { "P" } else { "p" }.to_owned(),
        target.event.pubkey.to_hex(),
        target.relay_or_empty(),
    ])
}

/// Construct a reply with all thread facts derived from one event target.
/// Callers only set content on the returned ordinary builder.
pub fn reply(target: &EventTarget) -> Result<EventBuilder, ConstructionError> {
    if target.event.kind == Kind::TextNote {
        return text_reply(target);
    }
    comment_reply(target)
}

fn text_reply(target: &EventTarget) -> Result<EventBuilder, ConstructionError> {
    let root = target.event.tags.iter().find(|tag| {
        let row = tag.as_slice();
        row.first().is_some_and(|name| name == "e")
            && row.get(3).is_some_and(|marker| marker == "root")
    });
    let mut builder = EventBuilder::new(Kind::TextNote, "");
    if let Some(root) = root {
        builder = builder.tag(root.clone());
        if root
            .as_slice()
            .get(1)
            .is_none_or(|id| id != &target.event.id.to_string())
        {
            builder = builder.tag(marked_event_tag(target, ThreadMarker::Reply));
        }
    } else {
        builder = builder.tag(marked_event_tag(target, ThreadMarker::Root));
    }
    let mut carries_author = false;
    for tag in target
        .event
        .tags
        .iter()
        .filter(|tag| tag.as_slice().first().is_some_and(|name| name == "p"))
    {
        carries_author |= tag
            .as_slice()
            .get(1)
            .is_some_and(|key| key == &target.event.pubkey.to_hex());
        builder = builder.tag(tag.clone());
    }
    if !carries_author {
        builder = builder.tag_value(target.event.pubkey)?;
    }
    Ok(builder)
}

fn comment_reply(target: &EventTarget) -> Result<EventBuilder, ConstructionError> {
    let mut builder = EventBuilder::new(Kind::Custom(1111), "");
    if target.event.kind == Kind::Custom(1111) {
        let root_tags: Vec<_> = target
            .event
            .tags
            .iter()
            .filter(|tag| {
                matches!(
                    tag.as_slice().first().map(String::as_str),
                    Some("A" | "E" | "I" | "K" | "P")
                )
            })
            .cloned()
            .collect();
        if !root_tags.iter().any(|tag| {
            matches!(
                tag.as_slice().first().map(String::as_str),
                Some("A" | "E" | "I")
            )
        }) || !root_tags
            .iter()
            .any(|tag| tag.as_slice().first().is_some_and(|name| name == "K"))
        {
            return Err(ConstructionError::MissingCommentRoot);
        }
        for tag in root_tags {
            builder = builder.tag_value(tag)?;
        }
    } else if target.coordinate().is_some() {
        builder = builder.tag_value(comment_coordinate_tag(target, true)?)?;
        builder = builder.tag_value(comment_kind_tag(target.event.kind, true))?;
        builder = builder.tag_value(comment_author_tag(target, true))?;
    } else {
        builder = builder.tag_value(comment_event_tag(target, true))?;
        builder = builder.tag_value(comment_kind_tag(target.event.kind, true))?;
        builder = builder.tag_value(comment_author_tag(target, true))?;
    }
    if target.coordinate().is_some() {
        builder = builder.tag_value(comment_coordinate_tag(target, false)?)?;
    }
    builder = builder.tag_value(comment_event_tag(target, false))?;
    builder = builder.tag_value(comment_kind_tag(target.event.kind, false))?;
    builder.tag_value(comment_author_tag(target, false))
}

/// Construct a NIP-18 repost from one complete target. A repost's mandatory
/// fetch hint must come from that target; routing is never consulted.
pub fn repost(target: &RepostTarget) -> Result<EventBuilder, ConstructionError> {
    let target = &target.0;
    let relay = target.required_relay()?.to_string();
    let protected = target
        .event
        .tags
        .iter()
        .any(|tag| tag.as_slice().first().is_some_and(|name| name == "-"));
    let content = if protected {
        String::new()
    } else {
        serde_json::to_string(&target.event)
            .map_err(|error| ConstructionError::Codec(error.to_string()))?
    };
    let kind = if target.event.kind == Kind::TextNote {
        Kind::Custom(6)
    } else {
        Kind::Custom(16)
    };
    let mut builder = EventBuilder::new(kind, content)
        .tag(tag([
            "e".to_owned(),
            target.event.id.to_string(),
            relay.clone(),
        ]))
        .tag(tag(["p".to_owned(), target.event.pubkey.to_hex()]));
    if kind == Kind::Custom(16) {
        builder = builder.tag(tag([
            "k".to_owned(),
            target.event.kind.as_u16().to_string(),
        ]));
        if let Some(coordinate) = target.coordinate() {
            builder = builder.tag(tag(["a".to_owned(), coordinate, relay]));
        }
    }
    Ok(builder)
}
