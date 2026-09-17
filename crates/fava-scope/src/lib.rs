//! Partial and resolved operation context for Fava.

use std::collections::BTreeSet;

use nostr::prelude::{PublicKey, RelayUrl};

/// One partial field update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Update<T> {
    /// Keep the value from the outer scope or current defaults.
    #[default]
    Inherit,
    /// Replace the inherited value.
    Set(T),
}

impl<T> Update<T> {
    pub fn set(value: T) -> Self {
        Self::Set(value)
    }

    pub const fn setting(&self) -> Option<&T> {
        match self {
            Self::Inherit => None,
            Self::Set(value) => Some(value),
        }
    }
}

/// Partial source configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sources {
    /// Whether the operation creates relay REQs or publication deliveries.
    pub relays: Option<bool>,
    /// Relay URLs on which the operation explicitly creates relay work.
    pub on_relays: Option<BTreeSet<RelayUrl>>,
    /// Relay sources admitted by reads and destinations admitted by writes.
    pub exclusive_relays: Update<Option<BTreeSet<RelayUrl>>>,
    /// Whether existing stored matches participate.
    pub cache: Option<bool>,
    /// Whether routers may add relay URLs.
    pub routing: Option<bool>,
}

/// Partial operation context.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    /// Account override. Update::Set(None) clears an existing override.
    pub account: Update<Option<PublicKey>>,
    /// Source configuration.
    pub sources: Sources,
}

impl Scope {
    pub fn new() -> Self {
        Self::default()
    }

    /// Composes inner over this scope.
    pub fn merge(&self, inner: &Self) -> Self {
        let outer = self.normalized();
        let inner = inner.normalized();
        Self {
            account: choose(&outer.account, &inner.account),
            sources: Sources {
                relays: inner.sources.relays.or(outer.sources.relays),
                on_relays: inner.sources.on_relays.or(outer.sources.on_relays),
                exclusive_relays: choose(
                    &outer.sources.exclusive_relays,
                    &inner.sources.exclusive_relays,
                ),
                cache: inner.sources.cache.or(outer.sources.cache),
                routing: inner.sources.routing.or(outer.sources.routing),
            },
        }
    }

    /// Resolves this partial context against the root defaults.
    pub fn resolve(&self) -> ResolvedScope {
        let mut resolved = ResolvedScope::default();
        resolved.apply(self);
        resolved
    }

    fn normalized(&self) -> Self {
        let mut normalized = self.clone();
        let supplied_on_relays = self.sources.on_relays.is_some();
        let supplied_exclusive_relays = self.sources.exclusive_relays.setting().is_some();
        if !supplied_on_relays && let Update::Set(Some(relays)) = &self.sources.exclusive_relays {
            normalized.sources.on_relays = Some(relays.clone());
        }
        if normalized.sources.routing.is_none() && (supplied_on_relays || supplied_exclusive_relays)
        {
            normalized.sources.routing = Some(false);
        }
        normalized
    }
}

fn choose<T: Clone>(outer: &Update<T>, inner: &Update<T>) -> Update<T> {
    match inner {
        Update::Inherit => outer.clone(),
        Update::Set(value) => Update::Set(value.clone()),
    }
}

/// One fully resolved operation context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedScope {
    account: Option<PublicKey>,
    relays: bool,
    on_relays: BTreeSet<RelayUrl>,
    exclusive_relays: Option<BTreeSet<RelayUrl>>,
    cache: bool,
    routing: bool,
}

impl Default for ResolvedScope {
    fn default() -> Self {
        Self {
            account: None,
            relays: true,
            on_relays: BTreeSet::new(),
            exclusive_relays: None,
            cache: true,
            routing: true,
        }
    }
}

impl ResolvedScope {
    /// Applies a partial Scope to this resolved value.
    pub fn apply(&mut self, scope: &Scope) {
        let scope = scope.normalized();
        if let Update::Set(account) = scope.account {
            self.account = account;
        }
        if let Some(relays) = scope.sources.relays {
            self.relays = relays;
        }
        if let Some(on_relays) = scope.sources.on_relays {
            self.on_relays = on_relays;
        }
        if let Update::Set(exclusive_relays) = scope.sources.exclusive_relays {
            self.exclusive_relays = exclusive_relays;
        }
        if let Some(cache) = scope.sources.cache {
            self.cache = cache;
        }
        if let Some(routing) = scope.sources.routing {
            self.routing = routing;
        }
    }

