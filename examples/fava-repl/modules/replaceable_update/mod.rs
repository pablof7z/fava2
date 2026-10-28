//! `fava_follows`: `follow` and `unfollow`, the edits of a NIP-02 follow list.

use fava_follows::{follow, unfollow};

use super::{native, params};
use crate::convert;
use crate::module::{Function, Module};
use crate::value::Value;

pub fn fava_follows() -> Module {
    Module::new("fava_follows")
        .function(Function::sync(
            "follow",
            None,
            params![("base", "Option<&Event>"), ("keys", "impl IntoIterator<Item = PublicKey>")],
            "pub fn follow(base: Option<&Event>, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder",
            "The kind-3 draft adding keys to the base list (a new list for null), keeping its content, unreadable rows, hints and unrelated rows.",
            |call| {
                let keys = call.convert(1, |value| convert::list(value, convert::public_key))?;
                let base = match call.arg(0) {
                    Value::Null => None,
                    _ => Some(call.event(0)?),
                };
                Ok(native!(Builder, follow(base, keys)))
            },
        ))
        .function(Function::sync(
            "unfollow",
            None,
            params![("base", "&Event"), ("keys", "impl IntoIterator<Item = PublicKey>")],
            "pub fn unfollow(base: &Event, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder",
            "The kind-3 draft removing keys from the base list's readable p rows, keeping every other row and its content.",
            |call| {
                let keys = call.convert(1, |value| convert::list(value, convert::public_key))?;
                Ok(native!(Builder, unfollow(call.event(0)?, keys)))
            },
        ))
}
