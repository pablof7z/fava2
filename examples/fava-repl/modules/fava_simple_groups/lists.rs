use fava_event_builder::EventBuilderExt;
use fava_simple_groups::List;

use crate::bindings::params;
use crate::bindings::primitives::DecryptedObject;
use crate::convert;
use crate::module::{Failure, Function, Receiver, TypeBinding};
use crate::value::{Native, Value};

use super::drafts::{self, Held};
use super::{Group, group};

fn list(value: List) -> Value {
    drafts::held("List", value)
}

pub(super) fn binding() -> TypeBinding {
    let mut functions = drafts::methods(list);
    functions.extend([
        Function::sync("new", None, params![], "pub fn new() -> Self", "Starts an empty kind-10009 saved-group list.", |_| Ok(list(List::new()))),
        Function::sync(
            "from", None, params![("value", "T")], "fn from(value: T) -> Self", "The native From implementation for an Event or a Decrypted event; other rows are preserved.",
            |call| {
                match call.arg(0) {
                    Value::Native(Native::Event(event)) => Ok(list(List::from(event.as_ref()))),
                    value => {
                        let decrypted = convert::app_object::<DecryptedObject>(value, "Event or Decrypted").map_err(Failure::repl)?;
                        Ok(list(List::from(&decrypted.0)))
                    }
                }
            },
        ),
        Function::sync(
            "groups", Some(Receiver::Ref), params![], "pub fn groups(&self) -> Vec<SimpleGroup>", "Reads the public group rows as actual handles.",
            |call| Ok(Value::List(call.app::<Held<List>>()?.value.groups().into_iter().map(group).collect())),
        ),
        Function::sync(
            "private_groups", Some(Receiver::Ref), params![], "pub fn private_groups(&self) -> Option<Vec<SimpleGroup>>", "Reads the encrypted group rows as actual handles, or null when encrypted content is unknown.",
            |call| {
                Ok(match call.app::<Held<List>>()?.value.private_groups() {
                    Some(groups) => Value::List(groups.into_iter().map(group).collect()),
                    None => Value::Null,
                })
            },
        ),
        Function::sync(
            "relays", Some(Receiver::Ref), params![], "pub fn relays(&self) -> Vec<RelayUrl>", "Reads the public relay-browser rows.",
            |call| Ok(Value::List(call.app::<Held<List>>()?.value.relays().into_iter().map(|relay| Value::Text(relay.to_string())).collect())),
        ),
        Function::sync(
            "private_relays", Some(Receiver::Ref), params![], "pub fn private_relays(&self) -> Option<Vec<RelayUrl>>", "Reads the encrypted relay-browser rows, or null when encrypted content is unknown.",
            |call| {
                Ok(match call.app::<Held<List>>()?.value.private_relays() {
                    Some(relays) => Value::List(relays.into_iter().map(|relay| Value::Text(relay.to_string())).collect()),
                    None => Value::Null,
                })
            },
        ),
        Function::asynchronous(
            "encrypt", Some(Receiver::Value), params![("encryptor", "&E")], "fn encrypt<E: Encryptor + ?Sized>(self, encryptor: &E) -> impl Future<Output = Result<Self, E::Error>>", "Encrypts the draft's private edits through the supplied Fava's normal signer path.",
            |call| async move {
                let fava = call.convert(0, convert::fava)?;
                call.app::<Held<List>>()?.value.clone().encrypt(fava).await.map(list).map_err(|error| Failure::call(&error))
            },
        ),
    ]);
    for (name, signature, change) in [
        (
            "add_group",
            "pub fn add_group(self, group: &SimpleGroup) -> Self",
            List::add_group as fn(List, &fava_simple_groups::SimpleGroup) -> List,
        ),
        (
            "remove_group",
            "pub fn remove_group(self, group: &SimpleGroup) -> Self",
            List::remove_group,
        ),
        (
            "add_private_group",
            "pub fn add_private_group(self, group: &SimpleGroup) -> Self",
            List::add_private_group,
        ),
        (
            "remove_private_group",
            "pub fn remove_private_group(self, group: &SimpleGroup) -> Self",
            List::remove_private_group,
        ),
    ] {
        functions.push(Function::sync(
            name,
            Some(Receiver::Value),
            params![("group", "&SimpleGroup")],
            signature,
            "Applies the native saved-group list edit.",
            move |call| {
                let group = call.app_arg::<Group>(0, "SimpleGroup")?;
                Ok(list(change(
                    call.app::<Held<List>>()?.value.clone(),
                    &group.0,
                )))
            },
        ));
    }
    for (name, signature, change) in [
        (
            "add_relay",
            "pub fn add_relay(self, relay: &RelayUrl) -> Self",
            List::add_relay as fn(List, &fava_primitives::RelayUrl) -> List,
        ),
        (
            "remove_relay",
            "pub fn remove_relay(self, relay: &RelayUrl) -> Self",
            List::remove_relay,
        ),
        (
            "add_private_relay",
            "pub fn add_private_relay(self, relay: &RelayUrl) -> Self",
            List::add_private_relay,
        ),
        (
            "remove_private_relay",
            "pub fn remove_private_relay(self, relay: &RelayUrl) -> Self",
            List::remove_private_relay,
        ),
    ] {
        functions.push(Function::sync(
            name,
            Some(Receiver::Value),
            params![("relay", "&RelayUrl")],
            signature,
            "Applies the native saved-relay list edit.",
            move |call| {
                let relay = call.relay_url(0)?;
                Ok(list(change(
                    call.app::<Held<List>>()?.value.clone(),
                    &relay,
                )))
            },
        ));
    }
    TypeBinding::new("List", functions)
}
