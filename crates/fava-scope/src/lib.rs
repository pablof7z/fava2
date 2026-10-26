//! Partial and resolved operation context for fava.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;

use fava_primitives::{PublicKey, RelayUrl};
use serde::{Deserialize, Serialize};

/// One partial field update.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update<T> {
    /// Keep the value from the outer scope or current defaults.
    #[default]
    Inherit,
    /// Replace the inherited value.
    Set(T),
}

impl<T> Update<T> {
    /// Builds a `Set` carrying this value.
    pub fn set(value: T) -> Self {
        Self::Set(value)
    }

    /// The set value, or `None` while inheriting.
    pub const fn value(&self) -> Option<&T> {
        match self {
            Self::Inherit => None,
            Self::Set(value) => Some(value),
        }
    }
}

/// Partial source configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sources {
    /// Whether the operation creates relay REQs or publication deliveries.
    pub use_relays: Option<bool>,
    /// Relay URLs used in addition to destinations discovered by routers.
    pub on_relays: Option<BTreeSet<RelayUrl>>,
    /// The complete relay work set; supplying it suppresses routers.
    /// Reads admit events accepted or returned on a REQ by either relay set.
    pub exclusive_relays: Update<Option<BTreeSet<RelayUrl>>>,
}

/// Partial operation context.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    /// Account override. Update::Set(None) clears an existing override.
    pub account: Update<Option<PublicKey>>,
    /// Source configuration.
    pub sources: Sources,
}

/// One fully resolved operation context.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResolvedScope {
    account: Option<PublicKey>,
    relays: bool,
    on_relays: BTreeSet<RelayUrl>,
    exclusive_relays: Option<BTreeSet<RelayUrl>>,
}

impl Default for ResolvedScope {
    /// The root defaults: no account override, relay work on, no additive or exclusive relays.
    fn default() -> Self {
        Self {
            account: None,
            relays: true,
            on_relays: BTreeSet::new(),
            exclusive_relays: None,
        }
    }
}

impl From<Scope> for ResolvedScope {
    /// Resolves a `Scope` against the root defaults, as if applied to `ResolvedScope::default()`.
    fn from(scope: Scope) -> Self {
        let mut resolved = Self::default();
        resolved.apply(&scope);
        resolved
    }
}

impl ResolvedScope {
    /// Applies supplied values without changing either relay set implicitly:
    ///
    /// ```rust
    /// use std::collections::BTreeSet;
    ///
    /// use fava_primitives::RelayUrl;
    /// use fava_scope::{ResolvedScope, Scope, Sources, Update};
    ///
    /// let on: RelayUrl = "wss://on.example".parse().unwrap();
    /// let exclusive: RelayUrl = "wss://exclusive.example".parse().unwrap();
    /// let mut resolved = ResolvedScope::from(Scope {
    ///     sources: Sources {
    ///         on_relays: Some(BTreeSet::from([on.clone()])),
    ///         exclusive_relays: Update::set(Some(BTreeSet::from([exclusive]))),
    ///         ..Default::default()
    ///     },
    ///     ..Default::default()
    /// });
    /// assert!(!resolved.uses_routers()); // the exclusive set suppresses routers
    ///
    /// // A later `apply` clearing only `exclusive_relays` restores routing, and leaves
    /// // `on_relays` exactly as an earlier `apply` left it.
    /// resolved.apply(&Scope {
    ///     sources: Sources {
    ///         exclusive_relays: Update::set(None),
    ///         ..Default::default()
    ///     },
    ///     ..Default::default()
    /// });
    /// assert!(resolved.uses_routers());
    /// assert_eq!(resolved.on_relays(), &BTreeSet::from([on]));
    /// ```
    pub fn apply(&mut self, scope: &Scope) {
        if let Update::Set(account) = scope.account {
            self.account = account;
        }
        if let Some(use_relays) = scope.sources.use_relays {
            self.relays = use_relays;
        }
        if let Some(on_relays) = &scope.sources.on_relays {
            self.on_relays = on_relays.clone();
        }
        if let Update::Set(exclusive_relays) = &scope.sources.exclusive_relays {
            self.exclusive_relays = exclusive_relays.clone();
        }
    }

    /// Who signs and publishes for this operation, and which `(relay URL, account)` connection
    /// its reads and publishes use.
    pub const fn account(&self) -> Option<PublicKey> {
        self.account
    }

    /// Whether the operation does relay work at all.
    pub const fn uses_relays(&self) -> bool {
        self.relays
    }

    /// Relay URLs used in addition to whatever routers pick.
    pub const fn on_relays(&self) -> &BTreeSet<RelayUrl> {
        &self.on_relays
    }

