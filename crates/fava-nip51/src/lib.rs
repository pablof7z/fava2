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
}

impl Default for List {
    fn default() -> Self {
        Self {
            builder: EventBuilder::new(),
            private: Some(Vec::new()),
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
        Self {
            builder: EventBuilder::from(event),
            private: event.content.is_empty().then(Vec::new),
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
        Self {
            builder: EventBuilder::from(&decrypted.event),
            private,
        }
    }
}

impl List {
    /// Starts an empty list. Set its kind with [`EventBuilderExt::kind`].
    pub fn new() -> Self {
        Self::default()
    }

    /// The encrypted items, `None` when they are unknown: the list came from an event that was
    /// not decrypted. A row that is not an array of strings is skipped.
    pub fn private_items(&self) -> Option<Vec<Tag>> {
        Some(self.private.as_ref()?.iter().filter_map(row_tag).collect())
    }

    /// Adds `tag` to the public items unless one already matches it. Items match when the values
    /// of one start with all the values of the other.
    pub fn add_item(self, tag: Tag) -> Self {
        let builder = if self.builder.tags().iter().any(|item| matches(item, &tag)) {
            self.builder
        } else {
            self.builder.tag(tag)
        };
        Self { builder, ..self }
    }

    /// Removes every public item that matches `tag`. The content is not touched.
    pub fn remove_item(self, tag: Tag) -> Self {
        Self {
            builder: self.builder.retain_tags(|item| !matches(item, &tag)),
            ..self
        }
    }

    /// Adds `tag` to the encrypted items unless one already matches it, and sets them as the
    /// content to encrypt. On a list whose encrypted items are unknown, the edit is refused: the
    /// list no longer finalizes (`BuildError::Refused`), and its public edits still work.
    pub fn add_private_item(self, tag: Tag) -> Self {
        self.edit_private(|rows| {
            if !rows.iter().any(|row| row_matches(row, &tag)) {
                rows.push(Value::from(tag.as_slice()));
            }
        })
    }

    /// Removes every encrypted item that matches `tag` and sets the rest as the content to
    /// encrypt; the content becomes empty when none is left. On a list whose encrypted items are
    /// unknown, the edit is refused as for [`List::add_private_item`].
    pub fn remove_private_item(self, tag: Tag) -> Self {
        self.edit_private(|rows| rows.retain(|row| !row_matches(row, &tag)))
    }

    fn edit_private(self, edit: impl FnOnce(&mut Vec<Value>)) -> Self {
        let Some(mut rows) = self.private else {
            return Self {
                builder: self.builder.refuse(UNKNOWN_PRIVATE_ITEMS),
                private: None,
            };
        };
        edit(&mut rows);
        let builder = if rows.is_empty() {
            self.builder.set_content("")
        } else {
            self.builder
                .set_content(Encrypted::to_self(Value::Array(rows.clone()).to_string()))
        };
        Self {
            builder,
            private: Some(rows),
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

fn row_matches(row: &Value, tag: &Tag) -> bool {
    row_tag(row).is_some_and(|item| matches(&item, tag))
}

/// One matching rule for both sections: the values of one start with all the values of the other.
/// A row that is only a tag name, such as a stray `["p"]`, is not an item of that name: it matches
/// only an identical tag, so it neither blocks an add nor goes with a removal.
fn matches(item: &Tag, tag: &Tag) -> bool {
    let (item, tag) = (item.as_slice(), tag.as_slice());
    item.starts_with(tag) || (item.len() > 1 && tag.starts_with(item))
}

#[cfg(test)]
mod tests;
