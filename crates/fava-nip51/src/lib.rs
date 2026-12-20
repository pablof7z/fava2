//! The NIP-51 list primitive: public items in an event's tags, encrypted items in its content.
#![doc = include_str!("../README.md")]

use fava_event_builder::{Encrypted, EventBuilder, EventBuilderExt};
use fava_primitives::{Decrypted, Event, Tag};
use serde_json::Value;

/// A list of any kind: an event draft whose tags are the public items and whose content holds
/// the encrypted ones.
///
/// Every edit is a data edit and decrypts nothing. A list edited from a [`Decrypted`] event knows
/// its encrypted items; a private edit sets them as the content to encrypt
/// ([`Encrypted::to_self`]), so the list is published after `list.encrypt(&fava).await?`. A list
/// whose encrypted items were not edited keeps its content byte for byte. A `List` converts into
/// an [`EventBuilder`], so `fava.publish(list)` publishes it.
///
/// ```
/// # use fava_event_builder::{BuildError, EventBuilder, EventBuilderExt, Publishable};
/// # use fava_primitives::{PublicKey, Tag};
/// # let me = PublicKey::from_byte_array([1; 32]);
/// let list = fava_nip51::List::new()
///     .kind(10000)
///     .add_item(Tag::public_key(PublicKey::from_byte_array([2; 32])));
/// let publishable = Publishable::from(list.clone());
///
/// let private = list.add_private_item(Tag::public_key(PublicKey::from_byte_array([3; 32])));
/// assert_eq!(EventBuilder::from(private).finalize(me).unwrap_err(), BuildError::Unencrypted);
/// ```
#[derive(Clone, Debug)]
pub struct List {
    builder: EventBuilder,
    /// The encrypted section's rows, `None` when the content was not decrypted.
    private: Option<Vec<Value>>,
    /// The `builder.content_revision()` for which `private` is authoritative.
    private_revision: u64,
}

impl Default for List {
    fn default() -> Self {
        let builder = EventBuilder::new();
        let private_revision = builder.content_revision();
        Self {
            builder,
            private: Some(Vec::new()),
            private_revision,
        }
    }
}

impl EventBuilderExt for List {
    fn event_builder_mut(&mut self) -> &mut EventBuilder {
        &mut self.builder
    }

    fn event_builder(&self) -> &EventBuilder {
        &self.builder
    }
}

/// The list's event draft, to publish with `Fava::publish`, which finalizes it as the publishing
/// session.
impl From<List> for EventBuilder {
    fn from(list: List) -> Self {
        list.builder
    }
}

/// The list to edit from an existing event without decrypting it: its kind, tags and content, with
/// the author, creation time, id and signature unset. Its encrypted items are unknown unless the
/// content is empty; edit them from a [`Decrypted`] event instead.
impl From<&Event> for List {
    fn from(event: &Event) -> Self {
        let builder = EventBuilder::from(event);
        let private_revision = builder.content_revision();
        Self {
            builder,
            private: event.content.is_empty().then(Vec::new),
            private_revision,
        }
    }
}

impl From<Event> for List {
    fn from(event: Event) -> Self {
        Self::from(&event)
    }
}

/// The list to edit from a decrypted event: as [`From<&Event>`](#impl-From%3C%26Event%3E-for-List),
/// and its encrypted items are the decrypted rows. Plaintext that is not a JSON array leaves them
/// unknown.
impl From<&Decrypted> for List {
    fn from(decrypted: &Decrypted) -> Self {
        let private = if decrypted.plaintext.is_empty() {
            Some(Vec::new())
        } else {
            match serde_json::from_str(&decrypted.plaintext) {
                Ok(Value::Array(rows)) => Some(rows),
                _ => None,
            }
        };
        let builder = EventBuilder::from(&decrypted.event);
        let private_revision = builder.content_revision();
        Self {
            builder,
            private,
            private_revision,
        }
    }
}

impl List {
    /// Starts an empty list. Set its kind with [`EventBuilderExt::kind`].
    pub fn new() -> Self {
        Self::default()
    }

    /// The encrypted items, `None` when they are unknown: the list came from an event that was
    /// not decrypted, or its content was overwritten directly via [`EventBuilderExt::set_content`].
    /// A row that is not an array of strings is skipped.
    pub fn private_items(&self) -> Option<Vec<Tag>> {
        Some(self.private_rows()?.iter().filter_map(row_tag).collect())
    }

    fn private_rows(&self) -> Option<&[Value]> {
        if self.builder.content_revision() == self.private_revision {
            self.private.as_deref()
        } else if self.builder.content().is_empty() && !self.builder.has_pending_encryption() {
            Some(&[])
        } else {
            None
        }
    }

    /// Adds `tag` to the public items unless one already matches it. Single-letter tags match on
    /// tag name and primary value (`[..2]`), multi-letter tags match when an existing row starts
    /// with `tag`, and 1-cell tags match only identical tags.
    pub fn add_item(self, tag: Tag) -> Self {
        let candidate = tag.clone();
        self.add_item_matching(tag, |item| matches(item, &candidate))
    }

