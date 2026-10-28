//! `/scope`: the default operation scope, and scopes kept as objects.
//!
//! A scope object is a `fava::Scope` the person built with `/scope new`. It holds only what was
//! given; every other field inherits the default scope when an operation uses it, so
//! `/scope apply` after `/scope new` still reaches a scope that did not set that field.

use std::collections::{BTreeMap, BTreeSet};

use clap::Subcommand;
use fava::{Scope, Sources, Update};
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
                session.fava().apply(default_relay_scope(relays.clone()));
                Ok(Output::record([("relays", relay_list(&relays))]).into())
            }
            Self::New {
                relays,
                exclusive_relays,
                account,
            } => {
                let scope = Scope {
                    account: account.map_or(Update::Inherit, |account| Update::set(Some(account))),
                    sources: Sources {
                        on_relays: given(relays),
                        exclusive_relays: given(exclusive_relays)
                            .map_or(Update::Inherit, |relays| Update::set(Some(relays))),
                        ..Default::default()
                    },
                };
                let id = session.new_object::<ScopeObjects>();
                session.state::<ScopeObjects>().0.insert(id, scope);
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

fn default_relay_scope(relays: BTreeSet<RelayUrl>) -> Scope {
    Scope {
        sources: Sources {
            on_relays: Some(relays),
            ..Default::default()
        },
        ..Default::default()
    }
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
        let scope = self.get(id)?;
        let account = scope
            .account
            .value()
            .copied()
            .flatten()
            .map_or(Output::Null, Output::from);
        let relays = scope
            .sources
            .on_relays
            .as_ref()
            .map_or(Output::Null, relay_list);
        let exclusive = scope
            .sources
            .exclusive_relays
            .value()
            .and_then(Option::as_ref)
            .map_or(Output::Null, relay_list);
        Ok(Output::record([
            ("account", account),
            ("relays", relays),
            ("exclusive_relays", exclusive),
        ]))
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
    fn default_scope_adds_its_relays_without_making_them_exclusive() {
        let first = relay("first");
        let second = relay("second");
        let scope = default_relay_scope(BTreeSet::from([first.clone(), second.clone()]));

        assert_eq!(
            scope.sources.on_relays,
            Some(BTreeSet::from([first, second]))
        );
        assert_eq!(scope.sources.exclusive_relays, Update::Inherit);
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
