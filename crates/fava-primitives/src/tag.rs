use std::cmp::Ordering;
use std::fmt;
use std::ops::{Deref, DerefMut, Index};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Coordinate, EventId, ParseError, PublicKey, RelayUrl, Timestamp};

/// A tag name that is one ASCII letter, the only kind a filter can select on.
///
/// Orders by letter, lowercase before the same uppercase letter.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SingleLetterTag(u8);

macro_rules! letters {
    ($($lower:ident $upper:ident $byte:literal),*) => {
        impl SingleLetterTag {
            $(
                /// The lowercase letter.
                pub const $lower: Self = Self($byte);
                /// The uppercase letter.
                pub const $upper: Self = Self($byte.to_ascii_uppercase());
            )*
        }
    };
}

letters!(
    LOWERCASE_A UPPERCASE_A b'a', LOWERCASE_D UPPERCASE_D b'd', LOWERCASE_E UPPERCASE_E b'e',
    LOWERCASE_P UPPERCASE_P b'p', LOWERCASE_R UPPERCASE_R b'r', LOWERCASE_T UPPERCASE_T b't'
);

impl SingleLetterTag {
    /// The tag for an ASCII letter.
    pub fn from_char(letter: char) -> Result<Self, ParseError> {
        if letter.is_ascii_alphabetic() {
            Ok(Self(letter as u8))
        } else {
            Err(ParseError::new("a single-letter tag is one ASCII letter"))
        }
    }

    /// The letter.
    pub const fn as_char(self) -> char {
        self.0 as char
    }

    /// The letter as an ASCII byte.
    pub const fn as_byte(self) -> u8 {
        self.0
    }

    const fn ordering_key(self) -> (u8, bool) {
        (self.0.to_ascii_lowercase(), self.0.is_ascii_uppercase())
    }
}

impl PartialOrd for SingleLetterTag {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SingleLetterTag {
    fn cmp(&self, other: &Self) -> Ordering {
        self.ordering_key().cmp(&other.ordering_key())
    }
}

impl fmt::Debug for SingleLetterTag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "SingleLetterTag({})", self.as_char())
    }
}

impl fmt::Display for SingleLetterTag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.as_char())
    }
}

impl FromStr for SingleLetterTag {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(letter), None) => Self::from_char(letter),
            _ => Err(ParseError::new("a single-letter tag is one ASCII letter")),
        }
    }
}

/// One tag: a non-empty array of strings whose first element is the tag name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tag(Vec<String>);

impl Tag {
    /// Builds a tag from its strings; an empty array is not a tag.
    pub fn parse<I, S>(values: I) -> Result<Self, ParseError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let values: Vec<String> = values.into_iter().map(Into::into).collect();
        if values.is_empty() {
            return Err(ParseError::new("a tag has at least a name"));
        }
        Ok(Self(values))
    }

    /// Builds a tag from a name and its values.
    pub fn custom<K, I, S>(name: K, values: I) -> Self
    where
        K: Into<String>,
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut tag = vec![name.into()];
        tag.extend(values.into_iter().map(Into::into));
        Self(tag)
    }

    /// `["e", "<event id>"]`.
    pub fn event(id: EventId) -> Self {
        Self::custom("e", [id.to_hex()])
    }

    /// `["p", "<public key hex>"]`.
    pub fn public_key(public_key: PublicKey) -> Self {
        Self::custom("p", [public_key.to_hex()])
    }

    /// `["d", "<identifier>"]`.
    pub fn identifier(identifier: impl Into<String>) -> Self {
        Self::custom("d", [identifier.into()])
    }

    /// `["a", "<kind>:<pubkey>:<identifier>"]`, with an optional relay hint.
    pub fn coordinate(coordinate: &Coordinate, relay: Option<&RelayUrl>) -> Self {
        let mut tag = Self::custom("a", [coordinate.to_string()]);
        if let Some(relay) = relay {
            tag.0.push(relay.to_string());
        }
        tag
    }

    /// `["expiration", "<seconds>"]`.
    pub fn expiration(timestamp: Timestamp) -> Self {
        Self::custom("expiration", [timestamp.to_string()])
    }

    /// `["t", "<hashtag>"]` with the hashtag lowercased.
    pub fn hashtag(hashtag: impl AsRef<str>) -> Self {
        Self::custom("t", [hashtag.as_ref().to_lowercase()])
    }

    /// The tag name: its first element.
    pub fn kind(&self) -> &str {
        &self.0[0]
    }

    /// The first value, the element after the name.
    pub fn content(&self) -> Option<&str> {
        self.0.get(1).map(String::as_str)
    }

    /// The name as a single-letter tag, when it is one.
    pub fn single_letter_tag(&self) -> Option<SingleLetterTag> {
        self.kind().parse().ok()
    }

    /// The number of elements, name included. Never zero.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The elements.
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    /// The elements by value.
    pub fn to_vec(self) -> Vec<String> {
        self.0
    }
}

