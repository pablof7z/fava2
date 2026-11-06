//! `fava_router_app`: `AppRouter` (`docs/specs/routing.md`). A script builds it with `build` and
//! hands it to `Fava.new` in a list.

use fava_router_app::AppRouter;

use super::objects::prepared_router;
use super::relay_list::{relay_list_methods, relay_set_view};
use super::{native, params, this};
use crate::convert;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::Value;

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