    pub const fn account(&self) -> Option<PublicKey> {
        self.account
    }

    pub const fn relays(&self) -> bool {
        self.relays
    }

    pub const fn on_relays(&self) -> &BTreeSet<RelayUrl> {
        &self.on_relays
    }

    pub const fn exclusive_relays(&self) -> Option<&BTreeSet<RelayUrl>> {
        self.exclusive_relays.as_ref()
    }

    pub const fn cache(&self) -> bool {
        self.cache
    }

    pub const fn routing(&self) -> bool {
        self.routing
    }
}

#[cfg(test)]
mod tests {
    use super::{ResolvedScope, Scope, Sources, Update};
    use nostr::prelude::{Keys, RelayUrl};
    use std::collections::BTreeSet;

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    #[test]
    fn root_defaults_preserve_ordinary_behavior() {
        let resolved = Scope::new().resolve();
        assert_eq!(resolved, ResolvedScope::default());
        assert_eq!(resolved.account(), None);
        assert!(resolved.relays());
        assert!(resolved.on_relays().is_empty());
        assert_eq!(resolved.exclusive_relays(), None);
        assert!(resolved.cache());
        assert!(resolved.routing());
    }

    #[test]
    fn partial_fields_leave_unrelated_defaults_alone() {
        let bob = Keys::generate().public_key();
        let resolved = Scope {
            account: Update::set(Some(bob)),
            sources: Sources {
                cache: Some(false),
                ..Sources::default()
            },
        }
        .resolve();

        assert_eq!(resolved.account(), Some(bob));
        assert!(!resolved.cache());
        assert!(resolved.relays());
        assert!(resolved.routing());
    }

