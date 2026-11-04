//! `fava_router_app`: `AppRouter`, `fava_router_outbox`: `OutboxRouter`, and `fava_router_fallback`: `FallbackRouter`,
//! (`docs/specs/routing.md`). A script builds them with `build` and hands them to `Fava.new` in a
//! list (`assembly`); `$fava.router("..")` is `Fava::router` (A11).

use std::collections::BTreeSet;

use fava::Fava;
use fava_live::Live;
use fava_primitives::RelayUrl;
use fava_router_app::AppRouter;
use fava_router_fallback::FallbackRouter;
use fava_router_outbox::OutboxRouter;

use super::assembly::prepared_router;
use super::{native, params, this};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{LiveView, Value};

/// `Fava::router::<R>()`, `R` named as text: `$fava.router("AppRouter")`. Null when that router
/// is not installed. A name that is not one of the router types is the line's error.
pub(super) fn router(fava: &Fava, name: &str) -> Result<Value, Failure> {
    match name {
        "AppRouter" => Ok(fava
            .router::<AppRouter>()
            .map_or(Value::Null, |router| native!(AppRouter, router))),
        "OutboxRouter" => Ok(fava
            .router::<OutboxRouter>()
            .map_or(Value::Null, |router| native!(OutboxRouter, router))),
        "FallbackRouter" => Ok(fava
            .router::<FallbackRouter>()
            .map_or(Value::Null, |router| native!(FallbackRouter, router))),
        other => Err(Failure::repl(format!(
            "`{other}` is not a router type: AppRouter, OutboxRouter or FallbackRouter"
        ))),
    }
}

fn relay_set_view(live: Live<BTreeSet<RelayUrl>>) -> LiveView {
    LiveView::new(live, |relays| {
        Value::List(
            relays
                .iter()
                .map(|relay| Value::Text(relay.to_string()))
                .collect(),
        )
    })
}

/// `relays`, `add`, `remove` and `set`, which the three routers have alike.
macro_rules! relay_list_methods {
    ($variant:ident, $list:literal) => {
        [
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<BTreeSet<RelayUrl>>",
                concat!("The ", $list, ", live."),
                |call| {
                    Ok(native!(
                        Live,
                        relay_set_view(this!(call, $variant).relays())
                    ))
                },
            ),
            Function::sync(
                "add",
                Some(Receiver::Ref),
                params![("relay", "RelayUrl")],
                "pub fn add(&self, relay: RelayUrl)",
                concat!("Adds to the ", $list, "; open routes gain what it brings."),
                |call| {
                    this!(call, $variant).add(call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "remove",
                Some(Receiver::Ref),
                params![("relay", "&RelayUrl")],
                "pub fn remove(&self, relay: &RelayUrl)",
                concat!(
                    "Removes from the ",
                    $list,
                    "; open routes keep what they gained (routes only grow), later ones do not get it."
                ),
                |call| {
                    this!(call, $variant).remove(&call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "set",
                Some(Receiver::Ref),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn set(&self, relays: impl IntoIterator<Item = RelayUrl>)",
                concat!(
                    "Replaces the ",
                    $list,
                    ": open routes gain the new ones and keep the dropped ones, later routes get exactly this list."
                ),
                |call| {
                    let relays = call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    this!(call, $variant).set(relays);
                    Ok(Value::Null)
                },
            ),
        ]
    };
}

pub fn fava_router_app() -> Module {
    let mut functions = vec![Function::sync(
        "build",
        None,
        params![("relays", "impl IntoIterator<Item = RelayUrl>")],
        "pub fn build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter",
        "A router that puts these relays in every read, with all its filters, and every publication. `Fava.new` takes it and installs it.",
        |call| {
            let relays = call.convert(0, |value| convert::list(value, convert::relay_url))?;
            Ok(prepared_router(AppRouter::build(relays)))
        },
    )];
    functions.extend(relay_list_methods!(AppRouter, "app relays"));
    Module::new("fava_router_app").with_type(TypeBinding::new("AppRouter", functions))
}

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

pub fn fava_router_fallback() -> Module {
    let mut functions = vec![Function::sync(
        "build",
        None,
        params![],
        "pub fn build() -> PreparedRouter",
        "A router with no relays, which covers what the routers before it leave unrouted (`add` gives it relays).",
        |_| Ok(prepared_router(FallbackRouter::build())),
    )];
    functions.extend(relay_list_methods!(FallbackRouter, "fallback relays"));
    Module::new("fava_router_fallback").with_type(TypeBinding::new("FallbackRouter", functions))
}
