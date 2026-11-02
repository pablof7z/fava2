//! Partial and resolved operation context for fava.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use fava_primitives::{PublicKey, RelayUrl};
use fava_signer::Signer;

/// Partial operation context. Each setting not given inherits the outer scope or the current
/// defaults; `clear_session` and `clear_exclusive_relays` remove an inherited value. The
/// getters read back what was set.
///
/// ```rust
/// use fava_primitives::RelayUrl;
/// use fava_scope::{Scope, Setting};
/// # let bob = fava_test_support::TestAccount::new("bob").signer();
///
/// let relay1: RelayUrl = "wss://relay1.example".parse().unwrap();
/// let bob_on_relay1 = Scope::new().with_session(bob).with_on_relays([relay1]);
/// assert!(matches!(bob_on_relay1.session(), Setting::Set(_)));
/// assert_eq!(bob_on_relay1.exclusive_relays(), Setting::Inherit);
/// ```
#[derive(Clone)]
pub struct Scope {
    session: Setting<Session>,
    use_relays: Option<bool>,
    on_relays: Option<BTreeSet<RelayUrl>>,
    exclusive_relays: Setting<BTreeSet<RelayUrl>>,
}

/// Who reads and publishes act as. A signer also signs; a read-only key reads only. Two
/// sessions are equal when they are the same signer object, or the same read-only key; a signer
/// never equals a key.
#[derive(Clone)]
pub enum Session {
    /// Acts as the signer's key and signs with it.
    Signer(Arc<dyn Signer>),
    /// Acts as this key and signs nothing: publishing fails with `NoSigner`.
    ReadOnly(PublicKey),
}

impl Session {
    /// The key this session acts as.
    pub fn public_key(&self) -> PublicKey {
        match self {
            Self::Signer(signer) => signer.public_key(),
            Self::ReadOnly(key) => *key,
        }
    }

    /// The signer, `None` for a read-only session.
    pub const fn signer(&self) -> Option<&Arc<dyn Signer>> {
        match self {
            Self::Signer(signer) => Some(signer),
            Self::ReadOnly(_) => None,
        }
    }
}

impl PartialEq for Session {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Signer(left), Self::Signer(right)) => Arc::ptr_eq(left, right),
            (Self::ReadOnly(left), Self::ReadOnly(right)) => left == right,
            _ => false,
        }
    }
}

impl Eq for Session {}

impl fmt::Debug for Session {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Signer(_) => "Signer",
            Self::ReadOnly(_) => "ReadOnly",
        };
        formatter
            .debug_tuple(kind)
            .field(&self.public_key())
            .finish()
    }
}

impl From<PublicKey> for Session {
    fn from(key: PublicKey) -> Self {
        Self::ReadOnly(key)
    }
}

impl<S: Signer + 'static> From<Arc<S>> for Session {
    fn from(signer: Arc<S>) -> Self {
        Self::Signer(signer)
    }
}