    #[test]
    fn account_and_exclusive_relays_can_be_cleared() {
        let bob = Keys::generate().public_key();
        let mut resolved = Scope {
            account: Update::set(Some(bob)),
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay("one")]))),
                ..Sources::default()
            },
        }
        .resolve();

        resolved.apply(&Scope {
            account: Update::set(None),
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
        });

        assert_eq!(resolved.account(), None);
        assert_eq!(resolved.exclusive_relays(), None);
    }

    #[test]
    fn exclusive_relays_alone_supply_on_relays_and_disable_routing() {
        let relays = BTreeSet::from([relay("one"), relay("two")]);
        let resolved = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        assert_eq!(resolved.on_relays(), &relays);
        assert_eq!(resolved.exclusive_relays(), Some(&relays));
        assert!(!resolved.routing());
    }

    #[test]
    fn explicit_on_relays_remain_independent_from_exclusive_relays() {
        let on = BTreeSet::from([relay("one")]);
        let exclusive = BTreeSet::from([relay("one"), relay("two")]);
        let resolved = Scope {
            sources: Sources {
                on_relays: Some(on.clone()),
                exclusive_relays: Update::set(Some(exclusive.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        assert_eq!(resolved.on_relays(), &on);
        assert_eq!(resolved.exclusive_relays(), Some(&exclusive));
        assert!(!resolved.routing());
    }

    #[test]
    fn explicit_routing_wins_over_url_implied_false() {
        let resolved = Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay("one")])),
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        assert!(resolved.routing());
    }

    #[test]
    fn empty_on_relays_clear_explicit_work() {
        let mut resolved = Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay("one")])),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        resolved.apply(&Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::new()),
                ..Sources::default()
            },
            ..Scope::default()
        });

        assert!(resolved.on_relays().is_empty());
        assert!(!resolved.routing());
    }

    #[test]
    fn merge_normalizes_each_scope_before_composition() {
        let one = BTreeSet::from([relay("one")]);
        let two = BTreeSet::from([relay("two")]);
        let outer = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(one)),
                cache: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        };
        let inner = Scope {
            sources: Sources {
                on_relays: Some(two.clone()),
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        };

        let resolved = outer.merge(&inner).resolve();
        assert_eq!(resolved.on_relays(), &two);
        assert!(resolved.routing());
        assert!(!resolved.cache());
    }

    #[test]
    fn disabling_relay_work_retains_other_source_values() {
        let relays = BTreeSet::from([relay("one")]);
        let resolved = Scope {
            sources: Sources {
                relays: Some(false),
                exclusive_relays: Update::set(Some(relays.clone())),
                cache: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        assert!(!resolved.relays());
        assert_eq!(resolved.on_relays(), &relays);
        assert_eq!(resolved.exclusive_relays(), Some(&relays));
        assert!(!resolved.cache());
    }

    #[test]
    fn clearing_exclusive_relays_retains_prior_normalized_values() {
        let relays = BTreeSet::from([relay("one")]);
        let mut resolved = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        resolved.apply(&Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });

        assert_eq!(resolved.exclusive_relays(), None);
        assert_eq!(resolved.on_relays(), &relays);
        assert!(!resolved.routing());
    }

    #[test]
    fn later_exclusive_only_scope_overwrites_explicit_source_values() {
        let first = BTreeSet::from([relay("one")]);
        let second = BTreeSet::from([relay("two")]);
        let mut resolved = Scope {
            sources: Sources {
                on_relays: Some(first),
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        resolved.apply(&Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(second.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        });

        assert_eq!(resolved.exclusive_relays(), Some(&second));
        assert_eq!(resolved.on_relays(), &second);
        assert!(!resolved.routing());
    }

    #[test]
    fn reset_values_can_be_spread_across_ordered_scopes() {
        let relays = BTreeSet::from([relay("one")]);
        let mut resolved = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays)),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        resolved.apply(&Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });
        resolved.apply(&Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::new()),
                ..Sources::default()
            },
            ..Scope::default()
        });
        resolved.apply(&Scope {
            sources: Sources {
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        });

        assert_eq!(resolved.exclusive_relays(), None);
        assert!(resolved.on_relays().is_empty());
        assert!(resolved.routing());
    }

    #[test]
    fn later_on_relays_only_scope_reapplies_routing_false() {
        let relays = BTreeSet::from([relay("one")]);
        let mut resolved = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays)),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        resolved.apply(&Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });
        resolved.apply(&Scope {
            sources: Sources {
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        });
        resolved.apply(&Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::new()),
                ..Sources::default()
            },
            ..Scope::default()
        });

        assert_eq!(resolved.exclusive_relays(), None);
        assert!(resolved.on_relays().is_empty());
        assert!(!resolved.routing());
    }

    #[test]
    fn routing_only_after_clear_retains_prior_on_relays() {
        let relays = BTreeSet::from([relay("one")]);
        let mut resolved = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        resolved.apply(&Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });
        resolved.apply(&Scope {
            sources: Sources {
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        });

        assert_eq!(resolved.exclusive_relays(), None);
        assert_eq!(resolved.on_relays(), &relays);
        assert!(resolved.routing());
    }

    #[test]
    fn one_scope_can_explicitly_reset_all_source_values() {
        let relays = BTreeSet::from([relay("one")]);
        let mut resolved = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays)),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();

        resolved.apply(&Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(None),
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        });

        assert_eq!(resolved.exclusive_relays(), None);
        assert!(resolved.on_relays().is_empty());
        assert!(resolved.routing());
    }

    #[test]
    fn equal_explicit_and_derived_values_have_equal_future_behavior() {
        let relays = BTreeSet::from([relay("one")]);
        let mut derived = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();
        let mut explicit = Scope {
            sources: Sources {
                on_relays: Some(relays.clone()),
                exclusive_relays: Update::set(Some(relays)),
                routing: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        }
        .resolve();
        assert_eq!(derived, explicit);

        let later = Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        };
        derived.apply(&later);
        explicit.apply(&later);

        assert_eq!(derived, explicit);
        assert_eq!(derived.exclusive_relays(), None);
        assert_eq!(derived.on_relays(), &BTreeSet::from([relay("one")]));
        assert!(derived.routing());
    }
}
