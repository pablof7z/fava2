#![doc = include_str!("../README.md")]

use std::fmt;

use bech32::{Bech32, Checksum, Hrp, primitives::decode::CheckedHrpstring};
use fava_primitives::{Event, EventId, PublicKey, is_addressable};

mod references;
pub use references::{Nip27Reference, Nip27Target, nip27_references};

#[cfg(feature = "uniffi")]
mod uniffi;

/// A decoded NIP-19 value. Relay hints keep their original spelling and order.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
pub enum Nip19 {
    /// A decoded public key, encoded as `npub` in Bech32 text.
    Npub(PublicKey),
    /// Decoded private key bytes, encoded as `nsec` in Bech32 text.
    /// This codec does not check curve validity.
    Nsec([u8; 32]),
    /// An event id (`note`).
    Note(EventId),
    /// A public key and relay hints (`nprofile`).
    Nprofile {
        public_key: PublicKey,
        relays: Vec<String>,
    },
    /// An event id with optional relay, author and kind hints (`nevent`).
    Nevent {
        id: EventId,
        relays: Vec<String>,
        author: Option<PublicKey>,
        kind: Option<u32>,
    },
    /// An event coordinate and relay hints (`naddr`).
    Naddr {
        identifier: String,
        public_key: PublicKey,
        kind: u32,
        relays: Vec<String>,
    },
    /// A relay address (`nrelay`, deprecated by NIP-19).
    Nrelay(String),
}

