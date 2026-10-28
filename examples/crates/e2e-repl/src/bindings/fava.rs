//! `fava`: `Fava`, `Scoped` and `Scope`.

use fava::{Scope, Setting};
use serde_json::json;

use super::{native, params, this};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::Value;

pub fn fava() -> Module {
    Module {
        name: "fava",
        types: vec![fava_type(), scoped_type(), scope_type()],
        functions: Vec::new(),
    }
}

fn fava_type() -> TypeBinding {
    TypeBinding {
        name: "Fava",
        functions: vec![
            Function::sync(
                "apply",
                Some(Receiver::Ref),
                params![("scope", "Scope")],
                "pub fn apply(&self, scope: Scope)",
                "Changes the operation defaults every later default() and scoped() resolve against.",
                |call| {
                    this!(call, Fava).apply(call.convert(0, convert::scope)?.clone());
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "scoped",
                Some(Receiver::Ref),
                params![("scope", "Scope")],
                "pub fn scoped(&self, scope: Scope) -> Scoped",
                "A handle whose operations use scope applied over the current defaults.",
                |call| {
                    let scope = call.convert(0, convert::scope)?.clone();
                    Ok(native!(Scoped, this!(call, Fava).scoped(scope)))
                },
            ),
            Function::sync(
                "default",
                Some(Receiver::Ref),
                params![],
                "pub fn default(&self) -> Scoped",
                "A handle whose operations use the current defaults, with no override.",
                |call| Ok(native!(Scoped, this!(call, Fava).default())),
            ),
        ],
    }
}

fn scoped_type() -> TypeBinding {
    TypeBinding {
        name: "Scoped",
        functions: vec![
            Function::sync(
                "account",
                Some(Receiver::Ref),
                params![],
                "pub fn account(&self) -> Option<PublicKey>",
                "This handle's account: its signer's public key, whose connections its operations use.",
                |call| {
                    Ok(this!(call, Scoped)
                        .account()
                        .map_or(Value::Null, |key| native!(PublicKey, key)))
                },
            ),
            Function::sync(
                "query",
                Some(Receiver::Ref),
                params![("filters", "&[Filter]")],
                "pub fn query(&self, filters: &[Filter]) -> Vec<Arc<Event>>",
                "The known events matching any of filters under this scope's relay admission. Requests no relay work.",
                |call| {
                    let filters = call.convert(0, convert::filters)?;
                    Ok(Value::List(
                        this!(call, Scoped)
                            .query(&filters)
                            .iter()
                            .map(|event| native!(Event, event.as_ref().clone()))
                            .collect(),
                    ))
                },
            ),
            Function::asynchronous(
                "sign",
                Some(Receiver::Ref),
                params![("draft", "impl Into<EventBuilder>")],
                "pub fn sign(&self, draft: impl Into<EventBuilder>) -> impl Future<Output = Result<Event, SignError>>",
                "Finalizes the EventBuilder (its explicit fields are kept) or Event (becomes a fresh draft: author, creation time, id and signature replaced) as this scope's signer and returns it signed; NoSigner when the scope has none.",
                |call| async move {
                    let draft = call.convert(0, convert::draft)?;
                    let signing = this!(call, Scoped).sign(draft);
                    signing
                        .await
                        .map(|signed| native!(Event, signed))
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    }
}

fn setting<T>(setting: Setting<T>, render: impl Fn(T) -> serde_json::Value) -> Value {
    Value::from_json(match setting {
        Setting::Inherit => json!("Inherit"),
        Setting::Set(value) => json!({ "Set": render(value) }),
        Setting::Clear => json!("Clear"),
    })
}

fn relay_list<'a>(
    relays: impl IntoIterator<Item = &'a fava_primitives::RelayUrl>,
) -> serde_json::Value {
    relays
        .into_iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .into()
}

fn scope_type() -> TypeBinding {
    TypeBinding {
        name: "Scope",
        functions: vec![
            Function::sync(
                "new",
                None,
                params![],
                "pub const fn new() -> Self",
                "A scope that sets nothing: every setting inherits.",
                |_| Ok(native!(Scope, Scope::new())),
            ),
            Function::sync(
                "root",
                None,
                params![],
                "pub const fn root() -> Self",
                "A scope that sets every setting to its starting value.",
                |_| Ok(native!(Scope, Scope::root())),
            ),
            Function::sync(
                "with_signer",
                Some(Receiver::Value),
                params![("signer", "Arc<dyn Signer>")],
                "pub fn with_signer(self, signer: Arc<dyn Signer>) -> Self",
                "Sets the signer operations use; its public key is the account.",
                |call| {
                    let signer = call.convert(0, convert::signer)?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_signer(signer)
                    ))
                },
            ),
            Function::sync(
                "clear_signer",
                Some(Receiver::Value),
                params![],
                "pub fn clear_signer(self) -> Self",
                "Removes the outer scope's signer, leaving none.",
                |call| Ok(native!(Scope, this!(call, Scope).clone().clear_signer())),
            ),
            Function::sync(
                "with_use_relays",
                Some(Receiver::Value),
                params![("use_relays", "bool")],
                "pub const fn with_use_relays(self, use_relays: bool) -> Self",
                "Turns relay work on or off.",
                |call| {
                    let use_relays = call.convert(0, convert::boolean)?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_use_relays(use_relays)
                    ))
                },
            ),
            Function::sync(
                "with_on_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn with_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self",
                "Sets the relays work also runs on.",
                |call| {
                    let relays =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_on_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "with_exclusive_relays",
                Some(Receiver::Value),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn with_exclusive_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self",
                "Sets the only relays work runs on.",
                |call| {
                    let relays =
                        call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().with_exclusive_relays(relays)
                    ))
                },
            ),
            Function::sync(
                "clear_exclusive_relays",
                Some(Receiver::Value),
                params![],
                "pub fn clear_exclusive_relays(self) -> Self",
                "Removes the outer scope's exclusive set.",
                |call| {
                    Ok(native!(
                        Scope,
                        this!(call, Scope).clone().clear_exclusive_relays()
                    ))
                },
            ),
            Function::sync(
                "signer",
                Some(Receiver::Ref),
                params![],
                "pub const fn signer(&self) -> Setting<&Arc<dyn Signer>>",
                "The signer this scope sets, inherits or clears, shown as its public key.",
                |call| {
                    Ok(setting(this!(call, Scope).signer(), |signer| {
                        json!(signer.public_key().to_hex())
                    }))
                },
            ),
            Function::sync(
                "use_relays",
                Some(Receiver::Ref),
                params![],
                "pub const fn use_relays(&self) -> Option<bool>",
                "Whether this scope turns relay work on or off; null inherits.",
                |call| {
                    Ok(this!(call, Scope)
                        .use_relays()
                        .map_or(Value::Null, Value::Bool))
                },
            ),
            Function::sync(
                "on_relays",
                Some(Receiver::Ref),
                params![],
                "pub const fn on_relays(&self) -> Option<&BTreeSet<RelayUrl>>",
                "The on-relays this scope sets; null inherits.",
                |call| {
                    Ok(this!(call, Scope)
                        .on_relays()
                        .map_or(Value::Null, |relays| Value::from_json(relay_list(relays))))
                },
            ),
            Function::sync(
                "exclusive_relays",
                Some(Receiver::Ref),
                params![],
                "pub const fn exclusive_relays(&self) -> Setting<&BTreeSet<RelayUrl>>",
                "The exclusive set this scope sets or clears, if either.",
                |call| Ok(setting(this!(call, Scope).exclusive_relays(), relay_list)),
            ),
        ],
    }
}
