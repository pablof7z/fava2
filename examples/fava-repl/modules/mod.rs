//! The modules a session mounts (`docs/specs/e2e-apps.md`, A72, A86): the bindings of fava's
//! crates, each a forward per function or method that converts the arguments (A70), calls the
//! item and renders the result (A68). No fava crate knows the REPL.
//!
//! `fava`, `fava_primitives` and `fava_live` are what every showcase uses, and `card` is the
//! drawing the live cards share. Every other file or directory is named after the fava crate it
//! binds and exports that crate's module: `fava_feed/` is `fava_feed`, `fava_relay_pools.rs` is
//! `fava_relay_pools`. A directory also holds what is drawn or tested only through that crate (its
//! cards); `objects` holds the values the assembly crates' constructors hand to
//! `Fava.new`. `network/` binds no fava crate: it is the REPL's own transport wrapper that can be
//! taken offline. A directory's `README.md` shows how an app uses the feature; the showcase scripts
//! are in `showcase/`.

mod auth_prompt;
pub(crate) mod card;
mod command;
mod fava;
mod fava_blossom;
mod fava_event_builder;
mod fava_event_store;
mod fava_event_store_memory;
mod fava_event_store_sqlite;
mod fava_feed;
mod fava_follows;
mod fava_napplets;
mod fava_nip19;
mod fava_profile;
mod fava_publications;
mod fava_publications_store_memory;
mod fava_relay;
mod fava_relay_pools;
mod fava_router_app;
mod fava_router_fallback;
mod fava_router_outbox;
mod fava_signer_local;
mod fava_simple_groups;
mod fava_transport_websocket;
mod live;
mod network;
mod objects;
pub(crate) mod pane;
mod presentation;
mod primitives;
mod relay_list;

pub use auth_prompt::auth_prompt;
#[cfg(test)]
pub(crate) use auth_prompt::test_prompt as test_auth_prompt;
pub(crate) use fava::Ending;
pub use fava::fava;
pub use fava_blossom::fava_blossom;
pub use fava_event_builder::fava_event_builder;
pub use fava_event_store::fava_event_store;
pub use fava_event_store_memory::fava_event_store_memory;
pub use fava_event_store_sqlite::fava_event_store_sqlite;
pub use fava_feed::fava_feed;
pub use fava_follows::fava_follows;
pub use fava_napplets::fava_napplets;
pub use fava_nip19::fava_nip19;
pub(crate) use fava_nip19::render as render_nip19;
pub use fava_profile::fava_profile;
pub use fava_publications::fava_publications;
#[cfg(test)]
pub(crate) use fava_publications::publication_card;
pub use fava_publications_store_memory::fava_publications_store_memory;
pub use fava_relay::fava_relay;
pub use fava_relay_pools::fava_relay_pools;
pub use fava_router_app::fava_router_app;
pub use fava_router_fallback::fava_router_fallback;
pub use fava_router_outbox::fava_router_outbox;
pub use fava_signer_local::fava_signer_local;
pub use fava_simple_groups::fava_simple_groups;
pub use fava_transport_websocket::fava_transport_websocket;
pub use live::fava_live;
pub use network::network;
pub use presentation::presentation;
pub use primitives::fava_primitives;

use crate::app::App;
use crate::module::Module;

/// Every module. Their types' methods are callable whether mounted or not.
pub(crate) fn all() -> Vec<Module> {
    vec![
        fava(),
        fava_signer_local(),
        fava_follows(),
        fava_profile(),
        fava_blossom(),
        fava_napplets(),
        fava_simple_groups(),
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
        fava_event_store(),
        fava_event_store_memory(),
        fava_event_store_sqlite(),
        fava_transport_websocket(),
        network(),
        auth_prompt(),
        fava_publications_store_memory(),
        presentation(),
        command::command(),
        pane::pane(),
    ]
}

/// `fava-repl`'s session: every module mounted. It defines no variable; the init file does.
pub(crate) struct Repl;

impl App for Repl {
    fn modules() -> Vec<crate::module::Module> {
        all()
    }
}

/// The parameters of one function, as `&'static [Param]`: `params![("kind", "u16")]`.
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
                .chain(&module.extensions)
                .flat_map(|binding| &binding.functions)
                .chain(&module.functions);
            for function in functions {
                let signature = function.signature;
                if function.named.is_some() {
                    // Named, not called: its signature is the Rust item's, `&self` included.
                    assert_eq!(function.receiver, None, "{signature}: receiver");
                    continue;
                }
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
