//! Partial and resolved operation context for fava.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use fava_primitives::{PublicKey, RelayUrl};
use fava_signer::Signer;

/// Partial operation context. Each setting not given inherits the outer scope or the current
/// defaults; `clear_signer` and `clear_exclusive_relays` remove an inherited value. The
/// getters read back what was set.
///
/// ```rust
/// use fava_primitives::RelayUrl;
/// use fava_scope::{Scope, Setting};
/// # let bob = fava_test_support::TestAccount::new("bob").signer();
///
/// let relay1: RelayUrl = "wss://relay1.example".parse().unwrap();
/// let bob_on_relay1 = Scope::new().with_signer(bob).with_on_relays([relay1]);
/// assert!(matches!(bob_on_relay1.signer(), Setting::Set(_)));
/// assert_eq!(bob_on_relay1.exclusive_relays(), Setting::Inherit);
/// ```
#[derive(Clone)]
pub struct Scope {
    signer: Setting<Arc<dyn Signer>>,
    use_relays: Option<bool>,
    on_relays: Option<BTreeSet<RelayUrl>>,
    exclusive_relays: Setting<BTreeSet<RelayUrl>>,
}

/// What a [`Scope`] says about a setting that can also be cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting<T> {
    /// Not given: the outer scope's value holds.
    Inherit,
    /// Given: replaces the outer scope's value.
    Set(T),
    /// Removes the outer scope's value, leaving none.
    Clear,
}

impl<T> Setting<T> {
    /// Borrows the set value.
    pub const fn as_ref(&self) -> Setting<&T> {
        match self {
            Self::Inherit => Setting::Inherit,
            Self::Set(value) => Setting::Set(value),
            Self::Clear => Setting::Clear,
        }
    }
}

impl Scope {
    /// A scope that sets nothing: every setting inherits. The only way to start one, so there is
    /// no `Default`.
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self {
            signer: Setting::Inherit,
            use_relays: None,
            on_relays: None,
            exclusive_relays: Setting::Inherit,
        }
    }

    /// A scope that sets every setting to the root default: no signer, relay work on, no
    /// on-relays, no exclusive set. It inherits nothing from the app's defaults; later calls
    /// change only what they name.
    ///
    /// ```rust
    /// use fava_scope::{ResolvedScope, Scope};
    ///
    /// let local_only = Scope::root().with_use_relays(false);
    /// let mut resolved = ResolvedScope::from(Scope::new().with_use_relays(true));
    /// resolved.apply(&local_only);
    /// assert!(!resolved.uses_relays());
    /// assert_eq!(ResolvedScope::from(Scope::root()), ResolvedScope::default());
    /// ```
    pub const fn root() -> Self {
        Self {
            signer: Setting::Clear,
            use_relays: Some(true),
            on_relays: Some(BTreeSet::new()),
            exclusive_relays: Setting::Clear,
        }
    }

    /// The signer operations use: it signs, and its public key is the account whose relay
    /// connections reads and publishes use.
    #[must_use]
    pub fn with_signer(mut self, signer: Arc<dyn Signer>) -> Self {
        self.signer = Setting::Set(signer);
        self
    }

    /// Removes an inherited signer, leaving none (a read-only scope).
    #[must_use]
    pub fn clear_signer(mut self) -> Self {
        self.signer = Setting::Clear;
        self
    }

    /// Whether the operation does relay work at all: `false` opens no REQ and delivers nothing.
    #[must_use]
    pub const fn with_use_relays(mut self, use_relays: bool) -> Self {
        self.use_relays = Some(use_relays);
        self
    }

    /// Relays used in addition to the destinations routers discover. Replaces the inherited set;
    /// an empty set clears it. They take effect only while no exclusive set is in effect.
    #[must_use]
    pub fn with_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.on_relays = Some(relays.into_iter().collect());
        self
    }

    /// The complete relay set: the only relays asked and published to, and the only relays whose
    /// events reads admit (once one accepted the event or returned it on a REQ). Routers are not
    /// consulted, even when it is empty (an empty set does no relay work;
    /// `clear_exclusive_relays` is what restores routing). Also clears `on_relays`.
    #[must_use]
    pub fn with_exclusive_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.exclusive_relays = Setting::Set(relays.into_iter().collect());
        self.on_relays = Some(BTreeSet::new());
        self
    }

    /// Removes an inherited exclusive set, so routers participate again.
    #[must_use]
    pub fn clear_exclusive_relays(mut self) -> Self {
        self.exclusive_relays = Setting::Clear;
        self
    }

    /// The signer this scope sets or clears, if either.
    pub const fn signer(&self) -> Setting<&Arc<dyn Signer>> {
        self.signer.as_ref()
    }

    /// Whether this scope turns relay work on or off; `None` inherits.
    pub const fn use_relays(&self) -> Option<bool> {
        self.use_relays
    }

    /// The on-relays this scope sets; `None` inherits. `exclusive_relays` sets them empty.
    pub const fn on_relays(&self) -> Option<&BTreeSet<RelayUrl>> {
        self.on_relays.as_ref()
    }

    /// The exclusive set this scope sets or clears, if either.
    pub const fn exclusive_relays(&self) -> Setting<&BTreeSet<RelayUrl>> {
        self.exclusive_relays.as_ref()
    }
}

