//! Compile-time sketches for the assembly, authentication, and session API.
//!
//! This crate deliberately has no Nostr transport, persistence, signer, or
//! runtime implementation.  The public types below test only whether the
//! proposed app-facing shapes are expressible in Rust.

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

use nostr::prelude::{EventBuilder, Keys, PublicKey};

/// The common representation needed for a heterogeneous router collection.
///
/// Built-ins and custom routers cross this one representation boundary. Apps
/// do not box routers at every use site.
pub type RouterHandle = Arc<dyn Router>;

pub trait Router: Send + Sync + 'static {
    fn name(&self) -> &'static str;
}

/// App-selected accepted-event storage. This is deliberately not a general
/// storage abstraction and has no methods in this type-only spike.
pub trait EventCache: Send + Sync + 'static {}

/// App-selected durable unfinished-publication storage. This is deliberately
/// distinct from [`EventCache`].
pub trait PublishQueue: Send + Sync + 'static {}

pub struct Stores<EventCacheBackend, PublishQueueBackend> {
    pub event_cache: EventCacheBackend,
    pub publish_queue: PublishQueueBackend,
}

pub mod routers {
    use super::{Router, RouterHandle};
    use std::sync::Arc;

    #[derive(Debug)]
    struct BuiltInRouter(&'static str);

    impl Router for BuiltInRouter {
        fn name(&self) -> &'static str {
            self.0
        }
    }

    /// The arguments are intentionally opaque: routing behavior is out of scope.
    pub fn outbox<T: Send + Sync + 'static>(_indexers: T) -> RouterHandle {
        Arc::new(BuiltInRouter("outbox"))
    }

    pub fn hints() -> RouterHandle {
        Arc::new(BuiltInRouter("hints"))
    }

    pub fn fallback<T: Send + Sync + 'static>(_relays: T) -> RouterHandle {
        Arc::new(BuiltInRouter("fallback"))
    }

    /// Adapts an app-owned implementation into the collection representation.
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

