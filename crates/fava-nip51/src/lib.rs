//! The NIP-51 list primitive: public items in an event's tags, encrypted items in its content.
#![doc = include_str!("../README.md")]

use std::fmt;
use std::sync::Arc;

use fava_event_builder::{BuildError, Draft, EventBuilder};
use fava_primitives::{Event, Tag};
use fava_signer::{Encryption, Signer, SignerError};
use serde_json::Value;

/// A list of any kind: an event draft whose tags are the public items and whose content holds
/// the encrypted ones.
///
/// Public edits apply to the draft at once. Encrypted edits wait for [`List::finalize`], the one
/// asynchronous step, which needs the author's signer.
#[derive(Clone, Debug, Default)]
pub struct List {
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

/// The list to edit from an existing event: its kind, tags and content, with the author, creation
/// time, id and signature unset.
impl From<&Event> for List {
    fn from(event: &Event) -> Self {
        Self {
            builder: EventBuilder::from(event),
            edits: Vec::new(),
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

    /// Adds `tag` to the public items, or to the encrypted ones when `encrypted`, unless an item
    /// of that section already matches it. Items match when the values of one start with all the
    /// values of the other.
    pub fn add_item(mut self, tag: Tag, encrypted: bool) -> Self {
        if encrypted {
            self.edits.push(Edit::Add(tag));
        } else if !self.builder.tags().iter().any(|item| matches(item, &tag)) {
            self.builder = self.builder.tag(tag);
        }
        self
    }

    /// Removes every item of the public section, or of the encrypted one when `encrypted`, that
    /// matches `tag`. The other section is not touched, and a public removal does not read the
    /// content.
    pub fn remove_item(mut self, tag: Tag, encrypted: bool) -> Self {
        if encrypted {
            self.edits.push(Edit::Remove(tag));
        } else {
            self.builder = self.builder.retain_tags(|item| !matches(item, &tag));
        }
        self
    }

    /// Builds the unsigned event, authored by the signer's public key (a preset `pubkey` wins).
    ///
    /// With encrypted edits it decrypts the content when there is any, applies the edits in call
    /// order, encrypts the result with NIP-44 and sets it as the content. The signer is refused
    /// before it is asked anything when it lacks an encryption part the work needs. The list is
    /// borrowed, so a refusal leaves it editable.
    pub async fn finalize(&self, signer: Option<&Arc<dyn Signer>>) -> Result<Event, Error> {
        let signer = signer.ok_or(Error::NoSigner)?;
        let mut builder = self.builder.clone();
        if !self.edits.is_empty() {
            let write = signer.nip44().ok_or(Error::NoEncryption)?;
            let mut entries = read_entries(builder.content(), signer).await?;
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
            builder = builder.set_content(content);
        }
        Ok(builder.finalize(signer.public_key())?)
    }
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

/// Why a list could not be finalized or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// There is no signer to finalize with or to read encrypted items.
    NoSigner,
    /// The signer lacks the encryption the content needs: NIP-44 to write, and NIP-04 to read
    /// an old list.
    NoEncryption,
    /// The signer refused, or the text does not decrypt.
    Signer(SignerError),
    /// The decrypted text is not a JSON array.
    Content,
    /// The draft cannot be finalized.
    Build(BuildError),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSigner => formatter.write_str("no signer for the list"),
            Self::NoEncryption => formatter.write_str("the signer lacks the encryption needed"),
            Self::Signer(error) => error.fmt(formatter),
            Self::Content => formatter.write_str("the encrypted content is not a JSON array"),
            Self::Build(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for Error {}

impl From<SignerError> for Error {
    fn from(error: SignerError) -> Self {
        Self::Signer(error)
    }
}

impl From<BuildError> for Error {
    fn from(error: BuildError) -> Self {
        Self::Build(error)
    }
}

#[cfg(test)]
mod tests;
