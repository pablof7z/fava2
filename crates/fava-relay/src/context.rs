//! What every relay made from one context shares: the transport, the event
//! cache, the AUTH policy and signer, relay documents, and shutdown.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_accounts::Accounts;
use fava_events::{AcceptanceError, Clock, EventStore, Events, RelayUrl};
use fava_live::{Live, Value};
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, Tag};
use serde_json::Value as JsonValue;
use tokio::sync::watch;
use tokio_util::task::TaskTracker;

use crate::transport::{BoxFuture, DocumentResult, Transport};

/// What storing one relay event in the cache did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventAcceptance {
    Accepted,
    Invalid(String),
    Failed(String),
    Indeterminate(String),
}

/// An event cache supplied from outside, for tests and adapters.
pub trait EventAcceptor: Send + Sync + 'static {
    fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance>;
}

/// The cache a relay stores into and replays from.
trait Cache: Send + Sync + 'static {
    fn accept(&self, relay: RelayUrl, event: Event) -> EventAcceptance;
    /// Stored events matching `filters` that `relay` has sent.
    fn seen_on(&self, relay: &RelayUrl, filters: &[Filter]) -> Vec<Arc<Event>>;
}

impl<S: EventStore, C: Clock> Cache for Events<S, C> {
    fn accept(&self, relay: RelayUrl, event: Event) -> EventAcceptance {
        match Events::accept(self, event, Some(relay)) {
            Ok(_) => EventAcceptance::Accepted,
            Err(AcceptanceError::BadId) => EventAcceptance::Invalid("invalid event id".into()),
            Err(AcceptanceError::BadSignature) => {
                EventAcceptance::Invalid("invalid event signature".into())
            }
            Err(AcceptanceError::Indeterminate(_)) => {
                EventAcceptance::Indeterminate("Events commit outcome is indeterminate".into())
            }
            Err(AcceptanceError::Store(_)) => {
                EventAcceptance::Failed("Events store rejected acceptance".into())
            }
            Err(AcceptanceError::ExpiryBlocked) => {
                EventAcceptance::Failed("Events expiry recovery is blocked".into())
            }
            Err(AcceptanceError::Closed) => {
                EventAcceptance::Failed("Events owner is closed".into())
            }
        }
    }

    fn seen_on(&self, relay: &RelayUrl, filters: &[Filter]) -> Vec<Arc<Event>> {
        let Ok(snapshot) = self.current() else {
            return Vec::new();
        };
        snapshot
            .query(filters, Some(&[relay.clone()].into()))
            .iter()
            .map(|record| record.event_arc())
            .collect()
    }
}

enum CacheOwner {
    Injected(Arc<dyn EventAcceptor>),
    Direct(Arc<dyn Cache>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub text: String,
    pub attempt: u64,
    pub required_account: Option<PublicKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthenticationDecision {
    Decline,
    Authenticate { account: PublicKey },
}

pub type AuthenticationDecisionFuture = BoxFuture<AuthenticationDecision>;

pub trait AuthenticationPolicy: Send + Sync + 'static {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Decline;

impl AuthenticationPolicy for Decline {
    fn decide(&self, _: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        Box::pin(async { AuthenticationDecision::Decline })
    }
}

pub trait AuthenticationSigner: Send + Sync + 'static {
    /// Signs a NIP-42 AUTH event for `account`.
    fn sign(
        &self,
        account: PublicKey,
        relay: RelayUrl,
        challenge: String,
    ) -> BoxFuture<Result<Event, String>>;
}

struct NoSigner;

impl AuthenticationSigner for NoSigner {
    fn sign(&self, _: PublicKey, _: RelayUrl, _: String) -> BoxFuture<Result<Event, String>> {
        Box::pin(async { Err("no authentication signer is installed".into()) })
    }
}

enum SignerOwner {
    Injected(Arc<dyn AuthenticationSigner>),
    Accounts(Accounts),
}

/// Who decides whether to authenticate, and who signs.
struct Auth {
    policy: Arc<dyn AuthenticationPolicy>,
    signer: SignerOwner,
}

/// A relay's NIP-11 document.
#[derive(Debug, Clone, PartialEq)]
pub struct RelayDocument {
    pub fields: JsonValue,
    pub self_key: Option<PublicKey>,
}

pub(crate) type DocumentState = Option<Result<RelayDocument, String>>;

pub(crate) struct DocumentSlot {
    value: Value<DocumentState>,
    requested: AtomicBool,
    /// Connections made to this URL by any relay from this context. The
    /// slot outlives each `Relay`, so a relay asked for again still counts.
    connections: std::sync::atomic::AtomicU64,
}

pub(crate) struct ContextInner {
    pub(crate) transport: Arc<dyn Transport>,
    /// Dropped at shutdown, so a REQ still held cannot keep the store open.
    cache: Mutex<Option<Arc<CacheOwner>>>,
    /// The AUTH policy and signer, dropped at shutdown like the cache.
    auth: Mutex<Option<Arc<Auth>>>,
    pub(crate) reply_timeout: Duration,
    pub(crate) tasks: TaskTracker,
    stopped: AtomicBool,
    pub(crate) stop: watch::Sender<bool>,
    documents: Mutex<BTreeMap<RelayUrl, Arc<DocumentSlot>>>,
}

/// Shared by every relay made from it. Built once by the app's relay pool.
#[derive(Clone)]
pub struct RelayContext {
    pub(crate) inner: Arc<ContextInner>,
}

impl RelayContext {
    fn build(
        transport: Arc<dyn Transport>,
        cache: CacheOwner,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: SignerOwner,
    ) -> Self {
        Self {
            inner: Arc::new(ContextInner {
                transport,
                cache: Mutex::new(Some(Arc::new(cache))),
                auth: Mutex::new(Some(Arc::new(Auth { policy, signer }))),
                reply_timeout: Duration::from_secs(30),
                tasks: TaskTracker::new(),
                stopped: AtomicBool::new(false),
                stop: watch::channel(false).0,
                documents: Mutex::new(BTreeMap::new()),
            }),
        }
    }