/// Uses real `nostr::Keys` and `nostr::PublicKey` where identity shape matters.
pub enum Login {
    Private(Keys),
    ReadOnly(ReadOnly),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Session {
    id: u64,
    public_key: PublicKey,
    access: Access,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Access {
    Signing,
    ReadOnly,
}

impl Session {
    pub fn public_key(&self) -> PublicKey {
        self.public_key
    }

    pub fn is_read_only(&self) -> bool {
        self.access == Access::ReadOnly
    }
}

#[derive(Clone, Default)]
pub struct Sessions {
    state: Arc<Mutex<SessionState>>,
}

#[derive(Default)]
struct SessionState {
    next_id: u64,
    current: Option<Session>,
}

impl Sessions {
    /// Login is local bookkeeping only; it has no relay-authentication effect.
    pub fn login(&self, login: Login) -> Session {
        let (public_key, access) = match login {
            Login::Private(keys) => (keys.public_key(), Access::Signing),
            Login::ReadOnly(read_only) => (read_only.public_key(), Access::ReadOnly),
        };
        let mut state = self
            .state
            .lock()
            .expect("spike session mutex is not poisoned");
        state.next_id += 1;
        let session = Session {
            id: state.next_id,
            public_key,
            access,
        };
        state.current = Some(session.clone());
        session
    }

    pub fn current(&self) -> Option<Session> {
        self.state
            .lock()
            .expect("spike session mutex is not poisoned")
            .current
            .clone()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthRequest {
    pub session: Session,
    pub relay: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthDecision {
    Allow(&'static str),
    Deny(&'static str),
    NoDecision,
}

/// Native public policy trait: custom implementers return an ordinary `async`
/// block (or another `Send` future), never an explicit boxed future.
pub trait AuthPolicy: Send + Sync + 'static {
    fn decide(&self, request: AuthRequest) -> impl Future<Output = AuthDecision> + Send;
}

type ErasedAuthDecisionFuture<'policy> =
    Pin<Box<dyn Future<Output = AuthDecision> + Send + 'policy>>;

/// Private object-safe adaptation for the heterogeneous collection. Its future
/// is lifetime-bound because a native policy future may borrow its policy.
trait ErasedAuthPolicy: Send + Sync + 'static {
    fn decide_erased(&self, request: AuthRequest) -> ErasedAuthDecisionFuture<'_>;
}

impl<P: AuthPolicy> ErasedAuthPolicy for P {
    fn decide_erased(&self, request: AuthRequest) -> ErasedAuthDecisionFuture<'_> {
        Box::pin(AuthPolicy::decide(self, request))
    }
}

/// Opaque heterogeneous-policy collection element. Its erased representation
/// is deliberately private to this crate.
pub struct AuthPolicyHandle(Arc<dyn ErasedAuthPolicy>);

impl AuthPolicyHandle {
    fn erase<P: AuthPolicy>(policy: P) -> Self {
        Self(Arc::new(policy))
    }

    fn decide(&self, request: AuthRequest) -> ErasedAuthDecisionFuture<'_> {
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

    struct Asynchronous<F>(F);

    impl<F, Fut> AuthPolicy for Asynchronous<F>
    where
        F: Fn(AuthRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = AuthDecision> + Send + 'static,
    {
        fn decide(&self, request: AuthRequest) -> impl Future<Output = AuthDecision> + Send {
            (self.0)(request)
        }
    }

    /// A synchronous callback needs no caller-visible future or box.
    pub fn synchronous<F>(callback: F) -> AuthPolicyHandle
    where
        F: Fn(AuthRequest) -> AuthDecision + Send + Sync + 'static,
    {
        AuthPolicyHandle::erase(Synchronous(callback))
    }

    /// An async callback supplies its ordinary `async` block or future.
    pub fn asynchronous<F, Fut>(callback: F) -> AuthPolicyHandle
    where
        F: Fn(AuthRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = AuthDecision> + Send + 'static,
    {
        AuthPolicyHandle::erase(Asynchronous(callback))
    }

    /// The one conversion point for a custom implementation.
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

/// Internal builder-state marker. It is public only because it appears in the
/// default type parameters of the illustrative public types below.
pub struct Missing;

pub struct Assembly<S = Missing> {
    routers: Vec<RouterHandle>,
    auth_policies: Vec<AuthPolicyHandle>,
    stores: S,
}

pub struct Fava<S = Missing> {
    routers: Vec<RouterHandle>,
    stores: S,
    auth_policies: Vec<AuthPolicyHandle>,
    sessions: Sessions,
}

impl Fava<Missing> {
    // The spike intentionally preserves the proposed `Fava::new().routers(...)`
    // shape, whose first value is a builder rather than a completed Fava.
    #[allow(clippy::new_ret_no_self)]
    pub fn new() -> Assembly<Missing> {
        Assembly {
            routers: Vec::new(),
            auth_policies: Vec::new(),
            stores: Missing,
        }
    }
}

impl<S> Assembly<S> {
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
}

impl Assembly<Missing> {
    pub fn stores<EventCacheBackend, PublishQueueBackend>(
        self,
        stores: Stores<EventCacheBackend, PublishQueueBackend>,
    ) -> Assembly<Stores<EventCacheBackend, PublishQueueBackend>>
    where
        EventCacheBackend: EventCache,
        PublishQueueBackend: PublishQueue,
    {
        Assembly {
            routers: self.routers,
            auth_policies: self.auth_policies,
            stores,
        }
    }
}

#[derive(Debug)]
pub struct BuildError;

impl<EventCacheBackend, PublishQueueBackend>
    Assembly<Stores<EventCacheBackend, PublishQueueBackend>>
where
    EventCacheBackend: EventCache,
    PublishQueueBackend: PublishQueue,
{
    /// Kept as `Result` solely to prove the convergence-record call shape.
    /// This spike has no runtime validation and therefore always succeeds.
    pub fn build(self) -> Result<Fava<Stores<EventCacheBackend, PublishQueueBackend>>, BuildError> {
        Ok(Fava {
            routers: self.routers,
            stores: self.stores,
            auth_policies: self.auth_policies,
            sessions: Sessions::default(),
        })
    }
}

impl<S> Fava<S> {
    pub fn sessions(&self) -> Sessions {
        self.sessions.clone()
    }

    pub fn with_session(&self, session: &Session) -> SessionActions<'_, S> {
        SessionActions {
            fava: self,
            session: session.clone(),
        }
    }

    pub fn router_names(&self) -> Vec<&'static str> {
        self.routers.iter().map(|router| router.name()).collect()
    }

    /// Evaluates in declared order. A final decision prevents later policies
    /// from running; an async policy is awaited before continuing.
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

    pub fn stores(&self) -> &S {
        &self.stores
    }
}

pub struct SessionActions<'fava, S> {
    fava: &'fava Fava<S>,
    session: Session,
}

impl<S> SessionActions<'_, S> {
    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn fava(&self) -> &Fava<S> {
        self.fava
    }

    /// This proves the intended accepting position for the public nostr type;
    /// it does not sign or enqueue anything.
    pub async fn sign(&self, _builder: EventBuilder) -> Result<(), UnsupportedOperation> {
        if self.session.is_read_only() {
            Err(UnsupportedOperation::ReadOnly)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum UnsupportedOperation {
    ReadOnly,
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Weak,
    };

    #[derive(Default)]
    struct TestEventCache;
    impl EventCache for TestEventCache {}

    #[derive(Default)]
    struct TestPublishQueue;
    impl PublishQueue for TestPublishQueue {}

    struct AppRouter(Arc<AtomicUsize>);
    impl Router for AppRouter {
        fn name(&self) -> &'static str {
            self.0.fetch_add(1, Ordering::SeqCst);
            "app-router"
        }
    }

    struct AppPolicy(Arc<AtomicUsize>);
    impl AuthPolicy for AppPolicy {
        fn decide(&self, _request: AuthRequest) -> impl Future<Output = AuthDecision> + Send {
            self.0.fetch_add(1, Ordering::SeqCst);
            async { AuthDecision::NoDecision }
        }
    }

    fn assembly() -> Fava<Stores<TestEventCache, TestPublishQueue>> {
        Fava::new()
            .routers([
                routers::outbox(["wss://indexer.example"]),
                routers::hints(),
                routers::fallback(["wss://fallback.example"]),
            ])
            .stores(Stores {
                event_cache: TestEventCache,
                publish_queue: TestPublishQueue,
            })
            .auth_policies([auth::synchronous(|_| AuthDecision::NoDecision)])
            .build()
            .expect("type-only assembly has no build failure")
    }

    #[test]
    fn heterogeneous_builtins_and_concrete_store_backends_compile() {
        let fava = assembly();
        assert_eq!(fava.router_names(), ["outbox", "hints", "fallback"]);

        fn keeps_app_store_types(_: &Fava<Stores<TestEventCache, TestPublishQueue>>) {}
        keeps_app_store_types(&fava);
    }

    #[test]
    fn custom_router_is_owned_by_the_built_fava() {
        let calls = Arc::new(AtomicUsize::new(0));
        let weak: Weak<AtomicUsize> = Arc::downgrade(&calls);
        let fava = Fava::new()
            .routers([routers::custom(AppRouter(calls.clone()))])
            .stores(Stores {
                event_cache: TestEventCache,
                publish_queue: TestPublishQueue,
            })
            .auth_policies([])
            .build()
            .unwrap();
        drop(calls);

        assert_eq!(fava.router_names(), ["app-router"]);
        assert_eq!(weak.upgrade().unwrap().load(Ordering::SeqCst), 1);
        drop(fava);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn sync_async_and_custom_policies_observe_order() {
        let callback_calls = Arc::new(AtomicUsize::new(0));
        let custom_calls = Arc::new(AtomicUsize::new(0));
        let late_calls = Arc::new(AtomicUsize::new(0));
        let callback_weak = Arc::downgrade(&callback_calls);
        let custom_weak = Arc::downgrade(&custom_calls);
        let callback_probe = callback_calls.clone();
        let late_probe = late_calls.clone();
        let fava = Fava::new()
            .routers([routers::hints()])
            .stores(Stores {
                event_cache: TestEventCache,
                publish_queue: TestPublishQueue,
            })
            .auth_policies([
                auth::synchronous(|_| AuthDecision::NoDecision),
                auth::custom(AppPolicy(custom_calls.clone())),
                auth::asynchronous(move |_| {
                    let callback_probe = callback_probe.clone();
                    async move {
                        callback_probe.fetch_add(1, Ordering::SeqCst);
                        AuthDecision::Allow("async callback")
                    }
                }),
                auth::synchronous(move |_| {
                    late_probe.fetch_add(1, Ordering::SeqCst);
                    AuthDecision::Deny("must not run")
                }),
            ])
            .build()
            .unwrap();
        drop(callback_calls);
        drop(custom_calls);
        let session = fava.sessions().login(Login::Private(Keys::generate()));

        assert_eq!(
            block_on(fava.authenticate(AuthRequest {
                session,
                relay: "wss://relay.example".into()
            })),
            Authentication::Allowed("async callback")
        );
        assert_eq!(callback_weak.upgrade().unwrap().load(Ordering::SeqCst), 1);
        assert_eq!(custom_weak.upgrade().unwrap().load(Ordering::SeqCst), 1);
        assert_eq!(late_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn login_read_only_and_with_session_preserve_bound_identity() {
        let fava = assembly();
        let signing = fava.sessions().login(Login::Private(Keys::generate()));
        let observer = fava.sessions().login(Login::ReadOnly(ReadOnly::new(
            Keys::generate().public_key(),
        )));
        let actions = fava.with_session(&signing);

        assert_ne!(
            fava.sessions().current().unwrap().public_key(),
            actions.session().public_key()
        );
        assert!(observer.is_read_only());
        assert!(!actions.session().is_read_only());
    }

    #[test]
    fn native_custom_and_fava_evaluation_futures_are_send() {
        fn assert_send<T: Send>(_: T) {}
        let custom = AppPolicy(Arc::new(AtomicUsize::new(0)));
        let custom_session = Session {
            id: 1,
            public_key: Keys::generate().public_key(),
            access: Access::Signing,
        };
        assert_send(custom.decide(AuthRequest {
            session: custom_session,
            relay: "wss://relay.example".into(),
        }));

        let fava = assembly();
        let session = fava.sessions().login(Login::Private(Keys::generate()));
        assert_send(fava.authenticate(AuthRequest {
            session,
            relay: "wss://relay.example".into(),
        }));
    }
}