impl From<Arc<dyn Signer>> for Session {
    fn from(signer: Arc<dyn Signer>) -> Self {
        Self::Signer(signer)
    }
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
            session: Setting::Inherit,
            use_relays: None,
            on_relays: None,
            exclusive_relays: Setting::Inherit,
        }
    }

    /// A scope that sets every setting to the root default: no session, relay work on, no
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
            session: Setting::Clear,
            use_relays: Some(true),
            on_relays: Some(BTreeSet::new()),
            exclusive_relays: Setting::Clear,
        }
    }

    /// The session operations act as: a signer (it signs, and its key is who reads and publishes
    /// run as) or a bare public key (a read-only session: publishing fails with `NoSigner`).
    #[must_use]
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.session = Setting::Set(session.into());
        self
    }

    /// Removes an inherited session, leaving none.
    #[must_use]
    pub fn clear_session(mut self) -> Self {
        self.session = Setting::Clear;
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

    /// The session this scope sets or clears, if either.
    pub const fn session(&self) -> Setting<&Session> {
        self.session.as_ref()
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

/// One fully resolved operation context. Its session compares as [`Session`] does.
#[derive(Clone)]
pub struct ResolvedScope {
    session: Option<Session>,
    relays: bool,
    on_relays: BTreeSet<RelayUrl>,
    exclusive_relays: Option<BTreeSet<RelayUrl>>,
}

impl Default for ResolvedScope {
    /// The root defaults: no session, relay work on, no additive or exclusive relays.
    fn default() -> Self {
        Self {
            session: None,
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
        match &scope.session {
            Setting::Inherit => {}
            Setting::Set(session) => self.session = Some(session.clone()),
            Setting::Clear => self.session = None,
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

    /// The signer this operation signs with. `None` for a read-only scope: no session, or a
    /// read-only one.
    pub const fn signer(&self) -> Option<&Arc<dyn Signer>> {
        match &self.session {
            Some(Session::Signer(signer)) => Some(signer),
            _ => None,
        }
    }

    /// The session this operation's reads and publishes run as.
    pub const fn session(&self) -> Option<&Session> {
        self.session.as_ref()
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

impl PartialEq for ResolvedScope {
    fn eq(&self, other: &Self) -> bool {
        self.session == other.session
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
            .field("session", &self.session)
            .field("relays", &self.relays)
            .field("on_relays", &self.on_relays)
            .field("exclusive_relays", &self.exclusive_relays)
            .finish()
    }
}

impl fmt::Debug for Scope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Scope")
            .field("session", &self.session)
            .field("use_relays", &self.use_relays)
            .field("on_relays", &self.on_relays)
            .field("exclusive_relays", &self.exclusive_relays)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{ResolvedScope, Scope, Session, Setting};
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
            .with_session(alice.signer())
            .with_use_relays(false);
        let inner = Scope::new().with_exclusive_relays([relay("b")]);
        let mut layered = ResolvedScope::from(outer);
        layered.apply(&inner);
        assert_eq!(
            layered.session().map(Session::public_key),
            Some(alice.public_key())
        );
        assert!(!layered.uses_relays());
        assert_eq!(layered.work_relays(), &BTreeSet::from([relay("b")]));
    }

    #[test]
    fn getters_read_back_inherit_set_and_clear() {
        let alice = TestAccount::new("alice");
        let signer: Arc<dyn Signer> = alice.signer();
        let fresh = Scope::new();
        assert_eq!(fresh.session(), Setting::Inherit);
        assert_eq!(fresh.use_relays(), None);
        assert_eq!(fresh.on_relays(), None);
        assert_eq!(fresh.exclusive_relays(), Setting::Inherit);

        let on = BTreeSet::from([relay("a")]);
        let set = Scope::new()
            .with_session(Arc::clone(&signer))
            .with_use_relays(true)
            .with_on_relays(on.clone());
        assert_eq!(set.session(), Setting::Set(&Session::Signer(signer)));
        assert_eq!(set.use_relays(), Some(true));
        assert_eq!(set.on_relays(), Some(&on));

        let exclusive = BTreeSet::from([relay("b")]);
        let excl = set.with_exclusive_relays(exclusive.clone());
        assert_eq!(excl.exclusive_relays(), Setting::Set(&exclusive));
        assert_eq!(excl.on_relays(), Some(&BTreeSet::new()));

        let cleared = Scope::new().clear_session().clear_exclusive_relays();
        assert_eq!(cleared.session(), Setting::Clear);
        assert_eq!(cleared.exclusive_relays(), Setting::Clear);
    }

    #[test]
    fn root_overrides_every_inherited_setting_and_later_calls_change_only_theirs() {
        let alice = TestAccount::new("alice");
        let mut app = ResolvedScope::from(
            Scope::new()
                .with_session(alice.signer())
                .with_use_relays(false)
                .with_exclusive_relays([relay("a")]),
        );
        app.apply(&Scope::root());
        assert_eq!(app, ResolvedScope::default());

        app.apply(&Scope::new().with_session(alice.signer()));
        app.apply(&Scope::root().with_exclusive_relays([relay("b")]));
        assert!(app.signer().is_none());
        assert_eq!(app.session(), None);
        assert!(app.uses_relays());
        assert_eq!(app.work_relays(), &BTreeSet::from([relay("b")]));

        let root = Scope::root();
        assert_eq!(root.session(), Setting::Clear);
        assert_eq!(root.use_relays(), Some(true));
        assert_eq!(root.on_relays(), Some(&BTreeSet::new()));
        assert_eq!(root.exclusive_relays(), Setting::Clear);
    }

    #[test]
    fn a_read_only_session_equals_by_value_never_a_signer() {
        let alice = TestAccount::new("alice");
        let key = |scope: Scope| ResolvedScope::from(scope);
        let read_only = key(Scope::new().with_session(alice.public_key()));
        assert!(read_only.signer().is_none());
        assert_eq!(
            read_only.session().map(Session::public_key),
            Some(alice.public_key())
        );
        assert_eq!(
            read_only,
            key(Scope::new().with_session(alice.public_key()))
        );
        let signing = key(Scope::new().with_session(alice.signer()));
        assert_ne!(read_only, signing);
        assert!(signing.signer().is_some());
        let mut layered = signing;
        layered.apply(&Scope::new().with_session(alice.public_key()));
        assert!(layered.signer().is_none());
        assert_eq!(
            Scope::new().with_session(alice.public_key()).session(),
            Setting::Set(&Session::ReadOnly(alice.public_key()))
        );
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
