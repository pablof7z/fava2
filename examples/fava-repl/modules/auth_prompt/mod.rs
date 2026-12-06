//! `auth_prompt`: `AuthPrompt`, an interactive NIP-42 `AuthenticationPolicy` with a live widget.
//! It is the REPL's own: no fava crate has it, and `$auth.policy()` produces a
//! `PreparedAuthPolicy` for `Fava::builder(...).auth_policies([...])`.

use std::any::Any;

use fava_live::Changes;
use serde_json::json;

mod card;
mod prompt;

use super::objects::{app, prepared_auth_policy};
use super::params;
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, Native, Value};
use prompt::{AuthPrompt, history_json, pending_json};

/// An `AuthPrompt` bound in the REPL.
struct AuthPromptObject(AuthPrompt);

#[cfg(test)]
pub(crate) fn test_prompt(
    session: fava_live::Live<Option<fava::Session>>,
) -> (Value, std::sync::Arc<dyn fava_relay::AuthenticationPolicy>) {
    let prompt = AuthPrompt::new();
    let policy = prompt.bound_policy(session);
    (app(AuthPromptObject(prompt)), policy)
}

impl AppObject for AuthPromptObject {
    fn type_name(&self) -> &'static str {
        "AuthPrompt"
    }

    fn render(&self) -> serde_json::Value {
        let (pending, history) = self.0.snapshot();
        json!({
            "pending_count": pending.len(),
            "pending": pending_json(&pending),
            "history": history_json(&history),
        })
    }

    fn field(&self, name: &str) -> Option<Value> {
        match name {
            "pending_count" => Some(Value::Number(self.0.pending_count().into())),
            "pending" => Some(Value::Native(Native::Live(self.0.pending_view()))),
            "history" => Some(Value::Native(Native::Live(self.0.history_view()))),
            _ => None,
        }
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.0.revision_live().changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub fn auth_prompt() -> Module {
    Module::new("auth_prompt").with_type(
        TypeBinding::new(
            "AuthPrompt",
            vec![
                Function::sync(
                    "new",
                    None,
                    params![],
                    "pub fn new() -> AuthPrompt",
                    "Creates an interactive NIP-42 authentication prompt. Pass `$auth.policy()` into `FavaBuilder::auth_policies([...])` and decide pending challenges with `.approve(id)`, `.approve_as(id, signer)`, `.decline(id)`, or `.pass(id)`.",
                    |_| Ok(app(AuthPromptObject(AuthPrompt::new()))),
                ),
                Function::sync(
                    "policy",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn policy(&self) -> PreparedAuthPolicy",
                    "Returns a `PreparedAuthPolicy` backed by this `AuthPrompt` for `FavaBuilder::auth_policies([...])`.",
                    |call| {
                        let prompt = call.app::<AuthPromptObject>()?;
                        Ok(prepared_auth_policy(prompt.0.policy()))
                    },
                ),
                Function::sync(
                    "approve",
                    Some(Receiver::Ref),
                    params![("id", "u64")],
                    "pub fn approve(&self, id: u64) -> Result<(), String>",
                    "Approves pending auth challenge `id` using the matching logged-in session signer. Fails without removing the entry if no matching logged-in signer is available; use `.approve_as(id, signer)` instead.",
                    |call| {
                        let id = call.convert(0, convert::unsigned)?;
                        call.app::<AuthPromptObject>()?
                            .0
                            .approve(id)
                            .map(|()| Value::Null)
                            .map_err(Failure::Call)
                    },
                ),
                Function::sync(
                    "approve_as",
                    Some(Receiver::Ref),
                    params![("id", "u64"), ("signer", "Arc<dyn Signer>")],
                    "pub fn approve_as(&self, id: u64, signer: Arc<dyn Signer>) -> Result<(), String>",
                    "Approves pending auth challenge `id` using the given signer.",
                    |call| {
                        let id = call.convert(0, convert::unsigned)?;
                        let signer = call.convert(1, convert::signer)?;
                        call.app::<AuthPromptObject>()?
                            .0
                            .approve_as(id, signer)
                            .map(|()| Value::Null)
                            .map_err(Failure::Call)
                    },
                ),
                Function::sync(
                    "decline",
                    Some(Receiver::Ref),
                    params![("id", "u64")],
                    "pub fn decline(&self, id: u64) -> Result<(), String>",
                    "Declines pending auth challenge `id`, stopping policy chain evaluation.",
                    |call| {
                        let id = call.convert(0, convert::unsigned)?;
                        call.app::<AuthPromptObject>()?
                            .0
                            .decline(id)
                            .map(|()| Value::Null)
                            .map_err(Failure::Call)
                    },
                ),
                Function::sync(
                    "pass",
                    Some(Receiver::Ref),
                    params![("id", "u64")],
                    "pub fn pass(&self, id: u64) -> Result<(), String>",
                    "Passes pending auth challenge `id` to the next policy in the chain.",
                    |call| {
                        let id = call.convert(0, convert::unsigned)?;
                        call.app::<AuthPromptObject>()?
                            .0
                            .pass(id)
                            .map(|()| Value::Null)
                            .map_err(Failure::Call)
                    },
                ),
            ],
        )
        .with_widget(card::AuthPromptCard),
    )
}
