//! `/scope`: the default operation scope, and scopes kept as objects.
//!
//! A scope object is a `fava::Scope` the person built with `/scope new`. It holds only what was
//! given; every other field inherits the default scope when an operation uses it, so
//! `/scope apply` after `/scope new` still reaches a scope that did not set that field.

use std::collections::{BTreeMap, BTreeSet};

use clap::Subcommand;
use fava::Scope;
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
        /// Relays asked in addition to the ones the routers choose (`Sources::on_relays`, as in
        /// `/scope apply`). Repeat.
        #[arg(long = "relay")]
        relays: Vec<RelayUrl>,
        /// The complete set of relays asked; routers are not used, and events are admitted only
        /// from these relays and `--relay` ones (`Sources::exclusive_relays`). Repeat.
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
                session.fava().apply(Scope::new().on_relays(relays.clone()));
                Ok(Output::record([("relays", relay_list(&relays))]).into())
            }
            Self::New {
                relays,
                exclusive_relays,
                account,
            } => {
                let relays = given(relays);
                let exclusive_relays = given(exclusive_relays);
                // `fava::Scope` is write-only, so the object keeps what was given to show it.
                let shown = Output::record([
                    ("account", account.map_or(Output::Null, Output::from)),
                    ("relays", relays.as_ref().map_or(Output::Null, relay_list)),
                    (
                        "exclusive_relays",
                        exclusive_relays.as_ref().map_or(Output::Null, relay_list),
                    ),
                ]);
                let mut scope = Scope::new();
                if let Some(account) = account {
                    scope = scope.account(account);
                }
                if let Some(relays) = relays {
                    scope = scope.on_relays(relays);
                }
                if let Some(relays) = exclusive_relays {
                    scope = scope.exclusive_relays(relays);
                }
                let id = session.new_object::<ScopeObjects>();
                session.state::<ScopeObjects>().0.insert(id, (scope, shown));
                Ok(ObjectRef::App(id).into())
            }
        }
    }
}

fn given(relays: Vec<RelayUrl>) -> Option<BTreeSet<RelayUrl>> {
    (!relays.is_empty()).then(|| relays.into_iter().collect())
}

fn relay_list(relays: &BTreeSet<RelayUrl>) -> Output {
    Output::List(relays.iter().map(Into::into).collect())
}

/// The session's scope objects, each with the record `/inspect` shows for it.
#[derive(Default)]
pub(crate) struct ScopeObjects(BTreeMap<ObjectId, (Scope, Output)>);

impl ScopeObjects {
    pub(crate) fn get(&self, id: ObjectId) -> Result<&Scope, CommandError> {
        self.entry(id).map(|(scope, _)| scope)
    }

    fn entry(&self, id: ObjectId) -> Result<&(Scope, Output), CommandError> {
        self.0
            .get(&id)
            .ok_or_else(|| CommandError::new("not a scope: expected a `/scope new` result"))
    }
}

impl Objects for ScopeObjects {
    fn inspect(&self, id: ObjectId) -> Result<Output, CommandError> {
        self.entry(id).map(|(_, shown)| shown.clone())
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
    fn a_relay_flag_not_given_inherits_and_one_given_sets() {
        assert_eq!(given(Vec::new()), None);
        assert_eq!(
            given(vec![relay("a"), relay("a"), relay("b")]),
            Some(BTreeSet::from([relay("a"), relay("b")]))
        );
    }
}
