//! `fava_primitives`: `PublicKey` and `Event`.

use super::{params, this};
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::Mapping;
use crate::value::Value;

pub fn fava_primitives() -> Module {
    Module {
        name: "fava_primitives",
        types: vec![public_key_type(), event_type(), tags_type()],
        functions: Vec::new(),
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

/// `Tags`' kind-agnostic readers, named for `flat_map`: each is applied to the event's tags.
fn tags_type() -> TypeBinding {
    TypeBinding {
        name: "Tags",
        widget: None,
        functions: vec![
            Function::mapping(
                "public_keys",
                params![("tags", "&Tags")],
                "pub fn public_keys(&self) -> impl Iterator<Item = PublicKey> + '_",
                "The public keys of the event's `p` rows, whatever its kind. Passed by name to `flat_map`: `$fava.subscribe($f).flat_map(Tags::public_keys)`.",
                Mapping::Keys(|event| event.tags.public_keys().collect()),
            ),
            Function::mapping(
                "event_ids",
                params![("tags", "&Tags")],
                "pub fn event_ids(&self) -> impl Iterator<Item = EventId> + '_",
                "The event ids of the event's `e` rows, whatever its kind. Passed by name to `flat_map`.",
                Mapping::Ids(|event| event.tags.event_ids().collect()),
            ),
            Function::mapping(
                "identifier",
                params![("tags", "&Tags")],
                "pub fn identifier(&self) -> Option<String>",
                "The value of the event's first `d` row, if it has one. Passed by name to `flat_map`.",
                Mapping::Texts(|event| event.tags.identifier().into_iter().collect()),
            ),
        ],
    }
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
