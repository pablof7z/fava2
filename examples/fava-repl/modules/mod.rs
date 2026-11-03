//! The modules a session mounts (`docs/specs/e2e-apps.md`, A72, A86): the bindings of fava's
//! crates, each a forward per function or method that converts the arguments (A70), calls the
//! item and renders the result (A68), and the REPL's own `routing` and `fixture` modules. No fava
//! crate knows the REPL.
//!
//! `fava`, `fava_primitives` and `fava_live` are what every showcase uses, and `card` is the
//! drawing the live cards share. Every other directory but `fixture`
//! is a showcase: the binding that gives the REPL a feature, a README that tells what an app does
//! with it, and its scripts. `fixture` holds the scripts' test helpers and has no README.

mod account;
mod assembly;
mod card;
mod event_builder;
mod fava;
mod feed;
mod fixture;
mod live;
mod nip19;
mod primitives;
mod publication_progress;
mod relays;
mod replaceable_update;
mod routing;
mod subscriptions;

use std::error::Error;

pub use account::fava_signer_local;
pub use assembly::{
    e2e_support, fava_event_store, fava_event_store_memory, fava_event_store_sqlite, fava_routing,
    fava_transport_websocket,
};
pub use event_builder::fava_event_builder;
pub use fava::fava;
pub use feed::fava_feed;
pub use live::fava_live;
pub use nip19::fava_nip19;
pub(crate) use nip19::render as render_nip19;
pub use primitives::fava_primitives;
pub use publication_progress::fava_publications;
#[cfg(test)]
pub(crate) use publication_progress::publication_card;
pub use relays::{fava_relay, fava_relay_pools};
pub use replaceable_update::fava_follows;
pub use routing::{fava_router_app, fava_router_fallback, fava_router_outbox};
pub(crate) use subscriptions::{Ending, SubscriptionCard};

use crate::app::App;
use crate::module::{Module, State};

/// Every module. Their types' methods are callable whether mounted or not.
pub(crate) fn all() -> Vec<Module> {
    vec![
        fava(),
        fava_signer_local(),
        fava_follows(),
        fava_feed(),
        fava_event_builder(),
        fava_primitives(),
        fava_nip19(),
        fava_live(),
        fava_relay_pools(),
        fava_relay(),
        fava_publications(),
        fava_router_app(),
        fava_router_outbox(),
        fava_router_fallback(),
        fava_routing(),
        fava_event_store(),
        fava_event_store_memory(),
        fava_event_store_sqlite(),
        fava_transport_websocket(),
        e2e_support(),
        fixture::fixture(),
    ]
}

/// `fava-repl`'s session: every module mounted, and the routers installed that its settings name
/// (the flags, the config file or `setup!`), each defined as `$<router>_router`.
pub(crate) struct Repl;

impl App for Repl {
    fn modules() -> Vec<crate::module::Module> {
        all()
    }

    fn configure(
        fava: crate::value::ReplFava,
        routers: &crate::settings::RouterOptions,
        state: &mut State,
    ) -> Result<crate::value::ReplFava, Box<dyn Error>> {
        state.set(routers.clone());
        Ok(routing::install(fava, routers))
    }

    fn predefined(
        fava: &crate::value::ReplFava,
        routers: &crate::settings::RouterOptions,
    ) -> Vec<(&'static str, crate::value::Value)> {
        routing::predefined(fava, routers)
    }
}

/// The parameters of one function, as `&'static [Param]`: `params![("kind", "Kind")]`.
#[macro_export]
macro_rules! params {
    ($(($name:expr, $ty:expr)),* $(,)?) => {{
        const PARAMS: &[$crate::module::Param] = &[$($crate::module::Param::new($name, $ty)),*];
        PARAMS
    }};
}

/// The receiver of the call, as the bound Rust type.
macro_rules! this {
    ($call:expr, $variant:ident) => {
        match &$call.this {
            Some($crate::value::Value::Native($crate::value::Native::$variant(inner))) => inner,
            _ => {
                return Err($crate::module::Failure::repl(
                    "internal: the receiver is not the bound type",
                ));
            }
        }
    };
}

/// A result that is a value of a bound Rust type.
macro_rules! native {
    ($variant:ident, $value:expr) => {
        $crate::value::Value::Native($crate::value::Native::$variant(($value).into()))
    };
}

pub(crate) use crate::params;
pub(crate) use {native, this};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::Receiver;

    /// What a binding is called with (its receiver, and which arguments a call moves) comes from
    /// its `receiver` and `params`; the signature help prints is the Rust item's. They are typed
    /// apart, so this holds them to each other.
    #[test]
    fn every_binding_declares_what_its_signature_says() {
        for module in all() {
            let functions = module
                .types
                .iter()
                .flat_map(|binding| &binding.functions)
                .chain(&module.functions);
            for function in functions {
                let signature = function.signature;
                if function.record {
                    assert_eq!(function.receiver, None, "{signature}: receiver");
                    for param in function.params {
                        assert!(
                            signature.contains(&format!("{}: {}", param.name, param.ty)),
                            "{signature}: does not declare `{}: {}`",
                            param.name,
                            param.ty
                        );
                    }
                    continue;
                }
                let arguments = signature
                    .split_once('(')
                    .unwrap_or_else(|| panic!("{signature}: no parameter list"))
                    .1;
                let by_value = arguments.starts_with("self") || arguments.starts_with("mut self");
                let by_reference =
                    arguments.starts_with("&self") || arguments.starts_with("&mut self");
                let expected = if by_value {
                    Some(Receiver::Value)
                } else if by_reference {
                    Some(Receiver::Ref)
                } else {
                    None
                };
                assert_eq!(function.receiver, expected, "{signature}: receiver");
                for param in function.params {
                    assert!(
                        signature.contains(&format!("{}: {}", param.name, param.ty)),
                        "{signature}: does not declare `{}: {}`",
                        param.name,
                        param.ty
                    );
                }
            }
        }
    }
}
