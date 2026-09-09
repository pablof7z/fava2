//! One API-only reconciliation of the assembly, query, and publishing spikes.
//!
//! This is a compile/type and deterministic-model check, not a Fava runtime.
//! It has no networking, storage operations, reactive executor, recovery, or
//! relay protocol implementation.

use std::{
    collections::BTreeSet,
    future::Future,
    marker::PhantomData,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl};

/// Per-read/per-publish configuration. `None` permits automatic routing;
/// `Some(vec![])` is an explicit empty selection.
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

/// The named builder input retains the application's concrete values only
/// during construction. It does not define or prove a storage operation.
pub struct Stores<EventCache, PublishQueue> {
    pub event_cache: EventCache,
    pub publish_queue: PublishQueue,
}

pub trait Router: Send + Sync + 'static {
    fn name(&self) -> &'static str;
}

pub type RouterHandle = Arc<dyn Router>;

pub mod routers {
    use super::{Router, RouterHandle};
    use std::sync::Arc;

    struct BuiltIn(&'static str);
    impl Router for BuiltIn {
        fn name(&self) -> &'static str {
            self.0
        }
    }

    /// Arguments intentionally do not imply routing behavior in this spike.
    pub fn outbox<T: Send + Sync + 'static>(_indexers: T) -> RouterHandle {
        Arc::new(BuiltIn("outbox"))
    }
    pub fn hints() -> RouterHandle {
        Arc::new(BuiltIn("hints"))
    }
    pub fn fallback<T: Send + Sync + 'static>(_relays: T) -> RouterHandle {
        Arc::new(BuiltIn("fallback"))
    }
    pub fn custom<R: Router>(router: R) -> RouterHandle {
        Arc::new(router)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadOnly(PublicKey);

impl ReadOnly {
    pub fn new(public_key: PublicKey) -> Self {
        Self(public_key)
    }
    pub fn public_key(&self) -> PublicKey {
        self.0
    }
}

pub enum Login {
    Private(Keys),
    ReadOnly(ReadOnly),
    /// The signer advertises signing but cannot currently perform it.
    SupportedButUnavailable(PublicKey),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Session {
    id: u64,
    public_key: PublicKey,
    access: Access,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Access {
    Signing(Keys),
    ReadOnly,
    SupportedButUnavailable,
}

impl Session {
    pub fn public_key(&self) -> PublicKey {
        self.public_key
    }
    pub fn is_read_only(&self) -> bool {
        matches!(self.access, Access::ReadOnly)
    }
}

#[derive(Clone, Default)]
pub struct Sessions(Arc<Mutex<SessionState>>);

#[derive(Default)]
struct SessionState {
    next_id: u64,
    current: Option<Session>,
    sessions: Vec<Session>,
}

impl Sessions {
    /// Local registry bookkeeping only; this does not authenticate a relay.
    pub fn login(&self, login: Login) -> Session {
        let (public_key, access) = match login {
            Login::Private(keys) => (keys.public_key(), Access::Signing(keys)),
            Login::ReadOnly(read_only) => (read_only.public_key(), Access::ReadOnly),
            Login::SupportedButUnavailable(public_key) => {
                (public_key, Access::SupportedButUnavailable)
            }
        };
        let mut state = self.0.lock().expect("spike session mutex is not poisoned");
        state.next_id += 1;
        let session = Session {
            id: state.next_id,
            public_key,
            access,
        };
        state.current = Some(session.clone());
        state.sessions.push(session.clone());
        session
    }

    /// Selects an earlier login retained by this local registry.
    pub fn switch(&self, session: &Session) -> Result<(), SessionSwitchError> {
        let mut state = self.0.lock().expect("spike session mutex is not poisoned");
        let selected = state
            .sessions
            .iter()
            .find(|known| known.id == session.id)
            .cloned()
            .ok_or(SessionSwitchError::UnknownSession)?;
        state.current = Some(selected);
        Ok(())
    }

    fn selected(&self) -> Option<Session> {
        self.0
            .lock()
            .expect("spike session mutex is not poisoned")
            .current
            .clone()
    }

    /// A query input handle, not an eagerly read session value.
    pub fn current(&self) -> CurrentSession {
        CurrentSession {
            sessions: self.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionSwitchError {
    UnknownSession,
}

#[derive(Clone)]
pub struct CurrentSession {
    sessions: Sessions,
}

impl CurrentSession {
    pub fn public_key(&self) -> CurrentPublicKey {
        CurrentPublicKey {
            sessions: self.sessions.clone(),
        }
    }
}

#[derive(Clone)]
pub struct CurrentPublicKey {
    sessions: Sessions,
}

impl CurrentPublicKey {
    /// A missing selected identity contributes no authors from this branch.
    pub fn live(&self) -> Live<Option<PublicKey>> {
        Live {
            value: Arc::new(Mutex::new(
                self.sessions.selected().map(|session| session.public_key()),
            )),
        }
    }
}

#[derive(Clone)]
pub struct Live<T> {
    value: Arc<Mutex<T>>,
}

impl<T: Clone> Live<T> {
    /// A one-time value read; no reactive mechanism is supplied by this spike.
    pub fn snapshot(&self) -> T {
        self.value.lock().expect("spike live mutex").clone()
    }
}

impl<T> std::fmt::Debug for Live<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthRequest {
    pub session: Session,
    pub relay: RelayUrl,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthDecision {
    Allow(&'static str),
    Deny(&'static str),
    NoDecision,
}

/// Native custom policies return an ordinary async block or `Send` future.
pub trait AuthPolicy: Send + Sync + 'static {
    fn decide(&self, request: AuthRequest) -> impl Future<Output = AuthDecision> + Send;
}

type ErasedAuthFuture<'a> = Pin<Box<dyn Future<Output = AuthDecision> + Send + 'a>>;
trait ErasedAuthPolicy: Send + Sync + 'static {
    fn decide_erased(&self, request: AuthRequest) -> ErasedAuthFuture<'_>;
}
impl<P: AuthPolicy> ErasedAuthPolicy for P {
    fn decide_erased(&self, request: AuthRequest) -> ErasedAuthFuture<'_> {
        Box::pin(AuthPolicy::decide(self, request))
    }
}

/// The private erasure needed for a heterogeneous policy array is hidden here.
pub struct AuthPolicyHandle(Arc<dyn ErasedAuthPolicy>);
impl AuthPolicyHandle {
    fn erase<P: AuthPolicy>(policy: P) -> Self {
        Self(Arc::new(policy))
    }
    fn decide(&self, request: AuthRequest) -> ErasedAuthFuture<'_> {
        self.0.decide_erased(request)
    }
}

pub mod auth {
    use super::{AuthDecision, AuthPolicy, AuthPolicyHandle, AuthRequest};
    use std::future::Future;
    struct Synchronous<F>(F);
    impl<F> AuthPolicy for Synchronous<F>
    where
        F: Fn(AuthRequest) -> AuthDecision + Send + Sync + 'static,
    {
        fn decide(&self, request: AuthRequest) -> impl Future<Output = AuthDecision> + Send {
            std::future::ready((self.0)(request))
        }
    }
    struct Async<F>(F);
    impl<F, Fut> AuthPolicy for Async<F>
    where
        F: Fn(AuthRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = AuthDecision> + Send + 'static,
    {
        fn decide(&self, request: AuthRequest) -> impl Future<Output = AuthDecision> + Send {
            (self.0)(request)
        }
    }
    pub fn synchronous<F>(callback: F) -> AuthPolicyHandle
    where
        F: Fn(AuthRequest) -> AuthDecision + Send + Sync + 'static,
    {
        AuthPolicyHandle::erase(Synchronous(callback))
    }
    pub fn asynchronous<F, Fut>(callback: F) -> AuthPolicyHandle
    where
        F: Fn(AuthRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = AuthDecision> + Send + 'static,
    {
        AuthPolicyHandle::erase(Async(callback))
    }
    pub fn custom<P: AuthPolicy>(policy: P) -> AuthPolicyHandle {
        AuthPolicyHandle::erase(policy)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Authentication {
    Allowed(&'static str),
    Denied(&'static str),
    Undecided,
}

/// App-wide process-local completion configuration. It is supplied during each
/// fresh Fava construction; no closure is queue data.
/// The bound belongs here so an inline `done_when: move |state| ...` literal
/// receives parameter context during struct construction.
pub struct PublishSettings<D: Fn(&PublicationState) -> bool> {
    pub done_when: D,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RoutingState {
    AutomaticPending,
    AutomaticFinished { destinations: BTreeSet<RelayUrl> },
    Explicit { destinations: BTreeSet<RelayUrl> },
}
impl RoutingState {
    pub fn is_finished(&self) -> bool {
        !matches!(self, Self::AutomaticPending)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationState {
    routing: RoutingState,
    accepted_by: BTreeSet<RelayUrl>,
}
impl PublicationState {
    pub fn new(routing: RoutingState) -> Self {
        Self {
            routing,
            accepted_by: BTreeSet::new(),
        }
    }
    pub fn routing(&self) -> &RoutingState {
        &self.routing
    }
    pub fn accepted_by(&self) -> &BTreeSet<RelayUrl> {
        &self.accepted_by
    }
    pub fn accepted_by_relay(mut self, relay: RelayUrl) -> Self {
        self.accepted_by.insert(relay);
        self
    }
}

/// Proposed default: two distinct relays, except success at an explicitly
/// selected sole relay. Automatic routing still must have finished.
pub fn default_done_when(state: &PublicationState) -> bool {
    match state.routing() {
        RoutingState::Explicit { destinations } if destinations.len() == 1 => state
            .accepted_by()
            .contains(destinations.first().expect("one relay")),
        _ => state.accepted_by().len() >= 2,
    }
}

#[derive(Clone, Debug)]
pub struct PendingPublication {
    pub author: PublicKey,
    pub draft: EventBuilder,
    pub state: PublicationState,
}
#[derive(Clone, Debug)]
pub struct AcceptedPublication {
    pub event: Event,
    pub state: PublicationState,
}
#[derive(Clone, Debug)]
pub enum PublicationSnapshot {
    Pending(PendingPublication),
    Accepted(AcceptedPublication),
}

/// Retained publication handle. It has no notification mechanism in this spike.
#[derive(Clone)]
pub struct Publication {
    snapshot: Arc<Mutex<PublicationSnapshot>>,
}

impl Publication {
    fn new(snapshot: PublicationSnapshot) -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(snapshot)),
        }
    }

    pub fn snapshot(&self) -> PublicationSnapshot {
        self.snapshot
            .lock()
            .expect("spike publication mutex")
            .clone()
    }

    /// Same-value-type placeholder, not a notification, stream, or runtime.
    pub fn live(&self) -> Live<PublicationSnapshot> {
        Live {
            value: Arc::clone(&self.snapshot),
        }
    }
}

impl std::fmt::Debug for Publication {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Publication")
            .field(&self.snapshot())
            .finish()
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PublishError {
    NoSelectedSession,
    EmptyRelaySelection,
    UnsupportedSigning { author: PublicKey },
    SigningFailed,
}

/// The common input representation for the single `publish` method.
/// Applications pass `EventBuilder` or a signed `Event` directly.
#[derive(Clone, Debug)]
pub enum PublishInput {
    Draft(EventBuilder),
    Signed(Event),
}

impl PublishInput {
    fn needs_session(&self) -> bool {
        matches!(self, Self::Draft(_))
    }
}

impl From<EventBuilder> for PublishInput {
    fn from(draft: EventBuilder) -> Self {
        Self::Draft(draft)
    }
}

impl From<Event> for PublishInput {
    fn from(event: Event) -> Self {
        Self::Signed(event)
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SubscribeError {
    EmptyExplicitRelays,
}

struct StoredConfiguration {
    // Retained only to prove construction accepts distinct concrete values.
    // No marker trait or storage API is claimed by this prototype.
    _event_cache: Box<dyn Send + Sync>,
    _publish_queue: Box<dyn Send + Sync>,
}

type DoneWhen = Arc<dyn Fn(&PublicationState) -> bool + Send + Sync>;

/// The sole app-facing owner. Backend and closure types do not escape it.
pub struct Fava {
    routers: Vec<RouterHandle>,
    _stores: StoredConfiguration,
    auth_policies: Vec<AuthPolicyHandle>,
    done_when: DoneWhen,
    sessions: Sessions,
    queue: Arc<Mutex<Vec<Publication>>>,
}

pub struct Assembly<D: Fn(&PublicationState) -> bool = fn(&PublicationState) -> bool> {
    routers: Vec<RouterHandle>,
    auth_policies: Vec<AuthPolicyHandle>,
    settings: PublishSettings<D>,
}

impl Fava {
    #[allow(clippy::new_ret_no_self)]
    pub fn new() -> Assembly {
        Assembly {
            routers: Vec::new(),
            auth_policies: Vec::new(),
            settings: PublishSettings {
                done_when: default_done_when,
            },
        }
    }
    pub fn sessions(&self) -> Sessions {
        self.sessions.clone()
    }
    pub fn scoped(&self, scope: Scope) -> Scoped<'_> {
        Scoped {
            fava: self,
            session: None,
            scope,
        }
    }
    pub fn with_session(&self, session: &Session) -> SessionActions<'_> {
        SessionActions {
            fava: self,
            session: session.clone(),
        }
    }
    pub fn query(&self) -> Query<Event> {
        Query::events()
    }
    pub fn subscribe<T>(&self, query: Query<T>) -> Result<Subscription<T>, SubscribeError> {
        if query.scope.relays.as_ref().is_some_and(Vec::is_empty) && query.scope.use_relays {
            return Err(SubscribeError::EmptyExplicitRelays);
        }
        Ok(Subscription {
            query,
            snapshot: Arc::new(Mutex::new(QuerySnapshot::empty())),
        })
    }
    /// Captures selected identity only for an unsigned draft, before polling.
    /// A signed event preserves its own author, id, and signature without login.
    pub fn publish<I: Into<PublishInput>>(&self, input: I) -> PublishFuture {
        let input = input.into();
        let session = input.needs_session().then(|| {
            self.sessions
                .selected()
                .ok_or(PublishError::NoSelectedSession)
        });
        PublishFuture::new(self, session, Scope::default(), input)
    }
    pub fn publish_queue(&self) -> PublishQueue<'_> {
        PublishQueue { fava: self }
    }
    pub fn router_names(&self) -> Vec<&'static str> {
        self.routers.iter().map(|router| router.name()).collect()
    }
    pub async fn authenticate(&self, request: AuthRequest) -> Authentication {
        for policy in &self.auth_policies {
            match policy.decide(request.clone()).await {
                AuthDecision::Allow(reason) => return Authentication::Allowed(reason),
                AuthDecision::Deny(reason) => return Authentication::Denied(reason),
                AuthDecision::NoDecision => {}
            }
        }
        Authentication::Undecided
    }
    pub fn completion_reached(&self, state: &PublicationState) -> bool {
        state.routing().is_finished() && (self.done_when)(state)
    }
}

fn accept(
    queue: &Mutex<Vec<Publication>>,
    session: Option<Session>,
    scope: Scope,
    input: PublishInput,
) -> Result<Publication, PublishError> {
    let state = match scope.relays {
        None => PublicationState::new(RoutingState::AutomaticPending),
        Some(relays) if relays.is_empty() => return Err(PublishError::EmptyRelaySelection),
        Some(relays) => PublicationState::new(RoutingState::Explicit {
            destinations: relays.into_iter().collect(),
        }),
    };
    let item = match input {
        PublishInput::Signed(event) => {
            PublicationSnapshot::Accepted(AcceptedPublication { event, state })
        }
        PublishInput::Draft(draft) => {
            let session = session.expect("draft future captures a session");
            match session.access {
                Access::ReadOnly => {
                    return Err(PublishError::UnsupportedSigning {
                        author: session.public_key,
                    });
                }
                Access::SupportedButUnavailable => {
                    PublicationSnapshot::Pending(PendingPublication {
                        author: session.public_key,
                        draft,
                        state,
                    })
                }
                Access::Signing(keys) => PublicationSnapshot::Accepted(AcceptedPublication {
                    event: draft
                        .finalize(&keys)
                        .map_err(|_| PublishError::SigningFailed)?,
                    state,
                }),
            }
        }
    };
    let publication = Publication::new(item);
    queue
        .lock()
        .expect("spike queue mutex")
        .push(publication.clone());
    Ok(publication)
}

impl<D> Assembly<D>
where
    D: Fn(&PublicationState) -> bool + Send + Sync + 'static,
{
    pub fn routers<I>(mut self, routers: I) -> Self
    where
        I: IntoIterator<Item = RouterHandle>,
    {
        self.routers = routers.into_iter().collect();
        self
    }
    pub fn auth_policies<I>(mut self, policies: I) -> Self
    where
        I: IntoIterator<Item = AuthPolicyHandle>,
    {
        self.auth_policies = policies.into_iter().collect();
        self
    }
    pub fn publish_settings<N>(self, settings: PublishSettings<N>) -> Assembly<N>
    where
        N: Fn(&PublicationState) -> bool + Send + Sync + 'static,
    {
        Assembly {
            routers: self.routers,
            auth_policies: self.auth_policies,
            settings,
        }
    }
    pub fn stores<EventCache, PublishQueue>(
        self,
        stores: Stores<EventCache, PublishQueue>,
    ) -> ReadyAssembly
    where
        EventCache: Send + Sync + 'static,
        PublishQueue: Send + Sync + 'static,
    {
        ReadyAssembly {
            routers: self.routers,
            auth_policies: self.auth_policies,
            done_when: Arc::new(self.settings.done_when),
            stores: StoredConfiguration {
                _event_cache: Box::new(stores.event_cache),
                _publish_queue: Box::new(stores.publish_queue),
            },
        }
    }
}

pub struct ReadyAssembly {
    routers: Vec<RouterHandle>,
    auth_policies: Vec<AuthPolicyHandle>,
    done_when: DoneWhen,
    stores: StoredConfiguration,
}
impl ReadyAssembly {
    pub fn build(self) -> Result<Fava, BuildError> {
        Ok(Fava {
            routers: self.routers,
            _stores: self.stores,
            auth_policies: self.auth_policies,
            done_when: self.done_when,
            sessions: Sessions::default(),
            queue: Arc::new(Mutex::new(Vec::new())),
        })
    }
}
#[derive(Debug)]
pub struct BuildError;

pub struct SessionActions<'a> {
    fava: &'a Fava,
    session: Session,
}
impl<'a> SessionActions<'a> {
    pub fn scoped(self, scope: Scope) -> Scoped<'a> {
        Scoped {
            fava: self.fava,
            session: Some(self.session),
            scope,
        }
    }
    pub fn query(&self) -> Query<Event> {
        self.fava.query()
    }
    pub fn publish<I: Into<PublishInput>>(self, input: I) -> PublishFuture {
        let input = input.into();
        let session = input.needs_session().then(|| Ok(self.session));
        PublishFuture::new(self.fava, session, Scope::default(), input)
    }
}

pub struct Scoped<'a> {
    fava: &'a Fava,
    session: Option<Session>,
    scope: Scope,
}
impl<'a> Scoped<'a> {
    pub fn with_session(mut self, session: &Session) -> Self {
        self.session = Some(session.clone());
        self
    }
    pub fn query(&self) -> Query<Event> {
        self.fava.query().scoped(self.scope.clone())
    }
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    pub fn publish<I: Into<PublishInput>>(self, input: I) -> PublishFuture {
        let input = input.into();
        let session = input.needs_session().then(|| {
            self.session.map(Ok).unwrap_or_else(|| {
                self.fava
                    .sessions
                    .selected()
                    .ok_or(PublishError::NoSelectedSession)
            })
        });
        PublishFuture::new(self.fava, session, self.scope, input)
    }
}

/// Owns only the captured submission inputs and queue handle. It deliberately
/// does not borrow the temporary session/scoped view that created it.
pub struct PublishFuture {
    queue: Arc<Mutex<Vec<Publication>>>,
    session: Option<Result<Session, PublishError>>,
    scope: Scope,
    input: Option<PublishInput>,
}
impl PublishFuture {
    fn new(
        fava: &Fava,
        session: Option<Result<Session, PublishError>>,
        scope: Scope,
        input: PublishInput,
    ) -> Self {
        Self {
            queue: Arc::clone(&fava.queue),
            session,
            scope,
            input: Some(input),
        }
    }
}
impl Future for PublishFuture {
    type Output = Result<Publication, PublishError>;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        let session = self.session.take().transpose()?;
        let input = self
            .input
            .take()
            .expect("publication future polled after ready");
        Poll::Ready(accept(&self.queue, session, self.scope.clone(), input))
    }
}

pub struct PublishQueue<'a> {
    fava: &'a Fava,
}
impl PublishQueue<'_> {
    /// Queue entries are retained publication handles, not copied item values.
    pub fn snapshot(&self) -> Vec<Publication> {
        self.fava.queue.lock().expect("spike queue mutex").clone()
    }
    pub fn live(&self) -> Live<Vec<Publication>> {
        Live {
            value: Arc::new(Mutex::new(self.snapshot())),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Query<T> {
    scope: Scope,
    kinds: Vec<Kind>,
    authors: Option<AuthorUnion>,
    identity: Option<Identity>,
    marker: PhantomData<fn() -> T>,
}
impl<T> Query<T> {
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
    /// Accepts fixed public keys and author-producing queries in one language.
    /// A bare `authors([])` has no item type for Rust to convert; use a typed
    /// empty array such as `[] as [PublicKey; 0]` when an empty union is needed.
    ///
    /// ```compile_fail
    /// use fava_api_contract_combined::Fava;
    ///
    /// let fava: &Fava = todo!();
    /// let _ = fava.query().authors([]);
    /// ```
    pub fn authors<I, A>(mut self, authors: I) -> Self
    where
        I: IntoIterator<Item = A>,
        A: IntoAuthorQuery,
    {
        self.authors = Some(AuthorUnion {
            branches: authors
                .into_iter()
                .map(IntoAuthorQuery::into_author_query)
                .collect(),
        });
        self
    }
    pub fn kinds_for_contract(&self) -> &[Kind] {
        &self.kinds
    }
    pub fn author_union(&self) -> Option<&AuthorUnion> {
        self.authors.as_ref()
    }
}
impl Query<PublicKey> {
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
#[derive(Clone, Debug)]
pub enum Identity {
    /// A direct `.authors([public_key])` predicate, not a protocol derivation.
    Direct(PublicKey),
    Fixed(PublicKey),
    Live(Live<Option<PublicKey>>),
}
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

/// Converts both fixed and derived author inputs into the same query language.
pub trait IntoAuthorQuery {
    fn into_author_query(self) -> Query<PublicKey>;
}

impl IntoAuthorQuery for Query<PublicKey> {
    fn into_author_query(self) -> Query<PublicKey> {
        self
    }
}

impl IntoAuthorQuery for PublicKey {
    fn into_author_query(self) -> Query<PublicKey> {
        Query {
            scope: Default::default(),
            kinds: Vec::new(),
            authors: None,
            identity: Some(Identity::Direct(self)),
            marker: Default::default(),
        }
    }
}
#[derive(Clone, Debug)]
pub struct AuthorUnion {
    branches: Vec<Query<PublicKey>>,
}
impl AuthorUnion {
    pub fn branches(&self) -> &[Query<PublicKey>] {
        &self.branches
    }
}
pub mod nip02 {
    use super::{IntoIdentity, Query};
    use nostr::prelude::PublicKey;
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

#[derive(Clone, Debug)]
pub enum QueryItem<T> {
    Accepted(T),
    Pending(Publication),
}

/// A finite current query value. Sources reports are intentionally outside this
/// API-only spike.
#[derive(Clone, Debug)]
pub struct QuerySnapshot<T> {
    pub items: Vec<QueryItem<T>>,
}

impl<T> QuerySnapshot<T> {
    fn empty() -> Self {
        Self { items: Vec::new() }
    }
}

pub struct Subscription<T> {
    query: Query<T>,
    snapshot: Arc<Mutex<QuerySnapshot<T>>>,
}
impl<T: Clone> Subscription<T> {
    pub fn snapshot(&self) -> QuerySnapshot<T> {
        self.snapshot
            .lock()
            .expect("spike subscription mutex")
            .clone()
    }
    pub fn live(&self) -> Live<QuerySnapshot<T>> {
        Live {
            value: Arc::clone(&self.snapshot),
        }
    }
}
impl<T> Subscription<T> {
    pub fn query(&self) -> &Query<T> {
        &self.query
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn relay(n: u8) -> RelayUrl {
        RelayUrl::parse(&format!("wss://relay{n}.example")).unwrap()
    }
    fn built() -> Fava {
        let seen = Arc::new(Mutex::new(Vec::new()));
        Fava::new()
            .routers([
                routers::outbox(["wss://indexer.example"]),
                routers::hints(),
                routers::fallback(["wss://fallback.example"]),
            ])
            .auth_policies([])
            .publish_settings(PublishSettings {
                done_when: {
                    let seen = Arc::clone(&seen);
                    move |state| {
                        seen.lock().unwrap().push(state.accepted_by().len());
                        default_done_when(state)
                    }
                },
            })
            .stores(Stores {
                event_cache: (),
                publish_queue: (),
            })
            .build()
            .unwrap()
    }

    #[test]
    fn one_non_generic_fava_assembles_and_parent_helpers_need_no_backend_or_closure_types() {
        fn app_helper(fava: &Fava) {
            assert_eq!(fava.router_names(), ["outbox", "hints", "fallback"]);
        }
        app_helper(&built());
    }

    struct CustomAuth(Arc<AtomicUsize>);
    impl AuthPolicy for CustomAuth {
        fn decide(&self, _: AuthRequest) -> impl Future<Output = AuthDecision> + Send {
            self.0.fetch_add(1, Ordering::SeqCst);
            async { AuthDecision::Allow("custom") }
        }
    }

    #[test]
    fn native_async_auth_is_ordered_and_private_erasure_stays_private() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fava = Fava::new()
            .auth_policies([
                auth::synchronous(|_| AuthDecision::NoDecision),
                auth::custom(CustomAuth(calls.clone())),
                auth::synchronous(|_| AuthDecision::Deny("unreached")),
            ])
            .stores(Stores {
                event_cache: (),
                publish_queue: (),
            })
            .build()
            .unwrap();
        let session = fava.sessions().login(Login::Private(Keys::generate()));
        assert_eq!(
            block_on(fava.authenticate(AuthRequest {
                session,
                relay: relay(1)
            })),
            Authentication::Allowed("custom")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn tui_task_can_own_future_from_temporary_session_scoped_view() {
        fn assert_send_static<T: Send + 'static>(_: &T) {}

        let fava = built();
        let sessions = fava.sessions();
        let alice = sessions.login(Login::Private(Keys::generate()));
        let publication = {
            // The session/scoped action view ends here; a TUI dispatcher can
            // retain or hand the resulting future to its own task.
            fava.with_session(&alice)
                .scoped(Scope {
                    relays: Some(vec![relay(1)]),
                    ..Scope::default()
                })
                .publish(EventBuilder::new(Kind::TextNote, "Alice"))
        };
        let bob = sessions.login(Login::Private(Keys::generate()));
        assert_eq!(
            sessions.current().public_key().live().snapshot(),
            Some(bob.public_key())
        );
        assert_send_static(&publication);
        let publication = block_on(publication).unwrap();
        assert!(
            matches!(publication.snapshot(), PublicationSnapshot::Accepted(AcceptedPublication { event, .. }) if event.pubkey == alice.public_key())
        );
        assert_ne!(alice.public_key(), bob.public_key());
        sessions.switch(&alice).unwrap();
        assert_eq!(
            sessions.current().public_key().live().snapshot(),
            Some(alice.public_key())
        );
        let snapshot: Vec<Publication> = fava.publish_queue().snapshot();
        let live: Vec<Publication> = fava.publish_queue().live().snapshot();
        assert_eq!(snapshot.len(), live.len());
        assert!(matches!(
            snapshot[0].snapshot(),
            PublicationSnapshot::Accepted(_)
        ));

        let awaited = block_on(async {
            let publication = fava
                .with_session(&alice)
                .scoped(Scope {
                    relays: Some(vec![relay(1)]),
                    ..Scope::default()
                })
                .publish(EventBuilder::new(Kind::TextNote, "await?"))
                .await?;
            Ok::<_, PublishError>(publication)
        });
        assert!(matches!(
            awaited.map(|publication| publication.snapshot()),
            Ok(PublicationSnapshot::Accepted(_))
        ));
    }

    #[test]
    fn scoped_query_keeps_nested_author_branches_independent() {
        let fava = built();
        let selected = fava.sessions().current().public_key().live();
        let fixed = Keys::generate().public_key();
        let local = Scope {
            relays: Some(vec![]),
            use_relays: false,
            ..Scope::default()
        };
        let outer = Scope {
            relays: Some(vec![relay(1)]),
            reuse_checks: Some(Duration::from_secs(60 * 60)),
            from_stores: true,
            use_relays: true,
            only_those_relays: true,
        };
        let query = fava.scoped(outer.clone()).query().kinds([1]).authors([
            nip02::followed_by(selected),
            nip02::followed_by(fixed).scoped(local.clone()),
        ]);
        let branches = query.author_union().unwrap().branches();
        assert_eq!(query.scope(), &outer);
        assert_eq!(branches[0].scope(), &Scope::default());
        assert_eq!(branches[1].scope(), &local);
        fava.subscribe(query).unwrap();

        let direct = fava.query().authors([fixed]);
        assert!(matches!(
            direct.author_union().unwrap().branches()[0].identity_for_contract(),
            Some(Identity::Direct(author)) if *author == fixed
        ));
        let no_authors: [PublicKey; 0] = [];
        assert!(
            fava.query()
                .authors(no_authors)
                .author_union()
                .unwrap()
                .branches()
                .is_empty()
        );
    }

    #[test]
    fn empty_relay_rules_and_signer_result_cases_are_preserved() {
        let fava = built();
        let read_only = fava.sessions().login(Login::ReadOnly(ReadOnly::new(
            Keys::generate().public_key(),
        )));
        let rejected = block_on(
            fava.with_session(&read_only)
                .publish(EventBuilder::new(Kind::TextNote, "draft")),
        );
        assert!(matches!(
            rejected,
            Err(PublishError::UnsupportedSigning { .. })
        ));
        assert!(fava.publish_queue().snapshot().is_empty());
        let unavailable = fava.sessions().login(Login::SupportedButUnavailable(
            Keys::generate().public_key(),
        ));
        let pending = block_on(
            fava.with_session(&unavailable)
                .publish(EventBuilder::new(Kind::TextNote, "draft")),
        )
        .unwrap();
        assert!(matches!(
            pending.snapshot(),
            PublicationSnapshot::Pending(PendingPublication { .. })
        ));
        assert!(matches!(
            block_on(
                fava.scoped(Scope {
                    relays: Some(vec![]),
                    ..Scope::default()
                })
                .with_session(&unavailable)
                .publish(EventBuilder::new(Kind::TextNote, "draft"))
            ),
            Err(PublishError::EmptyRelaySelection)
        ));
        assert!(matches!(
            fava.subscribe(
                fava.scoped(Scope {
                    relays: Some(vec![]),
                    ..Scope::default()
                })
                .query()
            ),
            Err(SubscribeError::EmptyExplicitRelays)
        ));
    }

    #[test]
    fn signed_event_publish_needs_no_session_and_preserves_its_exact_event() {
        let fava = built();
        let keys = Keys::generate();
        let signed = EventBuilder::new(Kind::TextNote, "already signed")
            .finalize(&keys)
            .unwrap();
        let publication = block_on(fava.publish(signed.clone())).unwrap();

        assert!(matches!(
            publication.snapshot(),
            PublicationSnapshot::Accepted(AcceptedPublication { event, .. })
                if event.id == signed.id && event.pubkey == signed.pubkey && event.sig == signed.sig
        ));
        assert!(matches!(
            fava.publish_queue().snapshot().as_slice(),
            [queued] if matches!(
                queued.snapshot(),
                PublicationSnapshot::Accepted(AcceptedPublication { event, .. }) if event.id == signed.id
            )
        ));
    }

    #[test]
    fn query_snapshots_allow_app_rendering_of_events_and_unsigned_pending_publications() {
        fn render(item: &QueryItem<Event>) -> &'static str {
            match item {
                QueryItem::Accepted(_) => "accepted event",
                QueryItem::Pending(publication) => match publication.snapshot() {
                    PublicationSnapshot::Pending(_) => "unsigned pending publication",
                    PublicationSnapshot::Accepted(_) => "accepted publication",
                },
            }
        }

        let fava = built();
        let subscription = fava.subscribe(fava.query().kinds([1])).unwrap();
        let _: QuerySnapshot<Event> = subscription.snapshot();
        let _: QuerySnapshot<Event> = subscription.live().snapshot();

        let signer = Keys::generate();
        let accepted = EventBuilder::new(Kind::TextNote, "accepted")
            .finalize(&signer)
            .unwrap();
        let unavailable = fava.sessions().login(Login::SupportedButUnavailable(
            Keys::generate().public_key(),
        ));
        let pending = block_on(
            fava.with_session(&unavailable)
                .publish(EventBuilder::new(Kind::TextNote, "unsigned draft")),
        )
        .unwrap();

        let snapshot = QuerySnapshot {
            items: vec![QueryItem::Accepted(accepted), QueryItem::Pending(pending)],
        };
        assert_eq!(render(&snapshot.items[0]), "accepted event");
        assert_eq!(render(&snapshot.items[1]), "unsigned pending publication");
    }

    #[test]
    fn completion_requires_finished_automatic_routing_or_the_explicit_sole_relay() {
        let fava = built();
        let pending = PublicationState::new(RoutingState::AutomaticPending)
            .accepted_by_relay(relay(1))
            .accepted_by_relay(relay(2));
        assert!(!fava.completion_reached(&pending));
        let explicit = PublicationState::new(RoutingState::Explicit {
            destinations: [relay(1)].into_iter().collect(),
        })
        .accepted_by_relay(relay(1));
        assert!(fava.completion_reached(&explicit));
    }

    #[derive(Clone)]
    struct FakeRecoveredPublishQueue {
        recovered: PublicationState,
    }

    impl FakeRecoveredPublishQueue {
        fn restored_state(&self) -> PublicationState {
            self.recovered.clone()
        }
    }

    #[test]
    fn fresh_build_supplies_its_callback_for_a_fake_recovered_publication_fixture() {
        let fake_publish_queue = FakeRecoveredPublishQueue {
            recovered: PublicationState::new(RoutingState::Explicit {
                destinations: [relay(1)].into_iter().collect(),
            })
            .accepted_by_relay(relay(1)),
        };
        let observed = Arc::new(AtomicUsize::new(0));
        let fresh_fava = Fava::new()
            .publish_settings(PublishSettings {
                done_when: {
                    let observed = Arc::clone(&observed);
                    move |state| {
                        observed.fetch_add(1, Ordering::SeqCst);
                        default_done_when(state)
                    }
                },
            })
            .stores(Stores {
                event_cache: (),
                publish_queue: fake_publish_queue.clone(),
            })
            .build()
            .unwrap();

        assert!(fresh_fava.completion_reached(&fake_publish_queue.restored_state()));
        assert_eq!(observed.load(Ordering::SeqCst), 1);
    }
}