/// Why a NIP-19 value could not be encoded or decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Swift's own `Error` protocol takes the name `Error`.
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    uniffi(name = "Nip19Error")
)]
pub struct Error(&'static str);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for Error {}

// NIP-19 uses the Bech32 algorithm without the dependency's 1023-character code limit.
// The protocol recommends, but does not require, a 5000-character application limit.
enum Nip19Checksum {}

impl Checksum for Nip19Checksum {
    type MidstateRepr = <Bech32 as Checksum>::MidstateRepr;
    type CorrectionField = <Bech32 as Checksum>::CorrectionField;

    const ROOT_GENERATOR: Self::CorrectionField = Bech32::ROOT_GENERATOR;
    const ROOT_EXPONENTS: std::ops::RangeInclusive<usize> = Bech32::ROOT_EXPONENTS;
    const CODE_LENGTH: usize = usize::MAX;
    const CHECKSUM_LENGTH: usize = Bech32::CHECKSUM_LENGTH;
    const GENERATOR_SH: [Self::MidstateRepr; 5] = Bech32::GENERATOR_SH;
    const TARGET_RESIDUE: Self::MidstateRepr = Bech32::TARGET_RESIDUE;
}

/// Encodes a value as lowercase NIP-19 text.
///
/// Fails if a structured value contains a field longer than the TLV format's 255 bytes.
pub fn encode(value: &Nip19) -> Result<String, Error> {
    let mut payload = Vec::new();
    let prefix = match value {
        Nip19::Npub(key) => {
            payload.extend_from_slice(key.as_bytes());
            "npub"
        }
        Nip19::Nsec(private_key) => {
            payload.extend_from_slice(private_key);
            "nsec"
        }
        Nip19::Note(id) => {
            payload.extend_from_slice(id.as_bytes());
            "note"
        }
        Nip19::Nprofile { public_key, relays } => {
            push_tlv(&mut payload, 0, public_key.as_bytes())?;
            push_relays(&mut payload, relays)?;
            "nprofile"
        }
        Nip19::Nevent {
            id,
            relays,
            author,
            kind,
        } => {
            push_tlv(&mut payload, 0, id.as_bytes())?;
            push_relays(&mut payload, relays)?;
            if let Some(author) = author {
                push_tlv(&mut payload, 2, author.as_bytes())?;
            }
            if let Some(kind) = kind {
                push_tlv(&mut payload, 3, &kind.to_be_bytes())?;
            }
            "nevent"
        }
        Nip19::Naddr {
            identifier,
            public_key,
            kind,
            relays,
        } => {
            push_tlv(&mut payload, 0, identifier.as_bytes())?;
            push_relays(&mut payload, relays)?;
            push_tlv(&mut payload, 2, public_key.as_bytes())?;
            push_tlv(&mut payload, 3, &kind.to_be_bytes())?;
            "naddr"
        }
        Nip19::Nrelay(relay) => {
            push_tlv(&mut payload, 0, relay.as_bytes())?;
            "nrelay"
        }
    };
    let prefix = Hrp::parse(prefix).expect("NIP-19 prefixes are valid Bech32 prefixes");
    bech32::encode::<Nip19Checksum>(prefix, &payload)
        .map_err(|_| Error("NIP-19 value could not be encoded"))
}

impl Nip19 {
    /// Encodes an event as a shareable reference: `naddr` for an addressable kind (30000 to
    /// 39999), built from its coordinate, and `nevent` for every other kind, built from its id,
    /// author and kind. `relays` are the hints, kept in the order given.
    ///
    /// An addressable event without a `d` tag has the empty identifier, as NIP-01 reads it. Fails
    /// if a relay hint or the identifier is longer than the TLV format's 255 bytes.
    pub fn encode_event<R: Into<String>>(
        event: &Event,
        relays: impl IntoIterator<Item = R>,
    ) -> Result<String, Error> {
        let relays = relays.into_iter().map(Into::into).collect();
        let value = match is_addressable(event.kind)
            .then(|| event.coordinate())
            .flatten()
        {
            Some(coordinate) => Nip19::Naddr {
                identifier: coordinate.identifier,
                public_key: coordinate.public_key,
                kind: u32::from(coordinate.kind),
                relays,
            },
            None => Nip19::Nevent {
                id: event.id,
                relays,
                author: Some(event.pubkey),
                kind: Some(u32::from(event.kind)),
            },
        };
        encode(&value)
    }

    /// Encodes a public key as a shareable reference: `npub` when `relays` is empty, `nprofile`
    /// carrying the hints, in the order given, otherwise.
    ///
    /// Fails if a relay hint is longer than the TLV format's 255 bytes.
    pub fn encode_pubkey<R: Into<String>>(
        public_key: &PublicKey,
        relays: impl IntoIterator<Item = R>,
    ) -> Result<String, Error> {
        let relays: Vec<String> = relays.into_iter().map(Into::into).collect();
        let value = if relays.is_empty() {
            Nip19::Npub(*public_key)
        } else {
            Nip19::Nprofile {
                public_key: *public_key,
                relays,
            }
        };
        encode(&value)
    }
}

/// Decodes NIP-19 text, checking the original Bech32 checksum and payload structure.
/// Unknown TLV fields are ignored; the first occurrence of each singular field is used.
pub fn decode(text: &str) -> Result<Nip19, Error> {
    let checked = CheckedHrpstring::new::<Nip19Checksum>(text)
        .map_err(|_| Error("NIP-19 text has invalid Bech32 encoding or checksum"))?;
    checked
        .validate_segwit_padding()
        .map_err(|_| Error("NIP-19 text has invalid Bech32 padding"))?;
    let bytes: Vec<u8> = checked.byte_iter().collect();
    match checked.hrp().as_str().to_ascii_lowercase().as_str() {
        "npub" => Ok(Nip19::Npub(PublicKey::from_byte_array(bytes32(&bytes)?))),
        "nsec" => Ok(Nip19::Nsec(bytes32(&bytes)?)),
        "note" => Ok(Nip19::Note(EventId::from_byte_array(bytes32(&bytes)?))),
        prefix @ ("nprofile" | "nevent" | "naddr" | "nrelay") => decode_tlv(prefix, &bytes),
        _ => Err(Error("unknown NIP-19 prefix")),
    }
}

fn push_tlv(payload: &mut Vec<u8>, kind: u8, value: &[u8]) -> Result<(), Error> {
    let length =
        u8::try_from(value.len()).map_err(|_| Error("NIP-19 TLV field exceeds 255 bytes"))?;
    payload.extend_from_slice(&[kind, length]);
    payload.extend_from_slice(value);
    Ok(())
}

fn push_relays(payload: &mut Vec<u8>, relays: &[String]) -> Result<(), Error> {
    for relay in relays {
        push_tlv(payload, 1, relay.as_bytes())?;
    }
    Ok(())
}

fn bytes32(bytes: &[u8]) -> Result<[u8; 32], Error> {
    bytes
        .try_into()
        .map_err(|_| Error("NIP-19 key or id is not 32 bytes"))
}

fn text(bytes: &[u8]) -> Result<String, Error> {
    String::from_utf8(bytes.to_vec()).map_err(|_| Error("NIP-19 text field is not UTF-8"))
}

fn decode_tlv(prefix: &str, mut bytes: &[u8]) -> Result<Nip19, Error> {
    let mut special = None;
    let mut relays = Vec::new();
    let mut author = None;
    let mut kind = None;
    while !bytes.is_empty() {
        let [field, length, rest @ ..] = bytes else {
            return Err(Error("NIP-19 TLV header is truncated"));
        };
        let length = usize::from(*length);
        if rest.len() < length {
            return Err(Error("NIP-19 TLV value is truncated"));
        }
        let value = &rest[..length];
        bytes = &rest[length..];
        match *field {
            0 if special.is_none() => special = Some(value),
            1 if matches!(prefix, "nprofile" | "nevent" | "naddr") => {
                relays.push(text(value)?);
            }
            2 if matches!(prefix, "nevent" | "naddr") && author.is_none() => {
                author = Some(PublicKey::from_byte_array(bytes32(value)?));
            }
            3 if matches!(prefix, "nevent" | "naddr") && kind.is_none() => {
                kind = Some(u32::from_be_bytes(value.try_into().map_err(|_| {
                    Error("NIP-19 kind is not a four-byte unsigned integer")
                })?));
            }
            _ => {}
        }
    }
    let special = special.ok_or(Error("NIP-19 value has no required type-0 field"))?;
    match prefix {
        "nprofile" => Ok(Nip19::Nprofile {
            public_key: PublicKey::from_byte_array(bytes32(special)?),
            relays,
        }),
        "nevent" => Ok(Nip19::Nevent {
            id: EventId::from_byte_array(bytes32(special)?),
            relays,
            author,
            kind,
        }),
        "naddr" => Ok(Nip19::Naddr {
            identifier: text(special)?,
            public_key: author.ok_or(Error("NIP-19 address has no author"))?,
            kind: kind.ok_or(Error("NIP-19 address has no kind"))?,
            relays,
        }),
        "nrelay" => Ok(Nip19::Nrelay(text(special)?)),
        _ => unreachable!("only TLV prefixes reach this decoder"),
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
