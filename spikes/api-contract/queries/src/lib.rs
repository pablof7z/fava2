//! Compile-only sketch of the proposed Fava query surface.
//!
//! This crate is deliberately not a Fava implementation: it has no transport,
//! stores, session state, NIP-02 parser, retained evaluation, or task runtime.

use std::{marker::PhantomData, sync::Arc, time::Duration};

use nostr::{
    event::{Event, Kind},
    key::PublicKey,
    types::RelayUrl,
};

/// Per-query configuration. This stays a literal rather than a required
/// sequence of setters.
///
/// `None` permits automatic routing. `Some(vec![])` is an explicit empty
/// selection and can therefore be distinguished from omission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Scope {
    pub relays: Option<Vec<RelayUrl>>,
    pub reuse_checks: Option<Duration>,
    pub from_stores: bool,
    pub use_relays: bool,
    pub only_those_relays: bool,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            relays: None,
            reuse_checks: None,
            from_stores: true,
            use_relays: true,
            only_those_relays: false,
        }
    }
}

#[derive(Debug)]
struct Core;

/// An app's one shared owner. `scoped` only makes a view over this owner.
#[derive(Clone, Debug)]
pub struct Fava(Arc<Core>);

impl Fava {
    pub fn new() -> Self {
        Self(Arc::new(Core))
    }

    pub fn scoped(&self, scope: Scope) -> Scoped {
        Scoped {
            fava: self.clone(),
            scope,
        }
    }

    pub fn query(&self) -> Query<Event> {
        Query::events()
    }

    pub fn sessions(&self) -> Sessions {
        Sessions
    }

    pub fn subscribe<T>(&self, query: Query<T>) -> Result<Subscription<T>, SubscribeError> {
        if matches!(query.scope.relays, Some(ref relays) if relays.is_empty())
            && query.scope.use_relays
        {
            return Err(SubscribeError::EmptyExplicitRelays);
        }
        Ok(Subscription { query })
    }
}

impl Default for Fava {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct Scoped {
    fava: Fava,
    scope: Scope,
}

impl Scoped {
    pub fn query(&self) -> Query<Event> {
        self.fava.query().scoped(self.scope.clone())
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn shares_fava_with(&self, other: &Scoped) -> bool {
        Arc::ptr_eq(&self.fava.0, &other.fava.0)
    }
}

/// Session selection is an input value, not a query-scope carrier.
#[derive(Clone, Copy, Debug)]
pub struct Sessions;

impl Sessions {
    pub fn current(&self) -> CurrentSession {
        CurrentSession
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CurrentSession;

impl CurrentSession {
    pub fn public_key(&self) -> CurrentPublicKey {
        CurrentPublicKey
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CurrentPublicKey;

impl CurrentPublicKey {
    /// A selected session is optional, so a missing session produces no
    /// authors from this branch rather than an unrestricted filter.
    pub fn live(&self) -> Live<Option<PublicKey>> {
        Live(PhantomData)
    }
}

/// A declared reactive input. It carries no query configuration.
#[derive(Clone, Copy, Debug)]
pub struct Live<T>(PhantomData<fn() -> T>);

#[derive(Clone, Debug)]
pub struct Query<T> {
    scope: Scope,
    kinds: Vec<Kind>,
    authors: Option<DeduplicatedAuthorUnion>,
    identity: Option<Identity>,
    marker: PhantomData<fn() -> T>,
}

impl<T> Query<T> {
    /// Scope belongs to this query description. It is never inherited by an
    /// input or overwritten by a containing query.
    pub fn scoped(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }
}

impl Query<Event> {
    fn events() -> Self {
        Self {
            scope: Scope::default(),
            kinds: Vec::new(),
            authors: None,
            identity: None,
            marker: PhantomData,
        }
    }

    /// `kinds([1])` is intentionally accepted; numeric literals infer `u16`.
    pub fn kinds<I, K>(mut self, kinds: I) -> Self
    where
        I: IntoIterator<Item = K>,
        K: IntoNostrKind,
    {
        self.kinds = kinds
            .into_iter()
            .map(IntoNostrKind::into_nostr_kind)
            .collect();
        self
    }

    /// Each branch is a `Query<PublicKey>`. The resulting predicate is a
    /// deduplicated set union, never a sequence with duplicate author results.
    pub fn authors<I>(mut self, authors: I) -> Self
    where
        I: IntoIterator<Item = Query<PublicKey>>,
    {
        self.authors = Some(DeduplicatedAuthorUnion::new(authors.into_iter().collect()));
        self
    }

    pub fn kinds_for_contract(&self) -> &[Kind] {
        &self.kinds
    }

    pub fn author_union(&self) -> Option<&DeduplicatedAuthorUnion> {
        self.authors.as_ref()
    }
}

impl Query<PublicKey> {
    /// Spike-only inspection of the typed input accepted by `followed_by`.
    pub fn identity_for_contract(&self) -> Option<&Identity> {
        self.identity.as_ref()
    }
}

pub trait IntoNostrKind {
    fn into_nostr_kind(self) -> Kind;
}

impl IntoNostrKind for u16 {
    fn into_nostr_kind(self) -> Kind {
        Kind::from_u16(self)
    }
}

impl IntoNostrKind for Kind {
    fn into_nostr_kind(self) -> Kind {
        self
    }
}

/// The only result of `subscribe` in this spike is a retained description; it
/// does not execute anything.
#[derive(Debug)]
pub struct Subscription<T> {
    query: Query<T>,
}

impl<T> Subscription<T> {
    pub fn query(&self) -> &Query<T> {
        &self.query
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SubscribeError {
    EmptyExplicitRelays,
}

/// An identity accepted by `nip02::followed_by`.
pub trait IntoIdentity {
    fn into_identity(self) -> Identity;
}

impl IntoIdentity for PublicKey {
    fn into_identity(self) -> Identity {
        Identity::Fixed(self)
    }
}

impl IntoIdentity for Live<Option<PublicKey>> {
    fn into_identity(self) -> Identity {
        Identity::Live(self)
    }
}

#[derive(Clone, Debug)]
pub enum Identity {
    Fixed(PublicKey),
    Live(Live<Option<PublicKey>>),
}

/// The declarative, deduplicated union consumed by an event query.
#[derive(Clone, Debug)]
pub struct DeduplicatedAuthorUnion {
    branches: Vec<Query<PublicKey>>,
}

impl DeduplicatedAuthorUnion {
    fn new(branches: Vec<Query<PublicKey>>) -> Self {
        Self { branches }
    }

    pub fn branches(&self) -> &[Query<PublicKey>] {
        &self.branches
    }
}

/// Proposed NIP-02 namespace: this is composition, not a separate query door.
pub mod nip02 {
    use super::{IntoIdentity, Query};
    use nostr::key::PublicKey;

    /// Both fixed and live identities produce exactly the same typed query.
    pub fn followed_by(identity: impl IntoIdentity) -> Query<PublicKey> {
        Query {
            scope: Default::default(),
            kinds: Vec::new(),
            authors: None,
            identity: Some(identity.into_identity()),
            marker: Default::default(),
        }
    }
}
