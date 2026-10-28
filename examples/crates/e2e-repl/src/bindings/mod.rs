//! The bindings of fava's crates (`docs/specs/e2e-apps.md`, A72). Each is a forward per function
//! or method: it converts the arguments (A70), calls the item and renders the result (A68). No
//! fava crate knows the REPL.

mod card;
mod event_builder;
mod fava;
mod follows;
mod live;
mod nip19;
mod primitives;
pub(crate) mod publication_card;
mod publications;
mod relay_cards;
mod relays;
mod routers;
mod signer;

pub use event_builder::fava_event_builder;
pub use fava::fava;
pub use follows::fava_follows;
pub use live::fava_live;
pub use nip19::fava_nip19;
pub(crate) use nip19::render as render_nip19;
pub use primitives::fava_primitives;
pub use publications::fava_publications;
pub use relays::{fava_relay, fava_relay_pools};
pub use routers::{fava_router_fallback, fava_router_outbox};
pub use signer::fava_signer_local;

use crate::module::Module;

/// Every built-in module. Their types' methods are callable in every app, mounted or not.
pub(crate) fn all() -> Vec<Module> {
    vec![
        fava(),
        fava_signer_local(),
        fava_follows(),
        fava_event_builder(),
        fava_primitives(),
        fava_nip19(),
        fava_live(),
        fava_relay_pools(),
        fava_relay(),
        fava_publications(),
        fava_router_outbox(),
        fava_router_fallback(),
    ]
}

/// The parameters of one function, as `&'static [Param]`: `params![("kind", "Kind")]`.
#[macro_export]
macro_rules! params {
    ($(($name:expr, $ty:expr)),* $(,)?) => {{
        const PARAMS: &[$crate::Param] = &[$($crate::Param::new($name, $ty)),*];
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
        $crate::value::Value::Native($crate::value::Native::$variant($value))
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