    /// Adds `tag` to the public items unless any existing tag satisfies `matches`.
    pub fn add_item_matching(self, tag: Tag, matches: impl FnMut(&Tag) -> bool) -> Self {
        let builder = if self.builder.tags().iter().any(matches) {
            self.builder
        } else {
            self.builder.tag(tag)
        };
        Self { builder, ..self }
    }

    /// Removes every public item that matches `tag`. The content is not touched.
    pub fn remove_item(self, tag: Tag) -> Self {
        self.remove_items_matching(|item| matches(item, &tag))
    }

    /// Removes every public item satisfying `matches`. The content is not touched.
    pub fn remove_items_matching(self, mut matches: impl FnMut(&Tag) -> bool) -> Self {
        Self {
            builder: self.builder.retain_tags(|item| !matches(item)),
            ..self
        }
    }

    /// Adds `tag` to the encrypted items unless one already matches it, and sets them as the
    /// content to encrypt. On a list whose encrypted items are unknown, the edit is refused: the
    /// list no longer finalizes (`BuildError::Refused`), and its public edits still work.
    pub fn add_private_item(self, tag: Tag) -> Self {
        let candidate = tag.clone();
        self.add_private_item_matching(tag, |item| matches(item, &candidate))
    }

    /// Adds `tag` to the encrypted items unless any existing decrypted tag satisfies `matches`,
    /// and sets them as the content to encrypt. On a list whose encrypted items are unknown, the
    /// edit is refused as for [`List::add_private_item`].
    pub fn add_private_item_matching(
        self,
        tag: Tag,
        mut matches: impl FnMut(&Tag) -> bool,
    ) -> Self {
        self.edit_private(|rows| {
            if !rows
                .iter()
                .any(|row| row_tag(row).as_ref().is_some_and(&mut matches))
            {
                rows.push(Value::from(tag.as_slice()));
            }
        })
    }

    /// Removes every encrypted item that matches `tag` and sets the rest as the content to
    /// encrypt; the content becomes empty when none is left. On a list whose encrypted items are
    /// unknown, the edit is refused as for [`List::add_private_item`].
    pub fn remove_private_item(self, tag: Tag) -> Self {
        self.remove_private_items_matching(|item| matches(item, &tag))
    }

    /// Removes every encrypted item satisfying `matches` and sets the rest as the content to
    /// encrypt; the content becomes empty when none is left. On a list whose encrypted items are
    /// unknown, the edit is refused as for [`List::add_private_item`].
    pub fn remove_private_items_matching(self, mut matches: impl FnMut(&Tag) -> bool) -> Self {
        self.edit_private(|rows| {
            rows.retain(|row| !row_tag(row).as_ref().is_some_and(&mut matches))
        })
    }

    fn edit_private(self, edit: impl FnOnce(&mut Vec<Value>)) -> Self {
        let Some(mut rows) = self.private_rows().map(ToOwned::to_owned) else {
            let private_revision = self.builder.content_revision();
            return Self {
                builder: self.builder.refuse(UNKNOWN_PRIVATE_ITEMS),
                private: None,
                private_revision,
            };
        };
        edit(&mut rows);
        let builder = if rows.is_empty() {
            self.builder.set_content("")
        } else {
            self.builder
                .set_content(Encrypted::to_self(Value::Array(rows.clone()).to_string()))
        };
        let private_revision = builder.content_revision();
        Self {
            builder,
            private: Some(rows),
            private_revision,
        }
    }
}

const UNKNOWN_PRIVATE_ITEMS: &str =
    "the list's encrypted items are unknown; edit them from a decrypted event";

/// The tag a row holds, `None` for a row that is not a non-empty array of strings.
fn row_tag(row: &Value) -> Option<Tag> {
    let values = row.as_array()?;
    let strings: Option<Vec<&str>> = values.iter().map(Value::as_str).collect();
    Tag::parse(strings?).ok()
}

/// One matching rule for both sections:
/// - Tags of length `<= 1` (such as a stray `["p"]`) match only an identical tag.
/// - Single-letter NIP-01 tags compare `[..2]` (tag name and primary value), ignoring optional
///   hints in cells `2+`.
/// - Multi-letter tags use one-way prefix matching (`item.starts_with(tag)`), so shorter
///   malformed rows never match longer valid tags while rows with trailing metadata still match.
fn matches(item: &Tag, tag: &Tag) -> bool {
    let (item_cells, tag_cells) = (item.as_slice(), tag.as_slice());
    if item_cells.len() <= 1 || tag_cells.len() <= 1 {
        return item_cells == tag_cells;
    }
    if tag.single_letter_tag().is_some() {
        item_cells[..2] == tag_cells[..2]
    } else {
        item_cells.starts_with(tag_cells)
    }
}

#[cfg(test)]
mod tests;