/// One fully resolved operation context. Signers compare by identity (the same signer object).
#[derive(Clone)]
pub struct ResolvedScope {
    signer: Option<Arc<dyn Signer>>,
    relays: bool,
    on_relays: BTreeSet<RelayUrl>,
    exclusive_relays: Option<BTreeSet<RelayUrl>>,
}

impl Default for ResolvedScope {
    /// The root defaults: no signer, relay work on, no additive or exclusive relays.
    fn default() -> Self {
        Self {
            signer: None,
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
    /// Applies the values `scope` sets over this context:
    ///
    /// ```rust
    /// use fava_primitives::RelayUrl;
    /// use fava_scope::{ResolvedScope, Scope};
    ///
    /// let on: RelayUrl = "wss://on.example".parse().unwrap();
    /// let exclusive: RelayUrl = "wss://exclusive.example".parse().unwrap();
    /// let mut resolved = ResolvedScope::from(Scope::new().with_on_relays([on]));
    ///
    /// // An exclusive set suppresses routers and clears the on-relays.
    /// resolved.apply(&Scope::new().with_exclusive_relays([exclusive]));
    /// assert!(!resolved.uses_routers());
    /// assert!(resolved.on_relays().is_empty());
    ///
    /// // Clearing it restores routing, with no on-relays.
    /// resolved.apply(&Scope::new().clear_exclusive_relays());
    /// assert!(resolved.uses_routers());
    /// assert!(resolved.work_relays().is_empty());
    /// ```
    pub fn apply(&mut self, scope: &Scope) {
        match &scope.signer {
            Setting::Inherit => {}
            Setting::Set(signer) => self.signer = Some(Arc::clone(signer)),
            Setting::Clear => self.signer = None,
        }
        if let Some(use_relays) = scope.use_relays {
            self.relays = use_relays;
        }
        if let Some(on_relays) = &scope.on_relays {
            self.on_relays = on_relays.clone();
        }
        match &scope.exclusive_relays {
            Setting::Inherit => {}
            Setting::Set(relays) => self.exclusive_relays = Some(relays.clone()),
            Setting::Clear => self.exclusive_relays = None,
        }
    }

    /// The signer this operation signs with, if the scope has one.
    pub const fn signer(&self) -> Option<&Arc<dyn Signer>> {
        self.signer.as_ref()
    }

    /// The signer's public key: whose `(relay URL, account)` connection this operation's reads
    /// and publishes use. Derived from the signer, never stored separately.
    pub fn account(&self) -> Option<PublicKey> {
        self.signer.as_ref().map(|signer| signer.public_key())
    }

    /// Whether the operation does relay work at all.
    pub const fn uses_relays(&self) -> bool {
        self.relays
    }

    /// Relay URLs used in addition to whatever routers pick; unused under an exclusive set.
    pub const fn on_relays(&self) -> &BTreeSet<RelayUrl> {
        &self.on_relays
    }

    /// The complete relay set, when one was supplied; its presence suppresses routers. It is
    /// also read admission: `None` admits events from anywhere, a set admits only events a relay
    /// in it accepted or returned on a REQ.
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
}

fn same_signer(left: &Option<Arc<dyn Signer>>, right: &Option<Arc<dyn Signer>>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => Arc::ptr_eq(left, right),
        (None, None) => true,
        _ => false,
    }
}

impl PartialEq for ResolvedScope {
    fn eq(&self, other: &Self) -> bool {
        same_signer(&self.signer, &other.signer)
            && self.relays == other.relays
            && self.on_relays == other.on_relays
            && self.exclusive_relays == other.exclusive_relays
    }
}

impl Eq for ResolvedScope {}

impl fmt::Debug for ResolvedScope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ResolvedScope")
            .field("account", &self.account())
            .field("relays", &self.relays)
            .field("on_relays", &self.on_relays)
            .field("exclusive_relays", &self.exclusive_relays)
            .finish()
    }
}