impl Index<usize> for Tag {
    type Output = String;

    fn index(&self, index: usize) -> &String {
        &self.0[index]
    }
}

impl IntoIterator for Tag {
    type Item = String;
    type IntoIter = std::vec::IntoIter<String>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl Serialize for Tag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Tag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let values = Vec::<String>::deserialize(deserializer)?;
        Self::parse(values).map_err(serde::de::Error::custom)
    }
}

/// An event's tags, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Tags(Vec<Tag>);

impl Tags {
    /// No tags.
    pub fn new() -> Self {
        Self::default()
    }

    /// The tags in `list`.
    pub fn from_list(list: Vec<Tag>) -> Self {
        Self(list)
    }

    /// The tags by value.
    pub fn to_vec(self) -> Vec<Tag> {
        self.0
    }

    /// The value of the first `d` tag, when it has one.
    pub fn identifier(&self) -> Option<String> {
        let tag = self.iter().find(|tag| tag.kind() == "d")?;
        tag.content().map(str::to_owned)
    }

    /// The deadline of the first `expiration` tag, when it holds whole seconds.
    pub fn expiration(&self) -> Option<Timestamp> {
        let tag = self.iter().find(|tag| tag.kind() == "expiration")?;
        tag.content()?.parse().ok()
    }

    /// The public keys of `p` tags whose value is hex.
    pub fn public_keys(&self) -> impl Iterator<Item = PublicKey> + '_ {
        self.iter()
            .filter(|tag| tag.kind() == "p")
            .filter_map(|tag| PublicKey::from_hex(tag.content()?).ok())
    }

    /// The event ids of `e` tags whose value is hex.
    pub fn event_ids(&self) -> impl Iterator<Item = EventId> + '_ {
        self.iter()
            .filter(|tag| tag.kind() == "e")
            .filter_map(|tag| EventId::from_hex(tag.content()?).ok())
    }

    /// The coordinates of `a` tags that hold `kind:pubkey:identifier`.
    pub fn coordinates(&self) -> impl Iterator<Item = Coordinate> + '_ {
        self.iter()
            .filter(|tag| tag.kind() == "a")
            .filter_map(|tag| tag.content()?.parse().ok())
    }

    /// The values of `t` tags.
    pub fn hashtags(&self) -> impl Iterator<Item = &str> + '_ {
        self.iter()
            .filter(|tag| tag.kind() == "t")
            .filter_map(Tag::content)
    }
}

impl Deref for Tags {
    type Target = Vec<Tag>;

    fn deref(&self) -> &Vec<Tag> {
        &self.0
    }
}

impl DerefMut for Tags {
    fn deref_mut(&mut self) -> &mut Vec<Tag> {
        &mut self.0
    }
}

impl IntoIterator for Tags {
    type Item = Tag;
    type IntoIter = std::vec::IntoIter<Tag>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl FromIterator<Tag> for Tags {
    fn from_iter<T: IntoIterator<Item = Tag>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}
