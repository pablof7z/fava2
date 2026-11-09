//! `fava_primitives`: `PublicKey` and `Event`.

use fava_primitives::{Decrypted, authors, event_ids, hashtags, identifier, ids, public_keys};

use super::{params, this};
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::Mapping;
use crate::value::{AppObject, Native, Value};

pub fn fava_primitives() -> Module {
    Module {
        name: "fava_primitives",
        extensions: Vec::new(),
        types: vec![
            public_key_type(),
            event_type(),
            TypeBinding::new("Decrypted", Vec::new()),
        ],
        functions: mappings(),
    }
}

pub(super) struct DecryptedObject(pub(super) Decrypted);

pub(super) fn decrypted(value: Decrypted) -> Value {
    super::objects::app(DecryptedObject(value))
}

impl AppObject for DecryptedObject {
    fn type_name(&self) -> &'static str {
        "Decrypted"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::json!({ "event": self.0.event, "plaintext": self.0.plaintext })
    }

    fn field(&self, name: &str) -> Option<Value> {
        (name == "event").then(|| Value::Native(Native::Event(Box::new(self.0.event.clone()))))
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn public_key_type() -> TypeBinding {
    TypeBinding {
        name: "PublicKey",
        widget: None,
        functions: vec![Function::sync(
            "to_hex",
            Some(Receiver::Ref),
            params![],
            "pub fn to_hex(&self) -> String",
            "The key as 64 lowercase hexadecimal digits.",
            |call| Ok(Value::Text(this!(call, PublicKey).to_hex())),
        )],
    }
}

/// The functions from an event to the values it names, for `flat_map`. `coordinates`
/// waits for a REPL `Coordinate` value.
fn mappings() -> Vec<Function> {
    vec![
        Function::mapping(
            "ids",
            params![("event", "&Event")],
            "pub fn ids(event: &Event) -> [EventId; 1]",
            "The event's own id. Passed by name to `flat_map`: `$fava.subscribe($f).flat_map(ids)`.",
            Mapping::ids(ids),
        ),
        Function::mapping(
            "authors",
            params![("event", "&Event")],
            "pub fn authors(event: &Event) -> [PublicKey; 1]",
            "The event's author. Passed by name to `flat_map`.",
            Mapping::keys(authors),
        ),
        Function::mapping(
            "event_ids",
            params![("event", "&Event")],
            "pub fn event_ids(event: &Event) -> Vec<EventId>",
            "The event ids of the event's `e` rows, whatever its kind. Passed by name to `flat_map`.",
            Mapping::ids(event_ids),
        ),
        Function::mapping(
            "public_keys",
            params![("event", "&Event")],
            "pub fn public_keys(event: &Event) -> Vec<PublicKey>",
            "The public keys of the event's `p` rows, whatever its kind. Passed by name to `flat_map`: `$fava.subscribe($f).flat_map(public_keys)`.",
            Mapping::keys(public_keys),
        ),
        Function::mapping(
            "identifier",
            params![("event", "&Event")],
            "pub fn identifier(event: &Event) -> Option<String>",
            "The value of the event's first `d` row, if it has one. Passed by name to `flat_map`.",
            Mapping::texts(identifier),
        ),
        Function::mapping(
            "hashtags",
            params![("event", "&Event")],
            "pub fn hashtags(event: &Event) -> Vec<String>",
            "The values of the event's `t` rows, whatever its kind. Passed by name to `flat_map`, for a filter's `#t` field: `$fava.subscribe($f).flat_map(hashtags)`.",
            Mapping::texts(hashtags),
        ),
    ]
}

fn event_type() -> TypeBinding {
    TypeBinding {
        name: "Event",
        widget: None,
        functions: vec![
            Function::sync(
                "verify",
                Some(Receiver::Ref),
                params![],
                "pub fn verify(&self) -> Result<(), VerifyError>",
                "Checks that id is the hash of the fields and that sig is the author's signature over it.",
                |call| {
                    this!(call, Event)
                        .verify()
                        .map(|()| Value::Null)
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "compute_id",
                Some(Receiver::Ref),
                params![],
                "pub fn compute_id(&self) -> EventId",
                "The id the fields hash to.",
                |call| Ok(Value::Text(this!(call, Event).compute_id().to_hex())),
            ),
            Function::sync(
                "coordinate",
                Some(Receiver::Ref),
                params![],
                "pub fn coordinate(&self) -> Option<Coordinate>",
                "The replaceable or addressable coordinate this event belongs to.",
                |call| {
                    Ok(this!(call, Event)
                        .coordinate()
                        .map_or(Value::Null, |coordinate| {
                            Value::Text(coordinate.to_string())
                        }))
                },
            ),
        ],
    }
}
