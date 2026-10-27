//! A DSL and JSON drafts for constructing Nostr events.
#![doc = include_str!("../README.md")]

use std::fmt;

use fava_primitives::{Event, Kind, PublicKey, Tag, Tags, Timestamp, compute_id};
use serde::Serialize;

/// Editable event fields, completed for an author by [`Self::finalize`].
///
/// A draft serializes as `{ kind, content, tags, created_at }`; an unset kind and creation time are
/// `null`. Serialization is output only: JSON input goes through [`Self::from`].
#[derive(Clone, Debug, Default, Serialize)]
pub struct EventBuilder {
    kind: Option<Kind>,
    content: String,
    tags: Vec<Tag>,
    created_at: Option<Timestamp>,
}

impl EventBuilder {
    /// Starts a draft with empty content and no tags, kind or creation time.
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads fields from a JSON object that the caller has already constructed.
    pub fn from(object: serde_json::Value) -> Result<Self, serde_json::Error> {
        let object: serde_json::Map<String, serde_json::Value> = serde_json::from_value(object)?;
        let mut builder = Self::new();
        for (field, value) in object {
            match field.as_str() {
                "kind" => builder.kind = serde_json::from_value(value)?,
                "content" => builder.content = serde_json::from_value(value)?,
                "tags" => builder.tags = serde_json::from_value(value)?,
                "created_at" => builder.created_at = serde_json::from_value(value)?,
                _ => {}
            }
        }
        Ok(builder)
    }

    /// Sets the event kind.
    pub fn kind(mut self, kind: impl Into<Kind>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// Sets the content string.
    pub fn content(mut self, content: impl Into<String>) -> Self {
        self.content = content.into();
        self
    }

    /// Appends one tag.
    pub fn tag(mut self, tag: Tag) -> Self {
        self.tags.push(tag);
        self
    }

    /// Appends tags in order.
    pub fn tags(mut self, tags: impl IntoIterator<Item = Tag>) -> Self {
        self.tags.extend(tags);
        self
    }

    /// Appends `["p", <hex>]` unless the draft already has a `p` row for that key, however the
    /// existing row was added. Rows added with [`Self::tag`], [`Self::tags`] or [`Self::from`]
    /// are never deduplicated themselves.
    pub fn tag_pubkey(self, pubkey: PublicKey) -> Self {
        self.tag_unless_referenced(Tag::public_key(pubkey))
    }

    /// Tags another event, in this order and each row only if the draft does not reference it:
    /// `["a", "<kind>:<pubkey>:<d>"]` when the event is replaceable or addressable,
    /// `["e", "<id>", "", "<author>"]` and `["p", "<author>"]`. The empty third value is the
    /// relay hint slot: the builder knows no relay, and NIP-01 puts the author after it.
    pub fn tag_event(mut self, event: &Event) -> Self {
        if let Some(coordinate) = event.coordinate() {
            self = self.tag_unless_referenced(Tag::coordinate(&coordinate, None));
        }
        let event_tag = Tag::custom(
            "e",
            [event.id.to_hex(), String::new(), event.pubkey.to_hex()],
        );
        self.tag_unless_referenced(event_tag)
            .tag_pubkey(event.pubkey)
    }

    /// Appends `tag` unless a row with the same name and first value is already in the draft.
    /// The existing row stays as it is.
    fn tag_unless_referenced(self, tag: Tag) -> Self {
        if self.references(&tag) {
            self
        } else {
            self.tag(tag)
        }
    }

    /// Whether a row has the same name and first value as `tag` (NIP-01 indexes only the first
    /// value of a tag). Names and values compare exactly.
    fn references(&self, tag: &Tag) -> bool {
        self.tags
            .iter()
            .any(|row| row.kind() == tag.kind() && row.content() == tag.content())
    }

    /// Sets the creation time; finalization uses the current time otherwise.
    pub fn created_at(mut self, created_at: Timestamp) -> Self {
        self.created_at = Some(created_at);
        self
    }

    /// Builds an unsigned event for `pubkey`, leaving the draft available for further edits.
    pub fn finalize(&self, pubkey: PublicKey) -> Result<Event, BuildError> {
        let kind = self.kind.ok_or(BuildError::MissingKind)?;
        let created_at = self.created_at.unwrap_or_else(Timestamp::now);
        let tags = Tags::from_list(self.tags.clone());
        Ok(Event {
            id: compute_id(&pubkey, &created_at, &kind, &tags, &self.content),
            pubkey,
            created_at,
            kind,
            tags,
            content: self.content.clone(),
            sig: None,
        })
    }
}

/// Why a draft cannot yet be finalized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// The draft needs an event kind.
    MissingKind,
}

impl fmt::Display for BuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKind => formatter.write_str("event builder is missing required kind"),
        }
    }
}

impl std::error::Error for BuildError {}

#[cfg(test)]
mod tests;
