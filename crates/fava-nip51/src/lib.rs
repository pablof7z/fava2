//! The NIP-51 list primitive: public items in an event's tags, encrypted items in its content.
#![doc = include_str!("../README.md")]

use std::fmt;
use std::sync::Arc;

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{Event, Tag};
use fava_signer::{Encryption, Signer, SignerError};
use serde_json::Value;

/// A list of any kind: an event draft whose tags are the public items and whose content holds
/// the encrypted ones, already encrypted.
///
/// Public edits apply to the draft at once. A private edit returns a [`PendingList`], which
/// [`PendingList::encrypt`] turns back into a `List`. A `List` converts into an
/// [`EventBuilder`], so `fava.publish(list)` publishes it; its content is kept as it is.
///
/// ```
/// # use fava_event_builder::{Publishable, Draft};
/// # use fava_primitives::{PublicKey, Tag};
/// let list = fava_nip51::List::new()
///     .kind(10000)
///     .add_item(Tag::public_key(PublicKey::from_byte_array([1; 32])));
/// let publishable = Publishable::from(list);
/// ```
#[derive(Clone, Debug, Default)]
pub struct List {
    builder: EventBuilder,
}

/// A list with private edits not yet encrypted. It takes every edit a [`List`] takes, and the
/// event-builder setters through [`Draft`], but it is not an event builder: it cannot be
/// published or signed until [`PendingList::encrypt`] returns the `List`.
///
/// ```compile_fail
/// # use fava_event_builder::{Publishable, Draft};
/// # use fava_primitives::{PublicKey, Tag};
/// let pending = fava_nip51::List::new()
///     .kind(10000)
///     .add_private_item(Tag::public_key(PublicKey::from_byte_array([1; 32])));
/// let publishable = Publishable::from(pending);
/// ```
#[derive(Clone, Debug)]
pub struct PendingList {
    builder: EventBuilder,
    edits: Vec<Edit>,
}

#[derive(Clone, Debug)]
enum Edit {
    Add(Tag),
    Remove(Tag),
}

impl Draft for List {
    fn draft(&mut self) -> &mut EventBuilder {
        &mut self.builder
    }

    fn draft_ref(&self) -> &EventBuilder {
        &self.builder
    }
}

impl Draft for PendingList {
    fn draft(&mut self) -> &mut EventBuilder {
        &mut self.builder
    }

