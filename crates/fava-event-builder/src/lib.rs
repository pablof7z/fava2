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

    /// A reply to `parent`, tagged for its kind. A kind 1 parent gets a kind 1 note with NIP-10
    /// tags; any other parent gets a kind 1111 NIP-22 comment. Content and creation time stay unset
    /// and every setter still applies; a later [`Self::kind`] replaces the kind and keeps the tags.
    ///
    /// # Kind 1 parent: NIP-10
    ///
    /// The thread root comes from the parent's `e` tags: the row marked `root`, else the row marked
    /// `reply`, else the first `e` row not marked `mention` (the deprecated positional scheme), else
    /// the parent is the root. A reply to the root has the single row `["e", <parent id>, "",
    /// "root", <parent author>]`; any other reply has `["e", <root id>, <root relay hint>, "root"]`
    /// (with the root author when the parent's row has one: the fifth value of a marked row, the
    /// fourth value of an unmarked row when it is a public key) and `["e", <parent id>, "", "reply", <parent
    /// author>]`. The `p` tags are the parent's author, the root author when known, and every `p`
    /// tag of the parent with its relay hint, each only once.
    ///
    /// # Any other parent: NIP-22
    ///
    /// The root scope comes first, in uppercase. A parent that is a comment with an `E`, `A` or `I`
    /// row passes on its `E`, `A`, `I`, `K` and `P` rows exactly as written, in its order. Any other
    /// parent is the root: `["A", <coordinate>]` when it is replaceable or addressable, else `["E",
    /// <id>, "", <author>]`, then `["K", <parent kind>]` and `["P", <author>]`. The parent follows,
    /// in lowercase: `["a", <coordinate>]` when it is replaceable or addressable, `["e", <id>, "",
    /// <author>]`, `["k", <parent kind>]` and `["p", <author>]`. The parent's own `p` rows are not
    /// copied.
    pub fn reply(parent: &Event) -> Self {
        if parent.kind == Kind::TEXT_NOTE {
            Self::reply_to_note(parent)
        } else {
            Self::comment_on(parent)
        }
    }

    /// The NIP-10 reply to a kind 1 `parent`.
    fn reply_to_note(parent: &Event) -> Self {
        let root = ThreadRoot::of(parent);
        let mut draft = Self::new().kind(Kind::TEXT_NOTE);
        match &root {
            None => {
                draft = draft.tag_unless_referenced(marked_event(parent, "root"));
            }
            Some(root) => {
                let mut row = vec![root.id.clone(), root.hint.clone(), "root".to_owned()];
                row.extend(root.author.clone());
                draft = draft
                    .tag_unless_referenced(Tag::custom("e", row))
                    .tag_unless_referenced(marked_event(parent, "reply"));
            }
        }
        draft = draft.tag_pubkey(parent.pubkey);
        if let Some(author) = root.and_then(|root| root.author) {
            draft = draft.tag_unless_referenced(Tag::custom("p", [author]));
        }
        for row in parent.tags.iter().filter(|row| row.kind() == "p") {
            let Some(value) = row.content() else {
                continue;
            };
            let hint = row.as_slice().get(2).filter(|hint| !hint.is_empty());
            draft = draft.tag_unless_referenced(Tag::custom(
                "p",
                std::iter::once(value).chain(hint.map(String::as_str)),
            ));
        }
        draft
    }

    /// The NIP-22 comment on a `parent` that is not a kind 1 note.
    fn comment_on(parent: &Event) -> Self {
        let author = parent.pubkey.to_hex();
        let kind = parent.kind.to_string();
        let coordinate = parent.coordinate();
        let continues_comment = parent.kind == Kind::COMMENT
            && parent
                .tags
                .iter()
                .any(|row| matches!(row.kind(), "E" | "A" | "I"));
        let mut draft = Self::new().kind(Kind::COMMENT);
        if continues_comment {
            draft = draft.tags(
                parent
                    .tags
                    .iter()
                    .filter(|row| matches!(row.kind(), "E" | "A" | "I" | "K" | "P"))
                    .cloned(),
            );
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

/// The root of the thread a parent belongs to, as that parent's own `e` tags name it.
struct ThreadRoot {
    id: String,
    /// The relay hint of the parent's row, empty when it has none.
    hint: String,
    /// The author the parent's row carries: the fifth value of a marked row, or the fourth value
    /// of an unmarked row when it is a public key (NIP-01).
    author: Option<String>,
}

impl ThreadRoot {
    /// `None` when the parent has no `e` tag that can name a root: the parent is the root.
    fn of(parent: &Event) -> Option<Self> {
        let rows = || parent.tags.iter().filter(|row| row.kind() == "e");
        fn fourth(row: &Tag) -> Option<&str> {
            row.as_slice().get(3).map(String::as_str)
        }
        let marked = |marker: &str| rows().find(|row| fourth(row) == Some(marker));
        let part = |row: &Tag, index: usize| {
            row.as_slice()
                .get(index)
                .filter(|part| !part.is_empty())
                .cloned()
        };
        if let Some(row) = marked("root").or_else(|| marked("reply")) {
            return Some(Self {
                id: row.content()?.to_owned(),
                hint: part(row, 2).unwrap_or_default(),
                author: part(row, 4),
            });
        }
        // The deprecated positional scheme; a row marked `mention` (removed from NIP-10) is no root.
        let row = rows().find(|row| fourth(row) != Some("mention"))?;
        Some(Self {
            id: row.content()?.to_owned(),
            hint: part(row, 2).unwrap_or_default(),
            author: part(row, 3)
                .and_then(|text| PublicKey::from_hex(&text).ok())
                .map(|author| author.to_hex()),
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
