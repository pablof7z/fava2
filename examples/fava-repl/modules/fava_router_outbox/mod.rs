//! `fava_router_outbox`: `OutboxRouter` (`docs/specs/routing.md`). A script builds it with
//! `build` and hands it to `Fava.new` in a list.

use fava_router_outbox::OutboxRouter;

use super::objects::prepared_router;
use super::relay_list::{relay_list_methods, relay_set_view};
use super::{native, params, this};
use crate::convert;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::Value;

pub fn fava_router_outbox() -> Module {
    let mut functions = Vec::from(relay_list_methods!(OutboxRouter, "indexers"));
    functions.extend([
        Function::sync(
            "build",
            None,
            params![("indexers", "impl IntoIterator<Item = RelayUrl>")],
            "pub fn build(indexers: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter",
            "A router that sends to the write relays of the authors it routes for, learned from their relay lists on its indexers (`add` gives it more later). It reads them through the Fava that takes it.",
            |call| {
                let indexers = call.convert(0, |value| convert::list(value, convert::relay_url))?;
                Ok(prepared_router(OutboxRouter::build(indexers)))
            },
        ),
        Function::sync(
            "author_max_write_relays",
            Some(Receiver::Ref),
            params![],
            "pub fn author_max_write_relays(&self) -> Option<usize>",
            "The most write relays of an author a publication goes to, null for every one.",
            |call| {
                Ok(this!(call, OutboxRouter)
                    .author_max_write_relays()
                    .map_or(Value::Null, |max| Value::Number(max.into())))
            },
        ),
        Function::sync(
            "set_author_max_write_relays",
            Some(Receiver::Ref),
            params![("max", "Option<usize>")],
            "pub fn set_author_max_write_relays(&self, max: Option<usize>)",
            "Limits an author's write relays for publications (null: every one). Open publication routes gain relays a larger limit allows; a smaller limit affects later routes.",
            |call| {
                let max = call.convert(0, |value| {
                    convert::optional(value, |value| {
                        convert::unsigned_32(value).map(|max| max as usize)
                    })
                })?;
                this!(call, OutboxRouter).set_author_max_write_relays(max);
                Ok(Value::Null)
            },
        ),
    ]);
    Module::new("fava_router_outbox").with_type(TypeBinding::new("OutboxRouter", functions))
}