    fn draft_ref(&self) -> &EventBuilder {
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

/// The list to edit from an existing event: its kind, tags and content, with the author, creation
/// time, id and signature unset.
impl From<&Event> for List {
    fn from(event: &Event) -> Self {
        Self {
            builder: EventBuilder::from(event),
        }
    }
}

impl From<Event> for List {
    fn from(event: Event) -> Self {
        Self::from(&event)
    }
}

impl List {
    /// Starts an empty list. Set its kind with [`Draft::kind`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `tag` to the public items unless one already matches it. Items match when the values
    /// of one start with all the values of the other.
    pub fn add_item(self, tag: Tag) -> Self {
        Self {
            builder: add_public(self.builder, tag),
        }
    }

    /// Removes every public item that matches `tag`. The content is not read.
    pub fn remove_item(self, tag: Tag) -> Self {
        Self {
            builder: remove_public(self.builder, tag),
        }
    }

    /// Adds `tag` to the encrypted items, unless one already matches it, when the list is
    /// encrypted.
    pub fn add_private_item(self, tag: Tag) -> PendingList {
        self.pending().add_private_item(tag)
    }

    /// Removes every encrypted item that matches `tag` when the list is encrypted.
    pub fn remove_private_item(self, tag: Tag) -> PendingList {
        self.pending().remove_private_item(tag)
    }

    fn pending(self) -> PendingList {
        PendingList {
            builder: self.builder,
            edits: Vec::new(),
        }
    }
}

impl PendingList {
    /// [`List::add_item`]: applied to the public items at once.
    pub fn add_item(mut self, tag: Tag) -> Self {
        self.builder = add_public(self.builder, tag);
        self
    }

    /// [`List::remove_item`]: applied to the public items at once.
    pub fn remove_item(mut self, tag: Tag) -> Self {
        self.builder = remove_public(self.builder, tag);
        self
    }

    /// [`List::add_private_item`], after the private edits already chained.
    pub fn add_private_item(mut self, tag: Tag) -> Self {
        self.edits.push(Edit::Add(tag));
        self
    }

    /// [`List::remove_private_item`], after the private edits already chained.
    pub fn remove_private_item(mut self, tag: Tag) -> Self {
        self.edits.push(Edit::Remove(tag));
        self
    }

    /// The list with its private edits applied: it decrypts the content when there is any,
    /// applies the edits in call order and encrypts the result with NIP-44 to the signer's own
    /// key. When no encrypted item is left the content is empty. The signer's key becomes the
    /// list's author, replacing any preset one: the encrypted items are the author's, so a publish
    /// as another session fails with that session's signer mismatch.
    ///
    /// The signer is refused before it is asked anything when it lacks an encryption part the work
    /// needs. The pending list is borrowed, so a refusal leaves it editable.
    pub async fn encrypt(&self, signer: &Arc<dyn Signer>) -> Result<List, Error> {
        let write = signer.nip44().ok_or(Error::NoEncryption)?;
        let mut entries = read_entries(self.builder.content(), signer).await?;
        for edit in &self.edits {
            match edit {
                Edit::Add(tag) => {
                    if !entries.iter().any(|entry| entry_matches(entry, tag)) {
                        entries.push(Value::from(tag.as_slice()));
                    }
                }
                Edit::Remove(tag) => entries.retain(|entry| !entry_matches(entry, tag)),
            }
        }
        let content = if entries.is_empty() {
            String::new()
        } else {
            write
                .encrypt(signer.public_key(), &Value::Array(entries).to_string())
                .await?
        };
        Ok(List {
            builder: self
                .builder
                .clone()
                .set_content(content)
                .pubkey(signer.public_key()),
        })
    }
}

fn add_public(builder: EventBuilder, tag: Tag) -> EventBuilder {
    if builder.tags().iter().any(|item| matches(item, &tag)) {
        builder
    } else {
        builder.tag(tag)
    }
}

fn remove_public(builder: EventBuilder, tag: Tag) -> EventBuilder {
    builder.retain_tags(|item| !matches(item, &tag))
}

/// The encrypted items of `event`, decrypted with `signer`: an empty vector for empty content,
/// which needs no signer. The content is read as NIP-04 when it contains `?iv=` and as NIP-44
/// otherwise. A row that is not an array of strings is skipped.
pub async fn private_items(
    event: &Event,
    signer: Option<&Arc<dyn Signer>>,
) -> Result<Vec<Tag>, Error> {
    if event.content.is_empty() {
        return Ok(Vec::new());
    }
    let signer = signer.ok_or(Error::NoSigner)?;
    let entries = read_entries(&event.content, signer).await?;
    Ok(entries.iter().filter_map(entry_tag).collect())
}

/// The JSON rows of the encrypted section; empty content has none.
async fn read_entries(content: &str, signer: &Arc<dyn Signer>) -> Result<Vec<Value>, Error> {
    if content.is_empty() {
        return Ok(Vec::new());
    }
    let read: &dyn Encryption = if content.contains("?iv=") {
        signer.nip04()
    } else {
        signer.nip44()
    }
    .ok_or(Error::NoEncryption)?;
    let text = read.decrypt(signer.public_key(), content).await?;
    match serde_json::from_str(&text) {
        Ok(Value::Array(entries)) => Ok(entries),
        _ => Err(Error::Content),
    }
}

/// The tag a row holds, `None` for a row that is not a non-empty array of strings.
fn entry_tag(entry: &Value) -> Option<Tag> {
    let values = entry.as_array()?;
    let strings: Option<Vec<&str>> = values.iter().map(Value::as_str).collect();
    Tag::parse(strings?).ok()
}

fn entry_matches(entry: &Value, tag: &Tag) -> bool {
    entry_tag(entry).is_some_and(|item| matches(&item, tag))
}

/// One matching rule for both sections: the values of one start with all the values of the other.
/// A row that is only a tag name, such as a stray `["p"]`, is not an item of that name: it matches
/// only an identical tag, so it neither blocks an add nor goes with a removal.
fn matches(item: &Tag, tag: &Tag) -> bool {
    let (item, tag) = (item.as_slice(), tag.as_slice());
    item.starts_with(tag) || (item.len() > 1 && tag.starts_with(item))
}

/// Why a list could not be encrypted or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// There is no signer to read encrypted items.
    NoSigner,
    /// The signer lacks the encryption the content needs: NIP-44 to write, and NIP-04 to read
    /// an old list.
    NoEncryption,
    /// The signer refused, or the text does not decrypt.
    Signer(SignerError),
    /// The decrypted text is not a JSON array.
    Content,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSigner => formatter.write_str("no signer for the list"),
            Self::NoEncryption => formatter.write_str("the signer lacks the encryption needed"),
            Self::Signer(error) => error.fmt(formatter),
            Self::Content => formatter.write_str("the encrypted content is not a JSON array"),
        }
    }
}

impl std::error::Error for Error {}

impl From<SignerError> for Error {
    fn from(error: SignerError) -> Self {
        Self::Signer(error)
    }
}

#[cfg(test)]
mod tests;