impl fmt::Debug for Scope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let signer = match &self.signer {
            Setting::Inherit => Setting::Inherit,
            Setting::Set(signer) => Setting::Set(signer.public_key()),
            Setting::Clear => Setting::Clear,
        };
        formatter
            .debug_struct("Scope")
            .field("signer", &signer)
            .field("use_relays", &self.use_relays)
            .field("on_relays", &self.on_relays)
            .field("exclusive_relays", &self.exclusive_relays)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{ResolvedScope, Scope, Setting};
    use fava_primitives::RelayUrl;
    use fava_signer::Signer;
    use fava_test_support::TestAccount;
    use std::collections::BTreeSet;
    use std::sync::Arc;

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    #[test]
    fn on_relays_is_additive_without_constraining_read_admission() {
        let on = BTreeSet::from([relay("one")]);
        let resolved = ResolvedScope::from(Scope::new().with_on_relays(on.clone()));
        assert_eq!(resolved.work_relays(), &on);
        assert!(resolved.uses_routers());
        assert_eq!(resolved.exclusive_relays(), None);
    }

    #[test]
    fn exclusive_relays_clears_on_relays_and_is_the_only_work_and_admission() {
        let exclusive = BTreeSet::from([relay("b"), relay("c")]);
        let resolved = ResolvedScope::from(
            Scope::new()
                .with_on_relays([relay("a")])
                .with_exclusive_relays(exclusive.clone()),
        );
        assert!(resolved.on_relays().is_empty());
        assert_eq!(resolved.work_relays(), &exclusive);
        assert!(!resolved.uses_routers());
        assert_eq!(resolved.exclusive_relays(), Some(&exclusive));
    }

    #[test]
    fn exclusive_relays_clears_inherited_on_relays() {
        let mut layered = ResolvedScope::from(Scope::new().with_on_relays([relay("a")]));
        layered.apply(&Scope::new().with_exclusive_relays([relay("b")]));
        assert!(layered.on_relays().is_empty());
        layered.apply(&Scope::new().clear_exclusive_relays());
        assert!(layered.work_relays().is_empty());
        assert!(layered.uses_routers());
    }

    #[test]
    fn empty_exclusive_has_no_demand_or_discovery_and_admits_nothing() {
        let resolved = ResolvedScope::from(Scope::new().with_exclusive_relays(BTreeSet::new()));
        assert!(resolved.work_relays().is_empty());
        assert!(!resolved.uses_routers());
        assert_eq!(resolved.exclusive_relays(), Some(&BTreeSet::new()));
    }

    #[test]
    fn applying_a_partial_scope_preserves_unset_settings() {
        let alice = TestAccount::new("alice");
        let outer = Scope::new()
            .with_signer(alice.signer())
            .with_use_relays(false);
        let inner = Scope::new().with_exclusive_relays([relay("b")]);
        let mut layered = ResolvedScope::from(outer);
        layered.apply(&inner);
        assert_eq!(layered.account(), Some(alice.public_key()));
        assert!(!layered.uses_relays());
        assert_eq!(layered.work_relays(), &BTreeSet::from([relay("b")]));
    }

    #[test]
    fn getters_read_back_inherit_set_and_clear() {
        let alice = TestAccount::new("alice");
        let signer: Arc<dyn Signer> = alice.signer();
        let fresh = Scope::new();
        assert!(matches!(fresh.signer(), Setting::Inherit));
        assert_eq!(fresh.use_relays(), None);
        assert_eq!(fresh.on_relays(), None);
        assert_eq!(fresh.exclusive_relays(), Setting::Inherit);

        let on = BTreeSet::from([relay("a")]);
        let set = Scope::new()
            .with_signer(Arc::clone(&signer))
            .with_use_relays(true)
            .with_on_relays(on.clone());
        assert!(matches!(set.signer(), Setting::Set(set) if Arc::ptr_eq(set, &signer)));
        assert_eq!(set.use_relays(), Some(true));
        assert_eq!(set.on_relays(), Some(&on));

        let exclusive = BTreeSet::from([relay("b")]);
        let excl = set.with_exclusive_relays(exclusive.clone());
        assert_eq!(excl.exclusive_relays(), Setting::Set(&exclusive));
        assert_eq!(excl.on_relays(), Some(&BTreeSet::new()));

        let cleared = Scope::new().clear_signer().clear_exclusive_relays();
        assert!(matches!(cleared.signer(), Setting::Clear));
        assert_eq!(cleared.exclusive_relays(), Setting::Clear);
    }

    #[test]
    fn root_overrides_every_inherited_setting_and_later_calls_change_only_theirs() {
        let alice = TestAccount::new("alice");
        let mut app = ResolvedScope::from(
            Scope::new()
                .with_signer(alice.signer())
                .with_use_relays(false)
                .with_exclusive_relays([relay("a")]),
        );
        app.apply(&Scope::root());
        assert_eq!(app, ResolvedScope::default());

        app.apply(&Scope::new().with_signer(alice.signer()));
        app.apply(&Scope::root().with_exclusive_relays([relay("b")]));
        assert!(app.signer().is_none());
        assert_eq!(app.account(), None);
        assert!(app.uses_relays());
        assert_eq!(app.work_relays(), &BTreeSet::from([relay("b")]));

        let root = Scope::root();
        assert!(matches!(root.signer(), Setting::Clear));
        assert_eq!(root.use_relays(), Some(true));
        assert_eq!(root.on_relays(), Some(&BTreeSet::new()));
        assert_eq!(root.exclusive_relays(), Setting::Clear);
    }

    #[test]
    fn delivery_path_needs_relay_work_and_a_target_or_routers() {
        let off = || Scope::new().with_use_relays(false);
        let delivers = |scope: Scope| ResolvedScope::from(scope).has_delivery_path();
        assert!(delivers(Scope::new()));
        assert!(delivers(Scope::new().with_exclusive_relays([relay("a")])));
        assert!(!delivers(
            Scope::new().with_exclusive_relays(BTreeSet::new())
        ));
        assert!(!delivers(off()));
        assert!(!delivers(off().with_exclusive_relays([relay("a")])));
    }

    #[test]
    fn disabling_relays_suppresses_discovery_without_changing_admission() {
        let resolved = ResolvedScope::from(Scope::new().with_use_relays(false));
        assert!(!resolved.uses_relays());
        assert!(!resolved.uses_routers());
        assert_eq!(resolved.exclusive_relays(), None);
    }
}
