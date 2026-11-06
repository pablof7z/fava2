//! `fava_event_store_memory`: `MemoryStoreBackend`.

use std::num::NonZeroUsize;

use fava_event_store_memory::MemoryStoreBackend;

use super::objects::{app, named_object};
use super::params;
use crate::module::{Function, Module, TypeBinding};
use crate::value::{AppObject, Value};

pub(super) struct MemoryBackend(pub(super) MemoryStoreBackend);
named_object!(MemoryBackend, "MemoryStoreBackend");

pub fn fava_event_store_memory() -> Module {
    Module::new("fava_event_store_memory").with_type(TypeBinding::new(
        "MemoryStoreBackend",
        vec![Function::sync(
            "new",
            None,
            params![("capacity", "NonZeroUsize")],
            "pub fn new(capacity: NonZeroUsize) -> MemoryStoreBackend",
            "A backend that keeps this many events and their metadata, dropping the least recently used.",
            |call| {
                let capacity = call.convert(0, |value| match value {
                    Value::Number(number) => number
                        .as_u64()
                        .and_then(|number| usize::try_from(number).ok())
                        .and_then(NonZeroUsize::new)
                        .ok_or_else(|| format!("expected a number above 0, got {number}")),
                    other => Err(format!("expected a number, got {}", other.type_name())),
                })?;
                Ok(app(MemoryBackend(MemoryStoreBackend::new(capacity))))
            },
        )],
    ))
}
