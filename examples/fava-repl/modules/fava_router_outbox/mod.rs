//! `fava_router_outbox`: `OutboxRouter` (`docs/specs/routing.md`). A script builds it with
//! `OutboxRouter::builder(indexers).build()` and hands it to `Fava::builder(...).routers([...])`.

use fava_router_outbox::{OutboxRouter, OutboxRouterBuilder};

use super::objects::{Once, app, moved_object, prepared_router, take};
use super::relay_list::{relay_list_methods, relay_set_view};
use super::{native, params, this};
use crate::convert;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, Value};

struct OutboxRouterBuilderObject(Once<OutboxRouterBuilder>);
moved_object!(OutboxRouterBuilderObject, "OutboxRouterBuilder");

pub fn fava_router_outbox() -> Module {
    let mut functions = Vec::from(relay_list_methods!(OutboxRouter, "indexers"));
    functions.extend([
        Function::sync(
            "builder",
            None,
            params![("indexers", "impl IntoIterator<Item = RelayUrl>")],
            "pub fn builder(indexers: impl IntoIterator<Item = RelayUrl>) -> OutboxRouterBuilder",
            "Begins configuring an outbox router that learns authors' relay lists from these indexers (`add` gives it more later). Chain `.author_max_write_relays(...)` and finish with `.build()`.",
            |call| {
                let indexers = call.convert(0, |value| convert::list(value, convert::relay_url))?;
                Ok(app(OutboxRouterBuilderObject(Once::new(
                    OutboxRouter::builder(indexers),
                ))))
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
    let builder_type = TypeBinding::new(
        "OutboxRouterBuilder",
        vec![
            Function::sync(
                "author_max_write_relays",
                Some(Receiver::Value),
                params![("max", "Option<usize>")],
                "pub fn author_max_write_relays(self, max: Option<usize>) -> Self",
                "Limits an author's write relays for publications (null: every one) before installation.",
                |call| {
                    let max = call.convert(0, |value| {
                        convert::optional(value, |value| {
                            convert::unsigned_32(value).map(|max| max as usize)
                        })
                    })?;
                    let builder = take(call.app::<OutboxRouterBuilderObject>()?.0.take())?;
                    Ok(app(OutboxRouterBuilderObject(Once::new(
                        builder.author_max_write_relays(max),
                    ))))
                },
            ),
            Function::sync(
                "build",
                Some(Receiver::Value),
                params![],
                "pub fn build(self) -> PreparedRouter",
                "Completes the outbox router recipe for `FavaBuilder::routers`.",
                |call| {
                    let builder = take(call.app::<OutboxRouterBuilderObject>()?.0.take())?;
                    Ok(prepared_router(builder.build()))
                },
            ),
        ],
    );
    Module::new("fava_router_outbox")
        .with_type(TypeBinding::new("OutboxRouter", functions))
        .with_type(builder_type)
}
