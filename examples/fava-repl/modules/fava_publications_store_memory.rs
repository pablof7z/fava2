//! `fava_publications_store_memory`: `MemoryPublicationStore`.

use fava_publications_store_memory::MemoryPublicationStore;

use super::objects::{app, named_object};
use super::params;
use crate::module::{Function, Module, TypeBinding};
use crate::value::AppObject;

pub(super) struct PublicationStoreObject(pub(super) MemoryPublicationStore);
named_object!(PublicationStoreObject, "MemoryPublicationStore");

pub fn fava_publications_store_memory() -> Module {
    Module::new("fava_publications_store_memory").with_type(TypeBinding::new(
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
