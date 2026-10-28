//! `fava_live`: `Live`, a value that changes. A `Live` binds as `LiveView`: it reads as the
//! value it holds now, and `wait!` waits for it to change (A71).

use super::{params, this};
use crate::module::{Function, Module, Receiver, TypeBinding};

pub fn fava_live() -> Module {
    Module::new("fava_live").with_type(TypeBinding::new(
        "Live",
        vec![Function::sync(
            "snapshot",
            Some(Receiver::Ref),
            params![],
            "pub fn snapshot(&self) -> Arc<T>",
            "The value this view holds now.",
            |call| Ok(this!(call, Live).read()),
        )],
    ))
}
