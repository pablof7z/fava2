//! `fava_nip19`: `encode`, `decode` and `Nip19` (`encode_event`, `encode_pubkey`).
//!
//! `Nprofile`, `Nevent` and `Naddr` have named fields in Rust, so they are struct literals
//! (`Nip19::Nprofile { public_key: $bob, relays: [..] }`, A11); the other variants are calls.

use fava_nip19::{Nip19, decode, encode};

use super::{native, params};
use crate::convert;
use crate::module::{Failure, Function, Module, TypeBinding};
use crate::value::Value;

pub fn fava_nip19() -> Module {
    Module {
        name: "fava_nip19",
        extensions: Vec::new(),
        types: vec![TypeBinding {
            name: "Nip19",
            widget: None,
            functions: vec![
                Function::sync(
                    "encode_event",
                    None,
                    params![
                        ("event", "&Event"),
                        ("relays", "impl IntoIterator<Item = R>")
                    ],
                    "pub fn encode_event<R: Into<String>>(event: &Event, relays: impl IntoIterator<Item = R>) -> Result<String, Error>",
                    "An naddr for an addressable event (kind 30000 to 39999), an nevent for any other, with the relay hints in order.",
                    |call| {
                        let relays =
                            call.convert(1, |value| convert::list(value, convert::text))?;
                        Nip19::encode_event(call.event(0)?, relays)
                            .map(Value::Text)
                            .map_err(|error| Failure::Call(error.to_string()))
                    },
                ),
                Function::sync(
                    "encode_pubkey",
                    None,
                    params![
                        ("public_key", "&PublicKey"),
                        ("relays", "impl IntoIterator<Item = R>")
                    ],
                    "pub fn encode_pubkey<R: Into<String>>(public_key: &PublicKey, relays: impl IntoIterator<Item = R>) -> Result<String, Error>",
                    "An npub for a public key with no relay hints, an nprofile with them, in order.",
                    |call| {
                        let relays =
                            call.convert(1, |value| convert::list(value, convert::text))?;
                        Nip19::encode_pubkey(&call.public_key(0)?, relays)
                            .map(Value::Text)
                            .map_err(|error| Failure::Call(error.to_string()))
                    },
                ),
                Function::sync(
                    "Npub",
                    None,
                    params![("public_key", "PublicKey")],
                    "Npub(public_key: PublicKey)",
                    "A public key, encoded as npub.",
                    |call| Ok(native!(Nip19, Nip19::Npub(call.public_key(0)?))),
                ),
                Function::sync(
                    "Nsec",
                    None,
                    params![("private_key", "[u8; 32]")],
                    "Nsec(private_key: [u8; 32])",
                    "A private key given as hex or nsec, encoded as nsec.",
                    |call| {
                        let bytes =
                            call.convert(0, |value| convert::private_key(&convert::text(value)?))?;
                        Ok(native!(Nip19, Nip19::Nsec(bytes)))
                    },
                ),
                Function::sync(
                    "Note",
                    None,
                    params![("id", "EventId")],
                    "Note(id: EventId)",
                    "An event id, encoded as note.",
                    |call| Ok(native!(Nip19, Nip19::Note(call.event_id(0)?))),
                ),
                Function::record(
                    "Nprofile",
                    params![("public_key", "PublicKey"), ("relays", "Vec<String>")],
                    "Nprofile { public_key: PublicKey, relays: Vec<String> }",
                    "A public key and relay hints, encoded as nprofile.",
                    |call| {
                        let relays =
                            call.convert(1, |value| convert::list(value, convert::text))?;
                        Ok(native!(
                            Nip19,
                            Nip19::Nprofile {
                                public_key: call.public_key(0)?,
                                relays
                            }
                        ))
                    },
                ),
                Function::record(
                    "Nevent",
                    params![
                        ("id", "EventId"),
                        ("relays", "Vec<String>"),
                        ("author", "Option<PublicKey>"),
                        ("kind", "Option<u32>")
                    ],
                    "Nevent { id: EventId, relays: Vec<String>, author: Option<PublicKey>, kind: Option<u32> }",
                    "An event id with relay, author and kind hints (null for none), encoded as nevent.",
                    |call| {
                        let relays =
                            call.convert(1, |value| convert::list(value, convert::text))?;
                        let author =
                            call.convert(2, |value| convert::optional(value, convert::public_key))?;
                        let kind = call
                            .convert(3, |value| convert::optional(value, convert::unsigned_32))?;
                        Ok(native!(
                            Nip19,
                            Nip19::Nevent {
                                id: call.event_id(0)?,
                                relays,
                                author,
                                kind,
                            }
                        ))
                    },
                ),
                Function::record(
                    "Naddr",
                    params![
                        ("identifier", "String"),
                        ("public_key", "PublicKey"),
                        ("kind", "u32"),
                        ("relays", "Vec<String>")
                    ],
                    "Naddr { identifier: String, public_key: PublicKey, kind: u32, relays: Vec<String> }",
                    "An event coordinate and relay hints, encoded as naddr.",
                    |call| {
                        let identifier = call.convert(0, convert::text)?;
                        let kind = call.convert(2, convert::unsigned_32)?;
                        let relays =
                            call.convert(3, |value| convert::list(value, convert::text))?;
                        Ok(native!(
                            Nip19,
                            Nip19::Naddr {
                                identifier,
                                public_key: call.public_key(1)?,
                                kind,
                                relays
                            }
                        ))
                    },
                ),
                Function::sync(
                    "Nrelay",
                    None,
                    params![("relay", "String")],
                    "Nrelay(relay: String)",
                    "A relay address, encoded as the deprecated nrelay.",
                    |call| {
                        let relay = call.convert(0, convert::text)?;
                        Ok(native!(Nip19, Nip19::Nrelay(relay)))
                    },
                ),
            ],
        }],
        functions: vec![
            Function::sync(
                "encode",
                None,
                params![("value", "&Nip19")],
                "pub fn encode(value: &Nip19) -> Result<String, Error>",
                "Encodes a value as lowercase NIP-19 text.",
                |call| {
                    let value = call.convert(0, convert::nip19)?;
                    encode(value)
                        .map(Value::Text)
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
            Function::sync(
                "decode",
                None,
                params![("text", "&str")],
                "pub fn decode(text: &str) -> Result<Nip19, Error>",
                "Decodes NIP-19 text of any of the seven formats.",
                |call| {
                    let text = call.convert(0, convert::text)?;
                    decode(&text)
                        .map(|value| native!(Nip19, value))
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
        ],
    }
}

/// The value as one JSON value in serde's externally tagged form (A68): `{ "Npub": "<hex>" }`,
/// `{ "Nevent": { "id", "relays", "author", "kind" } }`. Keys and ids are hex; an absent
/// `author` or `kind` is `null`.
pub(crate) fn render(value: &Nip19) -> serde_json::Value {
    use serde_json::json;
    let hex = |bytes: &[u8]| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    match value {
        Nip19::Npub(key) => json!({ "Npub": key.to_hex() }),
        Nip19::Nsec(bytes) => json!({ "Nsec": hex(bytes) }),
        Nip19::Note(id) => json!({ "Note": id.to_hex() }),
        Nip19::Nprofile { public_key, relays } => {
            json!({ "Nprofile": { "public_key": public_key.to_hex(), "relays": relays } })
        }
        Nip19::Nevent {
            id,
            relays,
            author,
            kind,
        } => json!({ "Nevent": {
            "id": id.to_hex(),
            "relays": relays,
            "author": author.map(|key| key.to_hex()),
            "kind": kind,
        } }),
        Nip19::Naddr {
            identifier,
            public_key,
            kind,
            relays,
        } => json!({ "Naddr": {
            "identifier": identifier,
            "public_key": public_key.to_hex(),
            "kind": kind,
            "relays": relays,
        } }),
        Nip19::Nrelay(relay) => json!({ "Nrelay": relay }),
    }
}
