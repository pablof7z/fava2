use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use url::Url;

use crate::ParseError;

/// A relay's WebSocket address: a `ws` or `wss` URL.
///
/// Equality, ordering and hashing use the parsed URL, so `wss://a` equals `wss://a/`. The URL
/// keeps the trailing-slash spelling it was parsed from when shown.
#[derive(Clone)]
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    ::uniffi::export(Eq, Hash)
)]
pub struct RelayUrl {
    url: Url,
    trailing_slash: bool,
}

impl RelayUrl {
    /// Parses a `ws` or `wss` URL.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut separators = text.matches("://");
        if let (Some(_), Some(_)) = (separators.next(), separators.next()) {
            return Err(ParseError::new(
                "relay url has more than one scheme separator",
            ));
        }
        let url = Url::parse(text).map_err(|_| ParseError::new("relay url is malformed"))?;
        if !matches!(url.scheme(), "ws" | "wss") {
            return Err(ParseError::new("relay url scheme is not ws or wss"));
        }
        Ok(Self {
            url,
            trailing_slash: text.ends_with('/'),
        })
    }

    /// The URL in the spelling it was parsed from: with a trailing slash only if it had one.
    pub fn as_str(&self) -> &str {
        if self.trailing_slash {
            self.url.as_str()
        } else {
            self.url.as_str().trim_end_matches('/')
        }
    }
}

impl PartialEq for RelayUrl {
    fn eq(&self, other: &Self) -> bool {
        self.url == other.url
    }
}

impl Eq for RelayUrl {}

impl PartialOrd for RelayUrl {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RelayUrl {
    fn cmp(&self, other: &Self) -> Ordering {
        self.url.cmp(&other.url)
    }
}

impl Hash for RelayUrl {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.url.hash(state);
    }
}

impl fmt::Debug for RelayUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("RelayUrl")
            .field(&self.as_str())
            .finish()
    }
}

impl fmt::Display for RelayUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for RelayUrl {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl Serialize for RelayUrl {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RelayUrl {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}
