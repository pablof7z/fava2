//! `npub` and `nsec` text forms, for an app to show or accept. They never appear on the wire.

use bech32::{Bech32, Hrp};

use crate::{ParseError, PublicKey};

impl PublicKey {
    /// The `npub1...` text form.
    pub fn to_npub(&self) -> String {
        encode("npub", self.as_bytes())
    }

    /// Reads an `npub1...` text form.
    pub fn from_npub(text: &str) -> Result<Self, ParseError> {
        decode("npub", text).map(Self::from_byte_array)
    }
}

/// The `nsec1...` text form of a secret key's bytes.
pub fn encode_nsec(secret: &[u8; 32]) -> String {
    encode("nsec", secret)
}

/// The secret key bytes of an `nsec1...` text form.
pub fn decode_nsec(text: &str) -> Result<[u8; 32], ParseError> {
    decode("nsec", text)
}

fn encode(prefix: &str, bytes: &[u8; 32]) -> String {
    let prefix = Hrp::parse(prefix).expect("a fixed prefix is a valid bech32 prefix");
    bech32::encode::<Bech32>(prefix, bytes).expect("32 bytes fit in a bech32 string")
}

fn decode(prefix: &str, text: &str) -> Result<[u8; 32], ParseError> {
    let (found, data) =
        bech32::decode(text).map_err(|_| ParseError::new("bech32 text is malformed"))?;
    if found.as_str() != prefix {
        return Err(ParseError::new("bech32 text has the wrong prefix"));
    }
    data.try_into()
        .map_err(|_| ParseError::new("bech32 payload is not 32 bytes"))
}
