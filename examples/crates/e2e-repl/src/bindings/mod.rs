//! The bindings of fava's crates (`docs/specs/e2e-apps.md`, A72). Each is a forward per function
//! or method: it converts the arguments (A70), calls the item and renders the result (A68). No
//! fava crate knows the REPL.

mod accounts;
mod event_builder;
mod fava;
mod primitives;
mod signer;

pub use accounts::fava_accounts;
pub use event_builder::fava_event_builder;
pub use fava::fava;
pub use primitives::fava_primitives;
pub use signer::fava_signer_local;

use crate::module::Module;

/// Every built-in module. Their types' methods are callable in every app, mounted or not.
pub(crate) fn all() -> Vec<Module> {
    vec![
        fava(),
        fava_accounts(),
        fava_signer_local(),
        fava_event_builder(),
        fava_primitives(),
    ]
}

/// The parameters of one function, as `&'static [Param]`.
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
        $crate::value::Value::Native($crate::value::Native::$variant($value))
    };
}

pub(crate) use {native, params, this};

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