    /// The complete relay work set, when one was supplied; its presence suppresses routers.
    pub const fn exclusive_relays(&self) -> Option<&BTreeSet<RelayUrl>> {
        self.exclusive_relays.as_ref()
    }

    /// Explicit destinations: the exclusive set when present, otherwise on_relays.
    pub fn work_relays(&self) -> &BTreeSet<RelayUrl> {
        self.exclusive_relays.as_ref().unwrap_or(&self.on_relays)
    }

    /// Router discovery participates only without an exclusive set and with relay work enabled.
    pub fn uses_routers(&self) -> bool {
        self.relays && self.exclusive_relays.is_none()
    }

    /// Whether a publication has somewhere to go: relay work is enabled and either the work set
    /// is non-empty or routers may discover destinations. Publishing refuses a scope without one
    /// with `NoDeliveryPath`; the scope itself stays valid.
    pub fn has_delivery_path(&self) -> bool {
        self.relays && (!self.work_relays().is_empty() || self.uses_routers())
    }

    /// Read admission is unrestricted without exclusivity; otherwise both relay sets qualify.
    /// This is distinct from the network work set.
    pub fn admitted_relays(&self) -> Option<BTreeSet<RelayUrl>> {
        self.exclusive_relays
            .as_ref()
            .map(|exclusive| exclusive.union(&self.on_relays).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{ResolvedScope, Scope, Sources, Update};
    use fava_primitives::RelayUrl;
    use fava_test_support::TestAccount;
    use std::collections::BTreeSet;

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    #[test]
    fn on_relays_is_additive_without_constraining_read_admission() {
        let on = BTreeSet::from([relay("one")]);
        let resolved = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(on.clone()),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(resolved.work_relays(), &on);
        assert!(resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), None);
    }

    #[test]
    fn exclusive_controls_work_while_both_sets_control_admission() {
        let on = BTreeSet::from([relay("a"), relay("b")]);
        let exclusive = BTreeSet::from([relay("b"), relay("c")]);
        let resolved = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(on.clone()),
                exclusive_relays: Update::set(Some(exclusive.clone())),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(resolved.on_relays(), &on);
        assert_eq!(resolved.work_relays(), &exclusive);
        assert!(!resolved.uses_routers());
        assert_eq!(
            resolved.admitted_relays(),
            Some(on.union(&exclusive).cloned().collect())
        );
    }

    #[test]
    fn empty_exclusive_retains_on_admission_without_demand_or_discovery() {
        let on = BTreeSet::from([relay("a")]);
        let resolved = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(on.clone()),
                exclusive_relays: Update::set(Some(BTreeSet::new())),
                ..Default::default()
            },
            ..Default::default()
        });
        assert!(resolved.work_relays().is_empty());
        assert!(!resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), Some(on));
    }

    #[test]
    fn clearing_exclusive_restores_discovery_without_rewriting_on() {
        let on = BTreeSet::from([relay("a")]);
        let mut resolved = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(on.clone()),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay("b")]))),
                ..Default::default()
            },
            ..Default::default()
        });
        resolved.apply(&Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(resolved.work_relays(), &on);
        assert!(resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), None);
    }

    #[test]
    fn applying_a_partial_scope_preserves_account_and_independent_relay_sets() {
        let account = TestAccount::new("alice").public_key();
        let outer = Scope {
            account: Update::set(Some(account)),
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay("a")])),
                ..Default::default()
            },
        };
        let inner = Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay("b")]))),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut layered = ResolvedScope::from(outer);
        layered.apply(&inner);
        assert_eq!(layered.account(), Some(account));
        assert_eq!(layered.on_relays(), &BTreeSet::from([relay("a")]));
        assert_eq!(layered.work_relays(), &BTreeSet::from([relay("b")]));
    }

    #[test]
    fn delivery_path_needs_relay_work_and_a_target_or_routers() {
        let with = |use_relays, exclusive: Option<BTreeSet<RelayUrl>>| {
            ResolvedScope::from(Scope {
                sources: Sources {
                    use_relays,
                    exclusive_relays: Update::set(exclusive),
                    ..Default::default()
                },
                ..Default::default()
            })
        };
        assert!(with(None, None).has_delivery_path());
        assert!(with(None, Some(BTreeSet::from([relay("a")]))).has_delivery_path());
        assert!(!with(None, Some(BTreeSet::new())).has_delivery_path());
        assert!(!with(Some(false), None).has_delivery_path());
        assert!(!with(Some(false), Some(BTreeSet::from([relay("a")]))).has_delivery_path());
    }

    #[test]
    fn disabling_relays_suppresses_discovery_without_changing_admission() {
        let resolved = ResolvedScope::from(Scope {
            sources: Sources {
                use_relays: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
        assert!(!resolved.uses_relays());
        assert!(!resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), None);
    }
}
