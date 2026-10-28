//! Partial and resolved operation context for fava.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;

use fava_primitives::{PublicKey, RelayUrl};
use serde::{Deserialize, Serialize};

/// Partial operation context. Each setting not given inherits the outer scope or the current
/// defaults; `clear_account` and `clear_exclusive_relays` remove an inherited value.
///
/// ```rust
/// use fava_primitives::RelayUrl;
/// use fava_scope::Scope;
/// # let bob = fava_test_support::TestAccount::new("bob").public_key();
///
/// let relay1: RelayUrl = "wss://relay1.example".parse().unwrap();
/// let bob_on_relay1 = Scope::new().account(bob).on_relays([relay1]);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    /// `None` inherits; `Some(None)` clears an inherited account override.
    account: Option<Option<PublicKey>>,
    use_relays: Option<bool>,
    on_relays: Option<BTreeSet<RelayUrl>>,
    /// `None` inherits; `Some(None)` clears an inherited exclusive set.
    exclusive_relays: Option<Option<BTreeSet<RelayUrl>>>,
}

impl Scope {
    /// A scope that sets nothing: every setting inherits. The only way to start one, so there is
    /// no `Default`.
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self {
            account: None,
            use_relays: None,
            on_relays: None,
            exclusive_relays: None,
        }
    }

    /// Who signs and publishes, and whose relay connections reads and publishes use.
    #[must_use]
    pub const fn account(mut self, account: PublicKey) -> Self {
        self.account = Some(Some(account));
        self
    }

    /// Removes an inherited account override, leaving no account.
    #[must_use]
    pub const fn clear_account(mut self) -> Self {
        self.account = Some(None);
        self
    }

    /// Whether the operation does relay work at all: `false` opens no REQ and delivers nothing.
    #[must_use]
    pub const fn use_relays(mut self, use_relays: bool) -> Self {
        self.use_relays = Some(use_relays);
        self
    }

    /// Relays used in addition to the destinations routers discover. Replaces the inherited set;
    /// an empty set clears it.
    #[must_use]
    pub fn on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.on_relays = Some(relays.into_iter().collect());
        self
    }

    /// The complete relay work set; routers are not consulted, even when it is empty (an empty set
    /// does no relay work; `clear_exclusive_relays` is what restores routing). Reads
    /// admit events accepted or returned on a REQ by a relay in this set or in `on_relays`.
    #[must_use]
    pub fn exclusive_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.exclusive_relays = Some(Some(relays.into_iter().collect()));
        self
    }

    /// Removes an inherited exclusive set, so routers participate again.
    #[must_use]
    pub fn clear_exclusive_relays(mut self) -> Self {
        self.exclusive_relays = Some(None);
        self
    }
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
    /// use fava_scope::{ResolvedScope, Scope};
    ///
    /// let on: RelayUrl = "wss://on.example".parse().unwrap();
    /// let exclusive: RelayUrl = "wss://exclusive.example".parse().unwrap();
    /// let mut resolved =
    ///     ResolvedScope::from(Scope::new().on_relays([on.clone()]).exclusive_relays([exclusive]));
    /// assert!(!resolved.uses_routers()); // the exclusive set suppresses routers
    ///
    /// // A later `apply` clearing only `exclusive_relays` restores routing, and leaves
    /// // `on_relays` exactly as an earlier `apply` left it.
    /// resolved.apply(&Scope::new().clear_exclusive_relays());
    /// assert!(resolved.uses_routers());
    /// assert_eq!(resolved.on_relays(), &BTreeSet::from([on]));
    /// ```
    pub fn apply(&mut self, scope: &Scope) {
        if let Some(account) = scope.account {
            self.account = account;
        }
        if let Some(use_relays) = scope.use_relays {
            self.relays = use_relays;
        }
        if let Some(on_relays) = &scope.on_relays {
            self.on_relays = on_relays.clone();
        }
        if let Some(exclusive_relays) = &scope.exclusive_relays {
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
    use super::{ResolvedScope, Scope};
    use fava_primitives::RelayUrl;
    use fava_test_support::TestAccount;
    use std::collections::BTreeSet;

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    #[test]
    fn on_relays_is_additive_without_constraining_read_admission() {
        let on = BTreeSet::from([relay("one")]);
        let resolved = ResolvedScope::from(Scope::new().on_relays(on.clone()));
        assert_eq!(resolved.work_relays(), &on);
        assert!(resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), None);
    }

    #[test]
    fn exclusive_controls_work_while_both_sets_control_admission() {
        let on = BTreeSet::from([relay("a"), relay("b")]);
        let exclusive = BTreeSet::from([relay("b"), relay("c")]);
        let resolved = ResolvedScope::from(
            Scope::new()
                .on_relays(on.clone())
                .exclusive_relays(exclusive.clone()),
        );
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
        let resolved = ResolvedScope::from(
            Scope::new()
                .on_relays(on.clone())
                .exclusive_relays(BTreeSet::new()),
        );
        assert!(resolved.work_relays().is_empty());
        assert!(!resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), Some(on));
    }

    #[test]
    fn clearing_exclusive_restores_discovery_without_rewriting_on() {
        let on = BTreeSet::from([relay("a")]);
        let mut resolved = ResolvedScope::from(
            Scope::new()
                .on_relays(on.clone())
                .exclusive_relays([relay("b")]),
        );
        resolved.apply(&Scope::new().clear_exclusive_relays());
        assert_eq!(resolved.work_relays(), &on);
        assert!(resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), None);
    }

    #[test]
    fn applying_a_partial_scope_preserves_account_and_independent_relay_sets() {
        let account = TestAccount::new("alice").public_key();
        let outer = Scope::new().account(account).on_relays([relay("a")]);
        let inner = Scope::new().exclusive_relays([relay("b")]);
        let mut layered = ResolvedScope::from(outer);
        layered.apply(&inner);
        assert_eq!(layered.account(), Some(account));
        assert_eq!(layered.on_relays(), &BTreeSet::from([relay("a")]));
        assert_eq!(layered.work_relays(), &BTreeSet::from([relay("b")]));
    }

    #[test]
    fn delivery_path_needs_relay_work_and_a_target_or_routers() {
        let off = || Scope::new().use_relays(false);
        let delivers = |scope: Scope| ResolvedScope::from(scope).has_delivery_path();
        assert!(delivers(Scope::new()));
        assert!(delivers(Scope::new().exclusive_relays([relay("a")])));
        assert!(!delivers(Scope::new().exclusive_relays(BTreeSet::new())));
        assert!(!delivers(off()));
        assert!(!delivers(off().exclusive_relays([relay("a")])));
    }

    #[test]
    fn disabling_relays_suppresses_discovery_without_changing_admission() {
        let resolved = ResolvedScope::from(Scope::new().use_relays(false));
        assert!(!resolved.uses_relays());
        assert!(!resolved.uses_routers());
        assert_eq!(resolved.admitted_relays(), None);
    }
}