    /// Relays that store into an injected cache and never authenticate.
    pub fn new(transport: Arc<dyn Transport>, events: Arc<dyn EventAcceptor>) -> Self {
        Self::build(
            transport,
            CacheOwner::Injected(events),
            Arc::new(Decline),
            SignerOwner::Injected(Arc::new(NoSigner)),
        )
    }

    /// Relays that store into `events` and never authenticate.
    pub fn with_events<S: EventStore, C: Clock>(
        transport: Arc<dyn Transport>,
        events: Events<S, C>,
    ) -> Self {
        Self::build(
            transport,
            CacheOwner::Direct(Arc::new(events)),
            Arc::new(Decline),
            SignerOwner::Injected(Arc::new(NoSigner)),
        )
    }

    /// Relays that store into an injected cache and authenticate with `signer`
    /// when `policy` agrees.
    pub fn with_authentication(
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventAcceptor>,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: Arc<dyn AuthenticationSigner>,
    ) -> Self {
        Self::build(
            transport,
            CacheOwner::Injected(events),
            policy,
            SignerOwner::Injected(signer),
        )
    }

    /// Relays that store into `events` and authenticate as an Accounts
    /// account when `policy` agrees.
    pub fn with_events_and_authentication<S: EventStore, C: Clock>(
        transport: Arc<dyn Transport>,
        events: Events<S, C>,
        policy: Arc<dyn AuthenticationPolicy>,
        accounts: Accounts,
    ) -> Self {
        Self::build(
            transport,
            CacheOwner::Direct(Arc::new(events)),
            policy,
            SignerOwner::Accounts(accounts),
        )
    }

    /// Replaces how long a send or count waits for the relay's answer.
    pub fn with_reply_timeout(self, timeout: Duration) -> Self {
        let inner = Arc::try_unwrap(self.inner)
            .unwrap_or_else(|_| panic!("reply timeout must be set before relays are made"));
        Self {
            inner: Arc::new(ContextInner {
                reply_timeout: timeout,
                ..inner
            }),
        }
    }

    /// Closes every relay made from this context. Awaiting the future proves
    /// their tasks have finished.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.inner.stopped.store(true, Ordering::Release);
        self.inner.stop.send_replace(true);
        let cache = self
            .inner
            .cache
            .lock()
            .expect("relay cache poisoned")
            .take();
        let auth = self.inner.auth.lock().expect("relay auth poisoned").take();
        drop((cache, auth));
        self.inner.tasks.close();
        let tasks = self.inner.tasks.clone();
        async move { tasks.wait().await }
    }

    pub fn is_shutdown(&self) -> bool {
        self.inner.stopped.load(Ordering::Acquire)
    }
}

