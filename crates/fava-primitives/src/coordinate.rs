use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{ParseError, PublicKey};

/// The address of a replaceable or addressable event: `<kind>:<pubkey>:<d identifier>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]
pub struct Coordinate {
    /// The event kind.
    pub kind: u16,
    /// The author.
    pub public_key: PublicKey,
    /// The `d` tag value; empty for a replaceable kind.
    pub identifier: String,
}

impl Coordinate {
    /// A coordinate with an empty identifier.
    pub fn new(kind: u16, public_key: PublicKey) -> Self {
        Self {
            kind,
            public_key,
            identifier: String::new(),
        }
    }

    /// Sets the `d` identifier.
    #[must_use]
    pub fn identifier(mut self, identifier: impl Into<String>) -> Self {
        self.identifier = identifier.into();
        self
    }
}

impl fmt::Display for Coordinate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}:{}",
            self.kind, self.public_key, self.identifier
        )
    }
}

impl FromStr for Coordinate {
    type Err = ParseError;

    /// Splits into at most three parts, so the identifier may contain colons.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut parts = text.splitn(3, ':');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(kind), Some(public_key), Some(identifier)) => Ok(Self {
                kind: kind
                    .parse()
                    .map_err(|_| ParseError::new("kind is not a number from 0 to 65535"))?,
                public_key: PublicKey::from_hex(public_key)?,
                identifier: identifier.to_owned(),
            }),
            _ => Err(ParseError::new("coordinate is not kind:pubkey:identifier")),
        }
    }
}
