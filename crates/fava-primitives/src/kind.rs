use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::ParseError;

/// An event kind. It decides whether an event is ordinary, replaceable, ephemeral or addressable.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Kind(u16);

impl Kind {
    /// Kind 0: user metadata.
    pub const METADATA: Self = Self(0);
    /// Kind 1: short text note.
    pub const TEXT_NOTE: Self = Self(1);
    /// Kind 3: contact list.
    pub const CONTACT_LIST: Self = Self(3);
    /// Kind 5: event deletion request.
    pub const EVENT_DELETION: Self = Self(5);
    /// Kind 1111: comment (NIP-22).
    pub const COMMENT: Self = Self(1111);
    /// Kind 10002: relay list metadata.
    pub const RELAY_LIST: Self = Self(10002);

    /// The kind's number.
    pub const fn as_u16(self) -> u16 {
        self.0
    }

    /// Whether a later event of this kind from the same author replaces an earlier one: kinds
    /// 0, 3 and 10000 to 19999. Kind 41 is an ordinary kind.
    pub const fn is_replaceable(self) -> bool {
        matches!(self.0, 0 | 3 | 10_000..=19_999)
    }

    /// Whether relays keep events of this kind only for live subscribers: 20000 to 29999.
    pub const fn is_ephemeral(self) -> bool {
        matches!(self.0, 20_000..=29_999)
    }

    /// Whether events of this kind are replaced per author and `d` tag: 30000 to 39999.
    pub const fn is_addressable(self) -> bool {
        matches!(self.0, 30_000..=39_999)
    }
}

impl From<u16> for Kind {
    fn from(kind: u16) -> Self {
        Self(kind)
    }
}

impl From<Kind> for u16 {
    fn from(kind: Kind) -> Self {
        kind.0
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl fmt::Debug for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Kind({})", self.0)
    }
}

impl FromStr for Kind {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse()
            .map(Self)
            .map_err(|_| ParseError::new("kind is not a number from 0 to 65535"))
    }
}
