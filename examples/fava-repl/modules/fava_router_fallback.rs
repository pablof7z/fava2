//! `fava_router_fallback`: `FallbackRouter` (`docs/specs/routing.md`). A script builds it with
//! `build` and hands it to `Fava::builder(...).routers([...])`.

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
        params![("relays", "impl IntoIterator<Item = RelayUrl>")],
        "pub fn build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter",
        "A router with these starting relays, which covers what the routers before it leave unrouted (`add` gives it more later).",
        |call| {
            let relays = call.convert(0, |value| convert::list(value, convert::relay_url))?;
            Ok(prepared_router(FallbackRouter::build(relays)))
        },
    )];
    functions.extend(relay_list_methods!(FallbackRouter, "fallback relays"));
    Module::new("fava_router_fallback").with_type(TypeBinding::new("FallbackRouter", functions))
}
