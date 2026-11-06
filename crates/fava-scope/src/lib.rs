//! The resolved operation context for fava.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use fava_primitives::{PublicKey, RelayUrl};
use fava_signer::Signer;

/// Who reads and publishes act as. A signer also signs; a read-only key reads only. Two
/// sessions are equal when they are the same signer object, or the same read-only key; a signer
/// never equals a key.
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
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

/// One fully resolved operation context. Apps never build it: `fava`'s builders fill it from
/// their chained settings and the logged-in session when an operation starts. The `with_*`
/// methods exist for the owner crates that take one. Its session compares as [`Session`] does.
///
/// ```rust
/// use fava_primitives::RelayUrl;
/// use fava_scope::Scope;
///
/// let on: RelayUrl = "wss://on.example".parse().unwrap();
/// let exclusive: RelayUrl = "wss://exclusive.example".parse().unwrap();
///
/// let routed = Scope::default().with_on_relays([on]);
/// assert!(routed.uses_routers());
///
/// // An exclusive set suppresses routers and clears the on-relays.
/// let only = routed.with_exclusive_relays([exclusive.clone()]);
/// assert!(!only.uses_routers());
/// assert!(only.on_relays().is_empty());
/// assert_eq!(only.work_relays(), &[exclusive].into());
/// ```
#[derive(Clone)]
pub struct Scope {
    session: Option<Session>,
    relays: bool,
    on_relays: BTreeSet<RelayUrl>,
    exclusive_relays: Option<BTreeSet<RelayUrl>>,
}

impl Default for Scope {
    /// No session, relay work on, no additive or exclusive relays.
    fn default() -> Self {
        Self {
            session: None,
            relays: true,
            on_relays: BTreeSet::new(),
            exclusive_relays: None,
        }
    }
}

impl Scope {
    /// Acts as `session`: a signer (it signs, and its key is who reads and publishes run as) or a
    /// bare public key (a read-only session: publishing fails with `NoSigner`).
    #[must_use]
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.session = Some(session.into());
        self
    }

    /// Whether the operation does relay work at all: `false` opens no REQ and delivers nothing.
    #[must_use]
    pub const fn with_use_relays(mut self, use_relays: bool) -> Self {
        self.relays = use_relays;
        self
    }

    /// Relays used in addition to the destinations routers discover. Unused under an exclusive
    /// set.
    #[must_use]
    pub fn with_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.on_relays = relays.into_iter().collect();
        self
    }

    /// The complete relay set: the only relays asked and published to, and the only relays whose
    /// events reads admit (once one accepted the event or returned it on a REQ). Routers are not
    /// consulted, even when it is empty (an empty set does no relay work). Also clears
    /// `on_relays`.
    #[must_use]
    pub fn with_exclusive_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.exclusive_relays = Some(relays.into_iter().collect());
        self.on_relays = BTreeSet::new();
        self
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

impl PartialEq for Scope {
    fn eq(&self, other: &Self) -> bool {
        self.session == other.session
            && self.relays == other.relays
            && self.on_relays == other.on_relays
            && self.exclusive_relays == other.exclusive_relays
    }
}

impl Eq for Scope {}

impl fmt::Debug for Scope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Scope")
            .field("session", &self.session)
            .field("relays", &self.relays)
            .field("on_relays", &self.on_relays)
            .field("exclusive_relays", &self.exclusive_relays)
            .finish()
    }
}

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::{Scope, Session};
    use fava_primitives::RelayUrl;
    use fava_test_support::TestAccount;
    use std::collections::BTreeSet;

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    #[test]
    fn on_relays_is_additive_without_constraining_read_admission() {
        let on = BTreeSet::from([relay("one")]);
        let scope = Scope::default().with_on_relays(on.clone());
        assert_eq!(scope.work_relays(), &on);
        assert!(scope.uses_routers());
        assert_eq!(scope.exclusive_relays(), None);
    }

    #[test]
    fn exclusive_relays_clears_on_relays_and_is_the_only_work_and_admission() {
        let exclusive = BTreeSet::from([relay("b"), relay("c")]);
        let scope = Scope::default()
            .with_on_relays([relay("a")])
            .with_exclusive_relays(exclusive.clone());
        assert!(scope.on_relays().is_empty());
        assert_eq!(scope.work_relays(), &exclusive);
        assert!(!scope.uses_routers());
        assert_eq!(scope.exclusive_relays(), Some(&exclusive));
    }

    #[test]
    fn empty_exclusive_has_no_demand_or_discovery_and_admits_nothing() {
        let scope = Scope::default().with_exclusive_relays(BTreeSet::new());
        assert!(scope.work_relays().is_empty());
        assert!(!scope.uses_routers());
        assert_eq!(scope.exclusive_relays(), Some(&BTreeSet::new()));
    }

    #[test]
    fn the_default_is_no_session_relay_work_and_no_relays() {
        let scope = Scope::default();
        assert!(scope.session().is_none());
        assert!(scope.uses_relays());
        assert!(scope.on_relays().is_empty());
        assert_eq!(scope.exclusive_relays(), None);
    }

    #[test]
    fn a_read_only_session_equals_by_value_never_a_signer() {
        let alice = TestAccount::new("alice");
        let read_only = Scope::default().with_session(alice.public_key());
        assert!(read_only.signer().is_none());
        assert_eq!(
            read_only.session().map(Session::public_key),
            Some(alice.public_key())
        );
        assert_eq!(read_only, Scope::default().with_session(alice.public_key()));
        let signing = Scope::default().with_session(alice.signer());
        assert_ne!(read_only, signing);
        assert!(signing.signer().is_some());
    }

    #[test]
    fn delivery_path_needs_relay_work_and_a_target_or_routers() {
        let off = || Scope::default().with_use_relays(false);
        assert!(Scope::default().has_delivery_path());
        assert!(
            Scope::default()
                .with_exclusive_relays([relay("a")])
                .has_delivery_path()
        );
        assert!(
            !Scope::default()
                .with_exclusive_relays(BTreeSet::new())
                .has_delivery_path()
        );
        assert!(!off().has_delivery_path());
        assert!(
            !off()
                .with_exclusive_relays([relay("a")])
                .has_delivery_path()
        );
    }

    #[test]
    fn disabling_relays_suppresses_discovery_without_changing_admission() {
        let scope = Scope::default().with_use_relays(false);
        assert!(!scope.uses_relays());
        assert!(!scope.uses_routers());
        assert_eq!(scope.exclusive_relays(), None);
    }
}
