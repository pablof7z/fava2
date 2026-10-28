//! `fava_accounts`: `FavaAccounts`, `AccountsSnapshot` and `Account`.

use std::sync::Arc;

use fava_accounts::SignerAvailability;

use super::{native, params, this};
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{Native, Value};

pub fn fava_accounts() -> Module {
    Module {
        name: "fava_accounts",
        types: vec![accounts_type(), snapshot_type(), account_type()],
        functions: Vec::new(),
    }
}

fn key_or_null(key: Option<fava_primitives::PublicKey>) -> Value {
    key.map_or(Value::Null, |key| native!(PublicKey, key))
}

fn accounts_type() -> TypeBinding {
    TypeBinding {
        name: "FavaAccounts",
        functions: vec![
            Function::sync(
                "snapshot",
                Some(Receiver::Ref),
                params![],
                "pub fn snapshot(&self) -> Arc<AccountsSnapshot>",
                "The complete accounts level: the selected account and every known account.",
                |call| Ok(native!(Snapshot, this!(call, Accounts).snapshot())),
            ),
            Function::sync(
                "current_account",
                Some(Receiver::Ref),
                params![],
                "pub fn current_account(&self) -> Option<PublicKey>",
                "The selected account, if one is selected.",
                |call| Ok(key_or_null(this!(call, Accounts).current_account())),
            ),
            Function::sync(
                "add_account",
                Some(Receiver::Ref),
                params![("public_key", "PublicKey")],
                "pub fn add_account(&self, public_key: PublicKey)",
                "Makes a public key known, with no signer.",
                |call| {
                    this!(call, Accounts).add_account(call.public_key(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "add_signer",
                Some(Receiver::Ref),
                params![("signer", "Arc<dyn Signer>")],
                "pub fn add_signer(&self, signer: Arc<dyn Signer>) -> PublicKey",
                "Attaches a signer and returns its account. Selects nothing.",
                |call| {
                    let signer = call.convert(0, |value| match value {
                        Value::Native(Native::Signer(signer)) => Ok(signer.clone()),
                        other => Err(format!(
                            "expected a signer (LocalSigner), got {}",
                            other.type_name()
                        )),
                    })?;
                    Ok(native!(
                        PublicKey,
                        this!(call, Accounts).add_signer(Arc::new(signer))
                    ))
                },
            ),
            Function::sync(
                "remove_account",
                Some(Receiver::Ref),
                params![("public_key", "PublicKey")],
                "pub fn remove_account(&self, public_key: PublicKey) -> Result<(), AccountError>",
                "Forgets an account.",
                |call| {
                    this!(call, Accounts)
                        .remove_account(call.public_key(0)?)
                        .map(|()| Value::Null)
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "select_account",
                Some(Receiver::Ref),
                params![("public_key", "PublicKey")],
                "pub fn select_account(&self, public_key: PublicKey) -> Result<(), AccountError>",
                "Selects a known account as the current account. Signing does not use it.",
                |call| {
                    this!(call, Accounts)
                        .select_account(call.public_key(0)?)
                        .map(|()| Value::Null)
                        .map_err(|error| Failure::call(&error))
                },
            ),
            Function::sync(
                "clear_current_account",
                Some(Receiver::Ref),
                params![],
                "pub fn clear_current_account(&self)",
                "Selects no account.",
                |call| {
                    this!(call, Accounts).clear_current_account();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "refresh_signer_availability",
                Some(Receiver::Ref),
                params![("public_key", "PublicKey")],
                "pub fn refresh_signer_availability(&self, public_key: PublicKey) -> Result<(), AccountError>",
                "Reads the attached signer's availability again.",
                |call| {
                    this!(call, Accounts)
                        .refresh_signer_availability(call.public_key(0)?)
                        .map(|()| Value::Null)
                        .map_err(|error| Failure::call(&error))
                },
            ),
        ],
    }
}

fn snapshot_type() -> TypeBinding {
    TypeBinding {
        name: "AccountsSnapshot",
        functions: vec![
            Function::sync(
                "current",
                Some(Receiver::Ref),
                params![],
                "pub fn current(&self) -> Option<PublicKey>",
                "The selected account, if an account is selected.",
                |call| Ok(key_or_null(this!(call, Snapshot).current())),
            ),
            Function::sync(
                "accounts",
                Some(Receiver::Ref),
                params![],
                "pub fn accounts(&self) -> &[Account]",
                "All known accounts in public-key order.",
                |call| {
                    Ok(Value::List(
                        this!(call, Snapshot)
                            .accounts()
                            .iter()
                            .map(|account| native!(Account, account.clone()))
                            .collect(),
                    ))
                },
            ),
            Function::sync(
                "account",
                Some(Receiver::Ref),
                params![("public_key", "PublicKey")],
                "pub fn account(&self, public_key: PublicKey) -> Option<&Account>",
                "One known account by public key.",
                |call| {
                    Ok(this!(call, Snapshot)
                        .account(call.public_key(0)?)
                        .map_or(Value::Null, |account| native!(Account, account.clone())))
                },
            ),
        ],
    }
}

fn account_type() -> TypeBinding {
    TypeBinding {
        name: "Account",
        functions: vec![
            Function::sync(
                "public_key",
                Some(Receiver::Ref),
                params![],
                "pub fn public_key(&self) -> PublicKey",
                "This account's stable Nostr public key.",
                |call| Ok(native!(PublicKey, this!(call, Account).public_key())),
            ),
            Function::sync(
                "signer_availability",
                Some(Receiver::Ref),
                params![],
                "pub fn signer_availability(&self) -> Option<SignerAvailability>",
                "The attached signer's last reported availability, if any.",
                |call| {
                    Ok(match this!(call, Account).signer_availability() {
                        None => Value::Null,
                        Some(SignerAvailability::Available) => Value::Text("Available".into()),
                        Some(SignerAvailability::Unavailable) => Value::Text("Unavailable".into()),
                    })
                },
            ),
            Function::sync(
                "can_sign",
                Some(Receiver::Ref),
                params![],
                "pub fn can_sign(&self) -> bool",
                "Whether an attached signer is currently available.",
                |call| Ok(Value::Bool(this!(call, Account).can_sign())),
            ),
        ],
    }
}
