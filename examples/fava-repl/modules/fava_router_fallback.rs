//! `fava_router_fallback`: `FallbackRouter` (`docs/specs/routing.md`). A script builds it with
//! `build` and hands it to `Fava.new` in a list.

use fava_router_fallback::FallbackRouter;

use super::objects::prepared_router;
use super::relay_list::{relay_list_methods, relay_set_view};
use super::{native, params, this};
use crate::convert;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::Value;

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