impl ContextInner {
    pub(crate) fn is_shutdown(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Offers `event` to the cache; resolves once the cache has decided.
    fn cache(&self) -> Option<Arc<CacheOwner>> {
        self.cache.lock().expect("relay cache poisoned").clone()
    }

    pub(crate) fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance> {
        let Some(cache) = self.cache() else {
            return Box::pin(async { EventAcceptance::Failed("fava shut down".into()) });
        };
        match &*cache {
            CacheOwner::Injected(events) => events.accept(relay, event),
            CacheOwner::Direct(cache) => {
                if self.is_shutdown() {
                    return Box::pin(async { EventAcceptance::Failed("fava shut down".into()) });
                }
                let cache = Arc::clone(cache);
                let accepted = self
                    .tasks
                    .spawn_blocking(move || cache.accept(relay, event));
                Box::pin(async move {
                    accepted.await.unwrap_or_else(|error| {
                        EventAcceptance::Failed(format!("event storage task failed: {error}"))
                    })
                })
            }
        }
    }

    pub(crate) fn seen_on(&self, relay: &RelayUrl, filters: &[Filter]) -> Vec<Arc<Event>> {
        match self.cache().as_deref() {
            None | Some(CacheOwner::Injected(_)) => Vec::new(),
            Some(CacheOwner::Direct(cache)) => cache.seen_on(relay, filters),
        }
    }

    /// Answers a NIP-42 challenge, as `required` when given.
    pub(crate) async fn authenticate(
        &self,
        relay: RelayUrl,
        attempt: u64,
        challenge: String,
        required: Option<PublicKey>,
    ) -> Result<Event, String> {
        let request = AuthenticationChallenge {
            relay: relay.clone(),
            text: challenge.clone(),
            attempt,
            required_account: required,
        };
        let Some(auth) = self.auth.lock().expect("relay auth poisoned").clone() else {
            return Err("fava shut down".into());
        };
        let Auth { policy, signer } = &*auth;
        let AuthenticationDecision::Authenticate { account } = policy.decide(request).await else {
            return Err("authentication declined".into());
        };
        if required.is_some_and(|required| required != account) {
            return Err("chosen account is not the event's author".into());
        }
        let event = match signer {
            SignerOwner::Injected(signer) => {
                signer
                    .sign(account, relay.clone(), challenge.clone())
                    .await?
            }
            SignerOwner::Accounts(accounts) => {
                let builder = EventBuilder::new(Kind::from(22242), "")
                    .tag(Tag::parse(["relay", relay.as_str()]).map_err(|error| error.to_string())?)
                    .tag(
                        Tag::parse(["challenge", challenge.as_str()])
                            .map_err(|error| error.to_string())?,
                    );
                let signing = accounts.wait_and_sign(builder, account);
                let mut changes = signing.live();
                loop {
                    match signing.snapshot().as_ref() {
                        Some(Ok(event)) => break event.clone(),
                        Some(Err(error)) => return Err(error.to_string()),
                        None => {
                            changes.changed().await.map_err(|_| {
                                "Accounts closed before authentication signing completed"
                                    .to_string()
                            })?;
                        }
                    }
                }
            }
        };
        let tagged =
            |name: &str, value: &str| event.tags.iter().any(|tag| tag.as_slice() == [name, value]);
        if event.pubkey != account
            || event.kind != Kind::from(22242)
            || !event.verify_id()
            || !event.verify_signature()
            || !tagged("relay", relay.as_str())
            || !tagged("challenge", challenge.as_str())
        {
            return Err("authentication signer returned an invalid NIP-42 event".into());
        }
        Ok(event)
    }

    fn document_slot(&self, relay: &RelayUrl) -> Arc<DocumentSlot> {
        Arc::clone(
            self.documents
                .lock()
                .expect("relay documents poisoned")
                .entry(relay.clone())
                .or_insert_with(|| {
                    Arc::new(DocumentSlot {
                        value: Value::new(None),
                        requested: AtomicBool::new(false),
                        connections: std::sync::atomic::AtomicU64::new(0),
                    })
                }),
        )
    }

    /// The relay's document, fetched now if nobody asked for it before.
    pub(crate) fn document(self: &Arc<Self>, relay: &RelayUrl) -> Live<DocumentState> {
        let slot = self.document_slot(relay);
        if !slot.requested.swap(true, Ordering::AcqRel) {
            self.fetch_document(relay.clone(), Arc::clone(&slot));
        }
        slot.value.live()
    }

    /// A connection to `relay` opened. Every connection after the first
    /// fetches the document again if anyone has asked for it: the relay may
    /// have changed since.
    pub(crate) fn connected(self: &Arc<Self>, relay: &RelayUrl) {
        let slot = self.document_slot(relay);
        let earlier = slot.connections.fetch_add(1, Ordering::AcqRel);
        if earlier > 0 && slot.requested.load(Ordering::Acquire) {
            self.fetch_document(relay.clone(), slot);
        }
    }

    fn fetch_document(self: &Arc<Self>, relay: RelayUrl, slot: Arc<DocumentSlot>) {
        if self.is_shutdown() {
            return;
        }
        let fetch = self.transport.document(relay);
        let mut stop = self.stop.subscribe();
        self.tasks.spawn(async move {
            let result = tokio::select! {
                _ = stop.wait_for(|stopped| *stopped) => return,
                result = fetch => result,
            };
            let state = match result {
                Ok(DocumentResult::Present(fields)) => {
                    let self_key = fields
                        .get("self")
                        .and_then(JsonValue::as_str)
                        .and_then(|key| PublicKey::parse(key).ok());
                    Ok(RelayDocument { fields, self_key })
                }
                Ok(DocumentResult::Missing) => Err("relay serves no NIP-11 document".to_owned()),
                // A later fetch that could not reach the relay keeps the
                // document already fetched.
                Err(_) if matches!(slot.value.snapshot().as_ref(), Some(Ok(_))) => return,
                Err(error) => Err(error.to_string()),
            };
            let _ = slot.value.set(Some(state));
        });
    }
}
