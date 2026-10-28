//! `/scope`: the default operation scope, and scopes kept as objects.
//!
//! A scope object is a `fava::Scope` the person built with `/scope new`. It holds only what was
//! given; every other field inherits the default scope when an operation uses it, so
//! `/scope apply` after `/scope new` still reaches a scope that did not set that field.

use std::collections::{BTreeMap, BTreeSet};

use clap::Subcommand;
use fava::{Scope, Setting};
use fava_primitives::{PublicKey, RelayUrl};

use crate::{
    Binding, CommandError, Edit, ObjectId, ObjectRef, Objects, Output, Session, parse_public_key,
};

/// `/scope`: change the default scope, or make a scope object.
#[derive(Subcommand)]
pub enum ScopeCommand {
    /// Adds relays later operations ask unless they name their own.
    Apply {
        #[arg(long = "relay", required = true)]
        relays: Vec<RelayUrl>,
    },
    /// Makes a scope and returns it. A field not given inherits the default scope. It reads as
    /// `{ account, relays, exclusive_relays }`, each `null` when inherited.
    New {
        /// Relays asked in addition to the ones the routers choose (`Scope::on_relays`, as in
        /// `/scope apply`). Repeat.
        #[arg(long = "relay", conflicts_with = "exclusive_relays")]
        relays: Vec<RelayUrl>,
        /// The complete set of relays asked; routers are not used, and events are admitted only
        /// from these relays (`Scope::exclusive_relays`, which also clears `relays`). Repeat.
        #[arg(long = "exclusive-relay")]
        exclusive_relays: Vec<RelayUrl>,
        /// The account whose connections the scope's operations use (`Scope::account`).
        #[arg(long, value_parser = parse_public_key)]
        account: Option<PublicKey>,
    },
}

impl ScopeCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::Apply { relays } => {
                let relays: BTreeSet<_> = relays.into_iter().collect();
                session
                    .fava()
                    .apply(Scope::new().with_on_relays(relays.clone()));
                Ok(Output::record([("relays", relay_list(&relays))]).into())
            }
            Self::New {
                relays,
                exclusive_relays,
                account,
            } => {
                let mut scope = Scope::new();
                if let Some(account) = account {
                    scope = scope.with_account(account);
                }
                if !relays.is_empty() {
                    scope = scope.with_on_relays(relays);
                }
                if !exclusive_relays.is_empty() {
                    scope = scope.with_exclusive_relays(exclusive_relays);
                }
                let id = session.new_object::<ScopeObjects>();
                session.state::<ScopeObjects>().0.insert(id, scope);
                Ok(ObjectRef::App(id).into())
            }
        }
    }
}

fn relay_list(relays: &BTreeSet<RelayUrl>) -> Output {
    Output::List(relays.iter().map(Into::into).collect())
}

/// A clearable setting as `/inspect` shows it: `null` when inherited.
fn setting<T>(setting: Setting<T>, shown: impl FnOnce(T) -> Output) -> Output {
    match setting {
        Setting::Inherit => Output::Null,
        Setting::Set(value) => shown(value),
        Setting::Clear => Output::Text("cleared".into()),
    }
}

/// `/inspect`'s record for a scope, read from what the scope was given.
fn shown(scope: &Scope) -> Output {
    Output::record([
        ("account", setting(scope.account(), Output::from)),
        ("relays", scope.on_relays().map_or(Output::Null, relay_list)),
        (
            "exclusive_relays",
            setting(scope.exclusive_relays(), relay_list),
        ),
    ])
}

/// The session's scope objects.
#[derive(Default)]
pub(crate) struct ScopeObjects(BTreeMap<ObjectId, Scope>);

impl ScopeObjects {
    pub(crate) fn get(&self, id: ObjectId) -> Result<&Scope, CommandError> {
        self.0
            .get(&id)
            .ok_or_else(|| CommandError::new("not a scope: expected a `/scope new` result"))
    }
}

impl Objects for ScopeObjects {
    fn inspect(&self, id: ObjectId) -> Result<Output, CommandError> {
        self.get(id).map(shown)
    }

    fn edit(&mut self, id: ObjectId, _: &str, _: Edit) -> Result<(), CommandError> {
        self.get(id)?;
        Err(CommandError::new(
            "a scope is not edited; make another with /scope new",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    #[test]
    fn a_scope_shows_given_fields_and_null_for_inherited_ones() {
        let shown = shown(&Scope::new().with_on_relays([relay("a")]));
        assert_eq!(
            shown,
            Output::record([
                ("account", Output::Null),
                ("relays", relay_list(&BTreeSet::from([relay("a")]))),
                ("exclusive_relays", Output::Null),
            ])
        );
    }
}
