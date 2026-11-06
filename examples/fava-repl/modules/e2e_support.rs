//! `e2e_support`: `MemoryPublicationStore`, the example crates' publication store.

use e2e_support::MemoryPublicationStore;

use super::objects::{app, named_object};
use super::params;
use crate::module::{Function, Module, TypeBinding};
use crate::value::AppObject;

pub(super) struct PublicationStoreObject(pub(super) MemoryPublicationStore);
named_object!(PublicationStoreObject, "MemoryPublicationStore");

pub fn e2e_support() -> Module {
    Module::new("e2e_support").with_type(TypeBinding::new(
        "MemoryPublicationStore",
        vec![Function::sync(
            "new",
            None,
            params![],
            "pub fn new() -> MemoryPublicationStore",
            "A publication store that forgets everything when the program ends.",
            |_| Ok(app(PublicationStoreObject(MemoryPublicationStore::new()))),
        )],
    ))
}
