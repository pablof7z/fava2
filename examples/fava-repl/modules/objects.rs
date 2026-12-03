//! The Rust values a script holds that no `Native` variant names: the constructors of the assembly
//! crates build them, and `Fava.new` and the pool builder take them (`docs/specs/e2e-apps.md`,
//! A98). Each is an [`AppObject`], so no fava crate and no `Native` variant knows it. The pool
//! builder and the prepared routers are not `Clone`, so they are moved (A69).

use std::sync::Mutex;

use fava::{PreparedAuthPolicy, PreparedRouter};

use crate::module::Failure;
use crate::value::{AppObject, Native, Value};

/// Wraps an [`AppObject`] as a value.
pub(super) fn app(object: impl AppObject) -> Value {
    Value::Native(Native::App(std::sync::Arc::new(object)))
}

/// Defines an [`AppObject`] that renders as its type's name.
macro_rules! named_object {
    ($object:ident, $name:literal) => {
        impl AppObject for $object {
            fn type_name(&self) -> &'static str {
                $name
            }

            fn render(&self) -> serde_json::Value {
                serde_json::json!($name)
            }

            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }
        }
    };
}

pub(super) use named_object;

/// A Rust value that is not `Clone` and is moved into the call that takes it (A69): the REPL's
/// handle holds it until that call takes it out.
pub(super) struct Once<T>(Mutex<Option<T>>);

impl<T> Once<T> {
    pub(super) fn new(value: T) -> Self {
        Self(Mutex::new(Some(value)))
    }

    pub(super) fn take(&self) -> Option<T> {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }
}

/// Defines an [`AppObject`] that is moved, not cloned, and renders as its type's name.
macro_rules! moved_object {
    ($object:ident, $name:literal) => {
        impl AppObject for $object {
            fn type_name(&self) -> &'static str {
                $name
            }

            fn is_clone(&self) -> bool {
                false
            }

            fn render(&self) -> serde_json::Value {
                serde_json::json!($name)
            }

            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }
        }
    };
}

pub(super) use moved_object;

/// A `PreparedRouter`, which the routers' `build` return.
pub(super) struct PreparedRouterObject(pub(super) Once<PreparedRouter>);
moved_object!(PreparedRouterObject, "PreparedRouter");

/// Wraps a `PreparedRouter` as a value.
pub(super) fn prepared_router(router: PreparedRouter) -> Value {
    app(PreparedRouterObject(Once::new(router)))
}

/// A `PreparedAuthPolicy`, which auth policies' constructors return. Cloneable, so one recipe can
/// be listed in more than one `FavaBuilder::auth_policies` call.
pub(super) struct PreparedAuthPolicyObject(pub(super) PreparedAuthPolicy);
named_object!(PreparedAuthPolicyObject, "PreparedAuthPolicy");

/// Wraps a `PreparedAuthPolicy` as a value.
pub(super) fn prepared_auth_policy(policy: PreparedAuthPolicy) -> Value {
    app(PreparedAuthPolicyObject(policy))
}

/// What a moved value's handle held; a handle already taken is not reachable from a line, since
/// the line that took it moved its variable.
pub(super) fn take<T>(value: Option<T>) -> Result<T, Failure> {
    value.ok_or_else(|| Failure::repl("internal: the value was already moved"))
}
