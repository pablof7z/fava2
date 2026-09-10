//! Retained autonomous relay operations and their injected I/O contracts.

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fava_accounts::{Accounts, SigningRequestPhase};
use fava_events::{AcceptanceError, Clock, EventStore, Events, RelayUrl};
use fava_live::{Live, Value};
use nostr::prelude::{Event, EventBuilder, EventId, Filter, Kind, PublicKey, Tag};
use serde_json::{Value as JsonValue, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::task::TaskTracker;

#[path = "connection.rs"]
mod connection;
use connection::{ConnectionClaim, ConnectionNotice, ConnectionRegistration, ConnectionRegistry};
#[path = "req.rs"]
mod req;
use req::{ReadGroup, ReadGroups, ReadRegistration};
#[cfg(test)]
#[path = "shutdown_tests.rs"]
mod shutdown_tests;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperationId(u64);

impl OperationId {
    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundFrame {
    Req {
        subscription_id: String,
        filters: Vec<Filter>,
    },
    Event {
        event: Event,
    },
    Close {
        subscription_id: String,
    },
    Auth {
        event: Event,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboundFrame {
    Event {
        subscription_id: String,
        event: Event,
    },
    Eose {
        subscription_id: String,
    },
    Closed {
        subscription_id: String,
        message: String,
    },
    Ok {
        event_id: EventId,
        accepted: bool,
        message: Option<String>,
    },
    Auth {
        challenge: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(String);

impl WireError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}
impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for WireError {}

pub fn encode(frame: &OutboundFrame) -> Result<String, WireError> {
    let value = match frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => {
            let mut values = vec![
                JsonValue::String("REQ".into()),
                JsonValue::String(subscription_id.clone()),
            ];
            values.extend(
                filters
                    .iter()
                    .map(|filter| serde_json::to_value(filter).expect("nostr filter serializes")),
            );
            JsonValue::Array(values)
        }
        OutboundFrame::Event { event } => json!(["EVENT", event]),
        OutboundFrame::Close { subscription_id } => json!(["CLOSE", subscription_id]),
        OutboundFrame::Auth { event } => json!(["AUTH", event]),
    };
    serde_json::to_string(&value).map_err(|error| WireError::new(error.to_string()))
}

pub fn decode(text: &str) -> Result<InboundFrame, WireError> {
    let JsonValue::Array(values) = serde_json::from_str::<JsonValue>(text)
        .map_err(|error| WireError::new(error.to_string()))?
    else {
        return Err(WireError::new("frame is not an array"));
    };
    let Some(kind) = values.first().and_then(JsonValue::as_str) else {
        return Err(WireError::new("frame has no string kind"));
    };
    let string = |index: usize| {
        values
            .get(index)
            .and_then(JsonValue::as_str)
            .map(str::to_owned)
            .ok_or_else(|| WireError::new(format!("{kind} frame field {index} is not a string")))
    };
    match kind {
        "EVENT" => Ok(InboundFrame::Event {
            subscription_id: string(1)?,
            event: serde_json::from_value(
                values
                    .get(2)
                    .cloned()
                    .ok_or_else(|| WireError::new("EVENT is missing event"))?,
            )
            .map_err(|error| WireError::new(error.to_string()))?,
        }),
        "EOSE" => Ok(InboundFrame::Eose {
            subscription_id: string(1)?,
        }),
        "CLOSED" => Ok(InboundFrame::Closed {
            subscription_id: string(1)?,
            message: string(2)?,
        }),
        "OK" => Ok(InboundFrame::Ok {
            event_id: serde_json::from_value(
                values
                    .get(1)
                    .cloned()
                    .ok_or_else(|| WireError::new("OK is missing event id"))?,
            )
            .map_err(|error| WireError::new(error.to_string()))?,
            accepted: values
                .get(2)
                .and_then(JsonValue::as_bool)
                .ok_or_else(|| WireError::new("OK accepted field is not a bool"))?,
            message: values.get(3).map(|_| string(3)).transpose()?,
        }),
        "AUTH" => Ok(InboundFrame::Auth {
            challenge: string(1)?,
        }),
        other => Err(WireError::new(format!("unsupported inbound frame {other}"))),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError(String);

impl TransportError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}
impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for TransportError {}

#[derive(Debug, Clone, PartialEq)]
pub enum DocumentResult {
    Present(JsonValue),
    Missing,
}

pub struct TransportSession {
    pub writer: Arc<dyn TransportWriter>,
    pub incoming: mpsc::Receiver<Result<InboundFrame, TransportError>>,
}

pub trait TransportWriter: Send + Sync + 'static {
    /// Resolves only after the socket write completes, never on queue admission.
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>>;
    /// Completes after this session's owned I/O tasks and socket resources have
    /// been destroyed, not merely after requesting that they stop.
    fn close(&self) -> BoxFuture<()>;
}

pub trait Transport: Send + Sync + 'static {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<DocumentResult, TransportError>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventAcceptance {
    Accepted,
    Invalid(String),
    Failed(String),
    Indeterminate(String),
}

pub trait EventAcceptor: Send + Sync + 'static {
    fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance>;
}

trait DirectEvents: Send + Sync + 'static {
    fn accept(&self, relay: RelayUrl, event: Event) -> EventAcceptance;
}

impl<S: EventStore, C: Clock> DirectEvents for Events<S, C> {
    fn accept(&self, relay: RelayUrl, event: Event) -> EventAcceptance {
        match self.accept(event, Some(relay)) {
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
}

enum EventAcceptanceOwner {
    Injected(Arc<dyn EventAcceptor>),
    Direct(Arc<dyn DirectEvents>),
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
    /// Legacy injected signing seam used by isolated relay tests and adapters.
    fn sign(
        &self,
        account: PublicKey,
        relay: RelayUrl,
        challenge: String,
    ) -> BoxFuture<Result<Event, String>>;
}

#[derive(Default)]
struct NoSigner;

impl AuthenticationSigner for NoSigner {
    fn sign(&self, _: PublicKey, _: RelayUrl, _: String) -> BoxFuture<Result<Event, String>> {
        Box::pin(async { Err("no authentication signer is installed".into()) })
    }
}

enum AuthenticationSigningOwner {
    Injected(Arc<dyn AuthenticationSigner>),
    Accounts(Accounts),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayReadEnd {
    Closed { message: String },
    Transport { reason: String },
    Authentication { reason: String },
    AuthenticationRefused { message: Option<String> },
    OwnerShutdown,
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayOperationStage {
    Connecting,
    Writing,
    Receiving,
    AwaitingReply,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayInterruption {
    pub attempt: u64,
    pub stage: RelayOperationStage,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayReadPhase {
    /// This relay's compatible pending demands are being compiled. Connection
    /// demand already exists; this phase says nothing about socket readiness.
    Pending,
    Connecting,
    Writing,
    /// The REQ write completed and the relay may deliver both stored and live
    /// events. Initial-response processing is reported separately.
    Receiving,
    /// The relay closed the REQ as authentication-required and Relays is
    /// awaiting signing, AUTH acknowledgement, or the resumed REQ write.
    Authenticating,
    /// Retry policy is evaluated only after this attempt-attributed fact is
    /// published.
    Interrupted(RelayInterruption),
    Ended(RelayReadEnd),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayEventAcceptanceFailure {
    Failed { reason: String },
    Indeterminate { reason: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelayReadResponse {
    /// Actual EOSE observed on the current connection attempt.
    pub eose_received: bool,
    pub accepted_events: u64,
    pub invalid_events: u64,
    pub acceptance_failure: Option<RelayEventAcceptanceFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayReadAttemptResponse {
    pub attempt: u64,
    pub response: RelayReadResponse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayInitialResponseOutcome {
    Succeeded,
    AcceptanceFailed(RelayEventAcceptanceFailure),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayProcessedInitialResponse {
    /// The connection attempt that supplied this exact EOSE boundary.
    pub attempt: u64,
    /// Response facts through EOSE, excluding later live events.
    pub response: RelayReadResponse,
    pub outcome: RelayInitialResponseOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayReadState {
    pub id: OperationId,
    pub relay: RelayUrl,
    /// This consumer's immutable logical filters.
    pub filters: Arc<[Filter]>,
    /// Physical REQ identity. Covering consumers share this provider's actual
    /// attempt and response history, including when they attach after EOSE.
    pub provider: OperationId,
    /// Physical filters, sealed at the provider's original grouping deadline.
    pub provider_filters: Arc<[Filter]>,
    pub attempt: u64,
    pub phase: RelayReadPhase,
    /// Response facts belonging only to `attempt`.
    pub current_response: RelayReadResponse,
    /// Exact response facts from the immediately superseded attempt.
    pub previous_attempt: Option<RelayReadAttemptResponse>,
    /// Most recent EOSE boundary whose preceding acceptance work was processed.
    /// This single attributable record survives reconnects until replaced by a
    /// later processed boundary.
    pub processed_initial_response: Option<RelayProcessedInitialResponse>,
    /// Most recent connection-attempt interruption, retained across retries.
    pub last_interruption: Option<RelayInterruption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelaySendEnd {
    Unconfirmed { reason: String },
    Authentication { reason: String },
    AuthenticationRefused { message: Option<String> },
    OwnerShutdown,
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelaySendPhase {
    Connecting,
    Writing,
    AwaitingReply,
    Authenticating,
    Interrupted(RelayInterruption),
    Accepted { message: Option<String> },
    Refused { message: Option<String> },
    Ended(RelaySendEnd),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelaySendState {
    pub id: OperationId,
    pub relay: RelayUrl,
    pub event_id: EventId,
    pub attempt: u64,
    pub phase: RelaySendPhase,
    /// Most recent connection-attempt interruption, retained across retries.
    pub last_interruption: Option<RelayInterruption>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelayDocument {
    pub fields: JsonValue,
    pub self_key: Option<PublicKey>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RelayDocumentState {
    Loading,
    Present(RelayDocument),
    Missing,
    Failed { reason: String },
}

struct Cancellation(Weak<dyn Stoppable>);
impl Drop for Cancellation {
    fn drop(&mut self) {
        if let Some(control) = self.0.upgrade() {
            control.stop();
        }
    }
}

enum OperationDemand {
    None,
    Connection(Arc<ConnectionRegistration>),
    Read(Arc<ReadRegistration>),
}

struct Control<T> {
    value: Value<T>,
    cancel: watch::Sender<bool>,
    demand: OperationDemand,
}
impl<T> Control<T> {
    fn stop(&self) {
        match &self.demand {
            OperationDemand::None => {}
            OperationDemand::Connection(connection) => connection.release(),
            OperationDemand::Read(read) => read.release(),
        }
        self.cancel.send_replace(true);
    }
}

fn retained<T: Send + Sync + 'static>(control: &Arc<Control<T>>) -> Live<T> {
    let erased: Arc<dyn Stoppable> = control.clone();
    control
        .value
        .live()
        .retain_registration(Arc::new(Cancellation(Arc::downgrade(&erased))))
}

#[derive(Clone)]
pub struct RelayRead {
    id: OperationId,
    view: Live<RelayReadState>,
}
impl RelayRead {
    pub fn id(&self) -> OperationId {
        self.id
    }
    pub fn snapshot(&self) -> Arc<RelayReadState> {
        self.view.snapshot()
    }
    pub fn live(&self) -> Live<RelayReadState> {
        self.view.clone()
    }
}

#[derive(Clone)]
pub struct RelaySend {
    id: OperationId,
    view: Live<RelaySendState>,
    observation: Live<RelaySendState>,
}
impl RelaySend {
    pub fn id(&self) -> OperationId {
        self.id
    }
    pub fn snapshot(&self) -> Arc<RelaySendState> {
        self.view.snapshot()
    }
    pub fn live(&self) -> Live<RelaySendState> {
        self.view.clone()
    }

    /// Releases this handle's work retention and observes the same operation's
    /// final state without retaining its demand. Other retained handles or
    /// views still keep their own claim; this is not publication cancellation.
    pub fn release(self) -> Live<RelaySendState> {
        let Self {
            view, observation, ..
        } = self;
        drop(view);
        observation
    }
}

#[derive(Clone)]
pub struct RelayDocumentRead {
    id: OperationId,
    relay: RelayUrl,
    view: Live<RelayDocumentState>,
    refresh: mpsc::UnboundedSender<()>,
}
impl RelayDocumentRead {
    pub fn id(&self) -> OperationId {
        self.id
    }
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
    pub fn snapshot(&self) -> Arc<RelayDocumentState> {
        self.view.snapshot()
    }
    pub fn live(&self) -> Live<RelayDocumentState> {
        self.view.clone()
    }
    /// Requests a fresh fetch for this retained document identity.
    pub fn refresh(&self) {
        let _ = self.refresh.send(());
    }
}

trait Stoppable: Send + Sync {
    fn stop(&self);
}
impl<T: Send + Sync + 'static> Stoppable for Control<T> {
    fn stop(&self) {
        self.stop();
    }
}

struct Runtime {
    transport: Arc<dyn Transport>,
    events: EventAcceptanceOwner,
    policy: Arc<dyn AuthenticationPolicy>,
    signer: AuthenticationSigningOwner,
    next_id: AtomicU64,
    shutdown: AtomicBool,
    controls: Mutex<BTreeMap<OperationId, Weak<dyn Stoppable>>>,
    send_reply_timeout: Duration,
    connections: ConnectionRegistry,
    reads: ReadGroups,
    tasks: TaskTracker,
    /// Public admission and every task registration share this gate with
    /// shutdown. TaskTracker::close alone does not prevent later spawning.
    admission: Mutex<()>,
}

struct Owner {
    runtime: Arc<Runtime>,
}

#[derive(Clone)]
pub struct Relays {
    owner: Arc<Owner>,
}

impl Relays {
    pub fn new(transport: Arc<dyn Transport>, events: Arc<dyn EventAcceptor>) -> Self {
        Self::construct(
            transport,
            EventAcceptanceOwner::Injected(events),
            Arc::new(Decline),
            AuthenticationSigningOwner::Injected(Arc::new(NoSigner)),
            Duration::from_secs(30),
            true,
        )
    }

    /// Creates a relay owner that accepts incoming events directly into the
    /// supplied Events owner. Blocking store work is tracked by Relays and is
    /// included in [`Self::shutdown`] completion.
    pub fn with_events<S: EventStore, C: Clock>(
        transport: Arc<dyn Transport>,
        events: Events<S, C>,
    ) -> Self {
        Self::construct(
            transport,
            EventAcceptanceOwner::Direct(Arc::new(events)),
            Arc::new(Decline),
            AuthenticationSigningOwner::Injected(Arc::new(NoSigner)),
            Duration::from_secs(30),
            true,
        )
    }

    pub fn with_authentication(
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventAcceptor>,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: Arc<dyn AuthenticationSigner>,
    ) -> Self {
        // An arbitrary policy does not grant consent to share authentication
        // identity with another operation, even when both use the same URL.
        Self::construct(
            transport,
            EventAcceptanceOwner::Injected(events),
            policy,
            AuthenticationSigningOwner::Injected(signer),
            Duration::from_secs(30),
            false,
        )
    }

    /// Creates an authenticating relay owner backed directly by Events.
    pub fn with_events_and_authentication<S: EventStore, C: Clock>(
        transport: Arc<dyn Transport>,
        events: Events<S, C>,
        policy: Arc<dyn AuthenticationPolicy>,
        accounts: Accounts,
    ) -> Self {
        Self::construct(
            transport,
            EventAcceptanceOwner::Direct(Arc::new(events)),
            policy,
            AuthenticationSigningOwner::Accounts(accounts),
            Duration::from_secs(30),
            false,
        )
    }

    fn construct(
        transport: Arc<dyn Transport>,
        events: EventAcceptanceOwner,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: AuthenticationSigningOwner,
        send_reply_timeout: Duration,
        share_non_authenticating: bool,
    ) -> Self {
        Self {
            owner: Arc::new(Owner {
                runtime: Arc::new(Runtime {
                    transport,
                    events,
                    policy,
                    signer,
                    next_id: AtomicU64::new(1),
                    shutdown: AtomicBool::new(false),
                    controls: Mutex::new(BTreeMap::new()),
                    send_reply_timeout,
                    connections: ConnectionRegistry::new(share_non_authenticating),
                    reads: ReadGroups::new(share_non_authenticating),
                    tasks: TaskTracker::new(),
                    admission: Mutex::new(()),
                }),
            }),
        }
    }

    pub fn read(&self, relay: RelayUrl, filters: impl IntoIterator<Item = Filter>) -> RelayRead {
        // Evaluate caller-owned iterators outside our transition lock.
        let filters: Arc<[Filter]> = filters.into_iter().collect::<Vec<_>>().into();
        let admission = self
            .owner
            .runtime
            .admission
            .lock()
            .expect("relay admission poisoned");
        let id = self.next_id();
        let claim = (!self.is_shutdown()).then(|| {
            self.owner.runtime.reads.acquire(
                Arc::clone(&self.owner.runtime),
                relay.clone(),
                id,
                Arc::clone(&filters),
            )
        });
        let (cancel, receiver) = watch::channel(false);
        let control = Arc::new(Control {
            value: Value::new(claim.as_ref().map_or_else(
                || req::initial_state(id, relay, Arc::clone(&filters)),
                |claim| claim.snapshot(id, Arc::clone(&filters)),
            )),
            cancel,
            demand: claim.as_ref().map_or(OperationDemand::None, |claim| {
                OperationDemand::Read(Arc::clone(&claim.registration))
            }),
        });
        self.register(id, &control);
        let view = retained(&control);
        if let Some(claim) = claim {
            self.owner.runtime.tasks.spawn(req::observe(
                Arc::clone(&self.owner.runtime),
                control,
                receiver,
                filters,
                claim,
            ));
        } else {
            drop(admission);
            finish_read(&control.value, RelayReadEnd::OwnerShutdown);
            control.value.close();
        }
        RelayRead { id, view }
    }

    pub fn send(&self, relay: RelayUrl, event: Event) -> RelaySend {
        let admission = self
            .owner
            .runtime
            .admission
            .lock()
            .expect("relay admission poisoned");
        let id = self.next_id();
        let claim = (!self.is_shutdown()).then(|| {
            self.owner.runtime.connections.send(
                Arc::clone(&self.owner.runtime),
                relay.clone(),
                id,
                event.id,
                event.pubkey,
            )
        });
        let (cancel, receiver) = watch::channel(false);
        let control = Arc::new(Control {
            value: Value::new(RelaySendState {
                id,
                relay: relay.clone(),
                event_id: event.id,
                attempt: 0,
                phase: RelaySendPhase::Connecting,
                last_interruption: None,
            }),
            cancel,
            demand: claim.as_ref().map_or(OperationDemand::None, |claim| {
                OperationDemand::Connection(claim.registration())
            }),
        });
        self.register(id, &control);
        let observation = control.value.live();
        let view = retained(&control);
        if let Some(claim) = claim {
            self.owner.runtime.tasks.spawn(run_send(
                Arc::clone(&self.owner.runtime),
                control,
                receiver,
                relay,
                event,
                claim,
            ));
        } else {
            drop(admission);
            finish_send(&control.value, RelaySendEnd::OwnerShutdown);
            control.value.close();
        }
        RelaySend {
            id,
            view,
            observation,
        }
    }

    pub fn document(&self, relay: RelayUrl) -> RelayDocumentRead {
        let admission = self
            .owner
            .runtime
            .admission
            .lock()
            .expect("relay admission poisoned");
        let id = self.next_id();
        let (cancel, receiver) = watch::channel(false);
        let (refresh, refreshes) = mpsc::unbounded_channel();
        let control = Arc::new(Control {
            value: Value::new(RelayDocumentState::Loading),
            cancel,
            demand: OperationDemand::None,
        });
        let view = retained(&control);
        self.register(id, &control);
        if self.is_shutdown() {
            drop(admission);
            let _ = control.value.set(RelayDocumentState::Failed {
                reason: "relay owner shut down".into(),
            });
            control.value.close();
        } else {
            let _ = refresh.send(());
            self.owner.runtime.tasks.spawn(run_document(
                Arc::clone(&self.owner.runtime.transport),
                Arc::clone(&control),
                receiver,
                refreshes,
                relay.clone(),
            ));
        }
        RelayDocumentRead {
            id,
            relay,
            view,
            refresh,
        }
    }

    /// Stops admission and withdraws current demands synchronously. Awaiting
    /// the returned, non-retaining future proves all owned tasks have finished
    /// dropping their operation, connection and document resources.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.owner.shutdown();
        let tasks = self.owner.runtime.tasks.clone();
        async move { tasks.wait().await }
    }

    pub fn is_shutdown(&self) -> bool {
        self.owner.runtime.shutdown.load(Ordering::Acquire)
    }

    fn next_id(&self) -> OperationId {
        OperationId(self.owner.runtime.next_id.fetch_add(1, Ordering::Relaxed))
    }

    fn register<T: Send + Sync + 'static>(&self, id: OperationId, control: &Arc<Control<T>>) {
        let erased: Arc<dyn Stoppable> = control.clone();
        let mut controls = self
            .owner
            .runtime
            .controls
            .lock()
            .expect("relay controls lock poisoned");
        controls.retain(|_, control| control.strong_count() != 0);
        controls.insert(id, Arc::downgrade(&erased));
    }

    #[cfg(test)]
    fn with_test_send_reply_timeout(
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventAcceptor>,
        timeout: Duration,
    ) -> Self {
        Self::construct(
            transport,
            EventAcceptanceOwner::Injected(events),
            Arc::new(Decline),
            AuthenticationSigningOwner::Injected(Arc::new(NoSigner)),
            timeout,
            true,
        )
    }
}

impl Owner {
    fn shutdown(&self) {
        let admission = self
            .runtime
            .admission
            .lock()
            .expect("relay admission poisoned");
        if self.runtime.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        let controls: Vec<_> = self
            .runtime
            .controls
            .lock()
            .expect("relay controls lock poisoned")
            .values()
            .filter_map(Weak::upgrade)
            .collect();
        drop(admission);
        for control in controls {
            control.stop();
        }
        self.runtime.tasks.close();
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn wait_cancel(receiver: &mut watch::Receiver<bool>) {
    if *receiver.borrow() {
        return;
    }
    while receiver.changed().await.is_ok() {
        if *receiver.borrow() {
            return;
        }
    }
}

fn publish_read(value: &Value<RelayReadState>, change: impl FnOnce(&mut RelayReadState)) {
    let mut state = value.snapshot().as_ref().clone();
    change(&mut state);
    let _ = value.set(state);
}
fn finish_read(value: &Value<RelayReadState>, end: RelayReadEnd) {
    publish_read(value, |state| state.phase = RelayReadPhase::Ended(end));
}
fn interrupt_read(
    value: &Value<RelayReadState>,
    attempt: u64,
    stage: RelayOperationStage,
    reason: impl Into<String>,
) {
    let interruption = RelayInterruption {
        attempt,
        stage,
        reason: reason.into(),
    };
    publish_read(value, |state| {
        state.last_interruption = Some(interruption.clone());
        state.phase = RelayReadPhase::Interrupted(interruption);
    });
}
fn begin_read_attempt(state: &mut RelayReadState, attempt: u64) {
    if state.attempt != 0 {
        state.previous_attempt = Some(RelayReadAttemptResponse {
            attempt: state.attempt,
            response: std::mem::take(&mut state.current_response),
        });
    }
    state.attempt = attempt;
    state.phase = RelayReadPhase::Connecting;
}

fn record_read_acceptance(state: &mut RelayReadState, acceptance: EventAcceptance) {
    match acceptance {
        EventAcceptance::Accepted => state.current_response.accepted_events += 1,
        EventAcceptance::Invalid(_) => state.current_response.invalid_events += 1,
        EventAcceptance::Failed(reason) => {
            state
                .current_response
                .acceptance_failure
                .get_or_insert(RelayEventAcceptanceFailure::Failed { reason });
        }
        EventAcceptance::Indeterminate(reason) => {
            state
                .current_response
                .acceptance_failure
                .get_or_insert(RelayEventAcceptanceFailure::Indeterminate { reason });
        }
    }
}

fn process_initial_response(value: &Value<RelayReadState>, attempt: u64) {
    publish_read(value, |state| {
        let response = state.current_response.clone();
        let outcome = response
            .acceptance_failure
            .clone()
            .map(RelayInitialResponseOutcome::AcceptanceFailed)
            .unwrap_or(RelayInitialResponseOutcome::Succeeded);
        state.processed_initial_response = Some(RelayProcessedInitialResponse {
            attempt,
            response,
            outcome,
        });
    });
}
fn publish_send(value: &Value<RelaySendState>, change: impl FnOnce(&mut RelaySendState)) {
    let mut state = value.snapshot().as_ref().clone();
    change(&mut state);
    let _ = value.set(state);
}
fn finish_send(value: &Value<RelaySendState>, end: RelaySendEnd) {
    publish_send(value, |state| state.phase = RelaySendPhase::Ended(end));
}
fn interrupt_send(
    value: &Value<RelaySendState>,
    attempt: u64,
    stage: RelayOperationStage,
    reason: impl Into<String>,
) {
    let interruption = RelayInterruption {
        attempt,
        stage,
        reason: reason.into(),
    };
    publish_send(value, |state| {
        state.last_interruption = Some(interruption.clone());
        state.phase = RelaySendPhase::Interrupted(interruption);
    });
}

async fn prepare_authentication(
    runtime: Arc<Runtime>,
    relay: RelayUrl,
    attempt: u64,
    challenge: String,
    required_account: Option<PublicKey>,
) -> Result<Event, String> {
    let request = AuthenticationChallenge {
        relay: relay.clone(),
        text: challenge.clone(),
        attempt,
        required_account,
    };
    let AuthenticationDecision::Authenticate { account } = runtime.policy.decide(request).await
    else {
        return Err("authentication declined".into());
    };
    if required_account.is_some_and(|required| required != account) {
        return Err("chosen account is incompatible with this send".into());
    }
    let event = match &runtime.signer {
        AuthenticationSigningOwner::Injected(signer) => {
            signer
                .sign(account, relay.clone(), challenge.clone())
                .await?
        }
        AuthenticationSigningOwner::Accounts(accounts) => {
            let builder = EventBuilder::new(Kind::from(22242), "")
                .tag(Tag::parse(["relay", relay.as_str()]).map_err(|error| error.to_string())?)
                .tag(
                    Tag::parse(["challenge", challenge.as_str()])
                        .map_err(|error| error.to_string())?,
                );
            let signing = accounts.wait_and_sign(builder, account);
            let mut changes = signing.live();
            loop {
                match signing.snapshot().phase() {
                    SigningRequestPhase::Signed(event) => break event.clone(),
                    SigningRequestPhase::Failed(error) => return Err(error.to_string()),
                    SigningRequestPhase::Ended(end) => {
                        return Err(format!("authentication signing ended: {end:?}"));
                    }
                    SigningRequestPhase::WaitingForSigner | SigningRequestPhase::Signing => {
                        changes.changed().await.map_err(|_| {
                            "Accounts closed before authentication signing completed".to_string()
                        })?;
                    }
                }
            }
        }
    };
    if event.pubkey != account
        || event.kind != Kind::from(22242)
        || !event.verify_id()
        || !event.verify_signature()
        || !event
            .tags
            .iter()
            .any(|tag| tag.as_slice() == ["relay", relay.as_str()])
        || !event
            .tags
            .iter()
            .any(|tag| tag.as_slice() == ["challenge", challenge.as_str()])
    {
        return Err("authentication signer returned an invalid NIP-42 event".into());
    }
    Ok(event)
}

fn auth_required(message: &str) -> bool {
    message
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix == "auth-required")
}

async fn run_document(
    transport: Arc<dyn Transport>,
    operation: Arc<Control<RelayDocumentState>>,
    mut cancelled: watch::Receiver<bool>,
    mut refreshes: mpsc::UnboundedReceiver<()>,
    relay: RelayUrl,
) {
    loop {
        let requested = tokio::select! {
            _ = wait_cancel(&mut cancelled) => false,
            requested = refreshes.recv() => requested.is_some(),
        };
        if !requested {
            break;
        }
        let result = tokio::select! {
            _ = wait_cancel(&mut cancelled) => None,
            result = transport.document(relay.clone()) => Some(result),
        };
        let Some(result) = result else {
            break;
        };
        let state = match result {
            Ok(DocumentResult::Present(fields)) => {
                let self_key = fields
                    .get("self")
                    .and_then(JsonValue::as_str)
                    .and_then(|key| PublicKey::parse(key).ok());
                RelayDocumentState::Present(RelayDocument { fields, self_key })
            }
            Ok(DocumentResult::Missing) => RelayDocumentState::Missing,
            Err(error) => RelayDocumentState::Failed {
                reason: error.to_string(),
            },
        };
        let _ = operation.value.set(state);
    }
    operation.value.close();
}

struct OperationWrite {
    future: BoxFuture<Result<(), TransportError>>,
    // Completion settles only the rejection generation this write answered.
    // An original or older replay cannot erase a newer auth-required response.
    suspension: u64,
}

impl OperationWrite {
    fn new(
        connection: &ConnectionClaim,
        attempt: u64,
        frame: OutboundFrame,
        suspension: u64,
    ) -> Self {
        Self {
            future: connection.write(attempt, frame),
            suspension,
        }
    }
}

async fn run_read(
    runtime: Arc<Runtime>,
    group: Arc<ReadGroup>,
    mut cancelled: watch::Receiver<bool>,
    relay: RelayUrl,
    mut connection: ConnectionClaim,
) {
    enum ResponseItem {
        Event(Event, Option<connection::EventBuffer>),
        Eose,
    }

    let operation = &group.operation;
    let mut request: Option<OutboundFrame> = None;
    let mut ready = false;
    let mut submitted = false;
    let mut attempt = 0;
    let mut writing: Option<OperationWrite> = None;
    let mut pending: Option<BoxFuture<EventAcceptance>> = None;
    let mut queued = VecDeque::new();
    let mut authenticating = false;
    let mut authenticated = false;
    let mut suspension = 0;
    let mut resolved_suspension = 0;
    loop {
        tokio::select! {
            biased;
            _ = wait_cancel(&mut cancelled) => {
                group.retire();
                finish_read(&operation.value, cancelled_read_end(&runtime));
                break;
            }
            _ = connection::wait_overflow(&mut connection.overflowed) => {
                group.retire();
                finish_read(&operation.value, RelayReadEnd::Transport { reason: connection::OVERFLOW_REASON.into() });
                break;
            }
            _ = tokio::time::sleep_until(group.deadline), if request.is_none() => {
                let filters = group.seal();
                request = Some(OutboundFrame::Req {
                    subscription_id: format!("fava-{}", operation.value.snapshot().provider.get()),
                    filters: filters.to_vec(),
                });
                publish_read(&operation.value, |state| {
                    state.filters = Arc::clone(&filters);
                    state.provider_filters = filters;
                    state.phase = RelayReadPhase::Connecting;
                });
                if ready && group.submit() {
                    submitted = true;
                    writing = Some(OperationWrite::new(&connection, attempt, request.clone().expect("sealed REQ"), suspension));
                    publish_read(&operation.value, |state| state.phase = RelayReadPhase::Writing);
                }
            }
            (completed_suspension, result) = async {
                let write = writing.as_mut().expect("guarded REQ write");
                (write.suspension, write.future.as_mut().await)
            }, if writing.is_some() => {
                writing = None;
                // The connection owner publishes attributed failures and
                // alone decides whether another attempt is needed.
                if result.is_ok() {
                    resolved_suspension = completed_suspension;
                    if suspension != resolved_suspension {
                        if authenticated {
                            writing = Some(OperationWrite::new(&connection, attempt, request.clone().expect("submitted REQ"), suspension));
                            publish_read(&operation.value, |state| state.phase = RelayReadPhase::Writing);
                        } else {
                            publish_read(&operation.value, |state| state.phase = RelayReadPhase::Authenticating);
                        }
                    } else {
                        publish_read(&operation.value, |state| state.phase = RelayReadPhase::Receiving);
                    }
                }
            }
            acceptance = async { pending.as_mut().expect("guarded acceptance").await }, if pending.is_some() => {
                publish_read(&operation.value, |state| record_read_acceptance(state, acceptance));
                pending = None;
                while let Some(item) = queued.pop_front() {
                    match item {
                        ResponseItem::Event(event, buffer) => {
                            pending = Some(accept_buffered(&runtime, relay.clone(), event, buffer));
                            break;
                        }
                        ResponseItem::Eose => process_initial_response(&operation.value, attempt),
                    }
                }
            }
            notice = connection.incoming.recv() => match notice {
                Some(ConnectionNotice::Connecting(current)) => {
                    attempt = current;
                    ready = false;
                    publish_read(&operation.value, |state| {
                        begin_read_attempt(state, attempt);
                        if request.is_none() { state.phase = RelayReadPhase::Pending; }
                    });
                }
                Some(ConnectionNotice::Ready { attempt: current }) => {
                    if attempt != current {
                        attempt = current;
                        publish_read(&operation.value, |state| begin_read_attempt(state, attempt));
                    }
                    ready = true;
                    if let Some(request) = &request {
                        if group.submit() {
                            submitted = true;
                            writing = Some(OperationWrite::new(&connection, attempt, request.clone(), suspension));
                            publish_read(&operation.value, |state| state.phase = RelayReadPhase::Writing);
                        }
                    } else {
                        publish_read(&operation.value, |state| state.phase = RelayReadPhase::Pending);
                    }
                }
                Some(ConnectionNotice::Interrupted { attempt: current, stage, reason }) => {
                    let stage = if writing.is_some() { RelayOperationStage::Writing } else { stage };
                    drop(writing.take());
                    drop(pending.take());
                    queued.clear();
                    authenticating = false;
                    authenticated = false;
                    suspension = 0;
                    resolved_suspension = 0;
                    ready = false;
                    submitted = false;
                    interrupt_read(&operation.value, current, stage, reason);
                }
                Some(ConnectionNotice::AuthenticationPending) => {
                    authenticating = true;
                    authenticated = false;
                }
                Some(ConnectionNotice::Authenticated) => {
                    authenticating = false;
                    authenticated = true;
                    if suspension != resolved_suspension && writing.is_none() {
                        writing = Some(OperationWrite::new(&connection, attempt, request.clone().expect("submitted REQ"), suspension));
                        publish_read(&operation.value, |state| state.phase = RelayReadPhase::Writing);
                    }
                }
                Some(ConnectionNotice::AuthenticationFailed(reason)) => {
                    group.retire();
                    finish_read(&operation.value, RelayReadEnd::Authentication { reason });
                    break;
                }
                Some(ConnectionNotice::AuthenticationRefused(message)) => {
                    group.retire();
                    finish_read(&operation.value, RelayReadEnd::AuthenticationRefused { message });
                    break;
                }
                Some(ConnectionNotice::Frame { frame: InboundFrame::Event { event, .. }, buffer }) if submitted => {
                    if pending.is_some() || !queued.is_empty() { queued.push_back(ResponseItem::Event(event, buffer)); }
                    else { pending = Some(accept_buffered(&runtime, relay.clone(), event, buffer)); }
                }
                Some(ConnectionNotice::Frame { frame: InboundFrame::Eose { .. }, .. }) if submitted => {
                    if !operation.value.snapshot().current_response.eose_received {
                        publish_read(&operation.value, |state| state.current_response.eose_received = true);
                        if pending.is_some() || !queued.is_empty() { queued.push_back(ResponseItem::Eose); }
                        else { process_initial_response(&operation.value, attempt); }
                    }
                }
                Some(ConnectionNotice::Frame { frame: InboundFrame::Closed { message, .. }, .. }) if submitted => {
                    if auth_required(&message) && (authenticating || authenticated) {
                        suspension += 1;
                        publish_read(&operation.value, |state| state.phase = RelayReadPhase::Authenticating);
                        if authenticated && writing.is_none() {
                            writing = Some(OperationWrite::new(&connection, attempt, request.clone().expect("submitted REQ"), suspension));
                            publish_read(&operation.value, |state| state.phase = RelayReadPhase::Writing);
                        }
                    } else {
                        group.retire();
                        finish_read(&operation.value, RelayReadEnd::Closed { message });
                        break;
                    }
                }
                Some(ConnectionNotice::Frame { .. }) => {}
                None => {
                    group.retire();
                    finish_read(&operation.value, cancelled_read_end(&runtime));
                    break;
                }
            }
        }
    }
    // Drop attempt-bound futures before releasing the generic connection claim.
    drop(writing);
    drop(pending);
    drop(connection);
    operation.value.close();
}

fn accept_buffered(
    runtime: &Runtime,
    relay: RelayUrl,
    event: Event,
    buffer: Option<connection::EventBuffer>,
) -> BoxFuture<EventAcceptance> {
    let acceptance = match &runtime.events {
        EventAcceptanceOwner::Injected(events) => events.accept(relay, event),
        EventAcceptanceOwner::Direct(events) => {
            let admission = runtime.admission.lock().expect("relay admission poisoned");
            if runtime.shutdown.load(Ordering::Acquire) {
                drop(admission);
                Box::pin(async { EventAcceptance::Failed("relay owner shut down".into()) })
                    as BoxFuture<EventAcceptance>
            } else {
                let events = Arc::clone(events);
                let acceptance = runtime
                    .tasks
                    .spawn_blocking(move || events.accept(relay, event));
                drop(admission);
                Box::pin(async move {
                    acceptance.await.unwrap_or_else(|error| {
                        EventAcceptance::Failed(format!("Events acceptance task failed: {error}"))
                    })
                }) as BoxFuture<EventAcceptance>
            }
        }
    };
    Box::pin(async move {
        let result = acceptance.await;
        drop(buffer);
        result
    })
}

fn cancelled_read_end(runtime: &Runtime) -> RelayReadEnd {
    if runtime.shutdown.load(Ordering::Acquire) {
        RelayReadEnd::OwnerShutdown
    } else {
        RelayReadEnd::Released
    }
}

async fn run_send(
    runtime: Arc<Runtime>,
    operation: Arc<Control<RelaySendState>>,
    mut cancelled: watch::Receiver<bool>,
    _relay: RelayUrl,
    event: Event,
    mut connection: ConnectionClaim,
) {
    let frame = OutboundFrame::Event { event };
    let mut attempt = 0;
    let mut writing: Option<OperationWrite> = None;
    let mut written = false;
    let mut write_attempted = false;
    let mut reply_deadline = None;
    let mut authenticating = false;
    let mut authenticated = false;
    let mut suspension = 0;
    let mut resolved_suspension = 0;
    loop {
        tokio::select! {
            biased;
            _ = wait_cancel(&mut cancelled) => {
                finish_send(&operation.value, cancelled_send_end(&runtime));
                break;
            }
            _ = connection::wait_overflow(&mut connection.overflowed) => {
                finish_send(&operation.value, RelaySendEnd::Unconfirmed { reason: connection::OVERFLOW_REASON.into() });
                break;
            }
            _ = async { tokio::time::sleep_until(reply_deadline.expect("guarded deadline")).await }, if reply_deadline.is_some() => {
                finish_send(&operation.value, RelaySendEnd::Unconfirmed { reason: "relay reply deadline elapsed".into() });
                break;
            }
            (completed_suspension, result) = async {
                let write = writing.as_mut().expect("guarded EVENT write");
                (write.suspension, write.future.as_mut().await)
            }, if writing.is_some() => {
                writing = None;
                if result.is_ok() {
                    written = true;
                    resolved_suspension = completed_suspension;
                    reply_deadline.get_or_insert_with(|| tokio::time::Instant::now() + runtime.send_reply_timeout);
                    if suspension != resolved_suspension {
                        if authenticated {
                            writing = Some(OperationWrite::new(&connection, attempt, frame.clone(), suspension));
                            publish_send(&operation.value, |state| state.phase = RelaySendPhase::Writing);
                        } else {
                            publish_send(&operation.value, |state| state.phase = RelaySendPhase::Authenticating);
                        }
                    } else {
                        publish_send(&operation.value, |state| state.phase = RelaySendPhase::AwaitingReply);
                    }
                }
            }
            notice = connection.incoming.recv() => match notice {
                Some(ConnectionNotice::Connecting(current)) => {
                    attempt = current;
                    publish_send(&operation.value, |state| {
                        state.attempt = current;
                        state.phase = RelaySendPhase::Connecting;
                    });
                }
                Some(ConnectionNotice::Ready { attempt: current }) => {
                    attempt = current;
                    // Submission can already transmit bytes. Neither a failed
                    // completion nor loss before its notification proves zero
                    // delivery, so a later interruption never replays it.
                    write_attempted = true;
                    writing = Some(OperationWrite::new(&connection, attempt, frame.clone(), suspension));
                    publish_send(&operation.value, |state| {
                        state.attempt = current;
                        state.phase = RelaySendPhase::Writing;
                    });
                }
                Some(ConnectionNotice::Interrupted { attempt: current, stage, reason }) => {
                    let stage = if writing.is_some() { RelayOperationStage::Writing }
                        else if written && stage == RelayOperationStage::Receiving { RelayOperationStage::AwaitingReply }
                        else { stage };
                    drop(writing.take());
                    authenticating = false;
                    authenticated = false;
                    suspension = 0;
                    resolved_suspension = 0;
                    interrupt_send(&operation.value, current, stage, reason.clone());
                    if write_attempted {
                        finish_send(&operation.value, RelaySendEnd::Unconfirmed { reason });
                        break;
                    }
                }
                Some(ConnectionNotice::AuthenticationPending) => {
                    authenticating = true;
                    authenticated = false;
                }
                Some(ConnectionNotice::Authenticated) => {
                    authenticating = false;
                    authenticated = true;
                    if suspension != resolved_suspension && writing.is_none() {
                        writing = Some(OperationWrite::new(&connection, attempt, frame.clone(), suspension));
                        publish_send(&operation.value, |state| state.phase = RelaySendPhase::Writing);
                    }
                }
                Some(ConnectionNotice::AuthenticationFailed(reason)) => {
                    finish_send(&operation.value, RelaySendEnd::Authentication { reason });
                    break;
                }
                Some(ConnectionNotice::AuthenticationRefused(message)) => {
                    finish_send(&operation.value, RelaySendEnd::AuthenticationRefused { message });
                    break;
                }
                Some(ConnectionNotice::Frame { frame: InboundFrame::Ok { accepted, message, .. }, .. }) => {
                    if !accepted && message.as_deref().is_some_and(auth_required) && (authenticating || authenticated) {
                        suspension += 1;
                        publish_send(&operation.value, |state| state.phase = RelaySendPhase::Authenticating);
                        if authenticated && writing.is_none() {
                            writing = Some(OperationWrite::new(&connection, attempt, frame.clone(), suspension));
                            publish_send(&operation.value, |state| state.phase = RelaySendPhase::Writing);
                        }
                    } else {
                        publish_send(&operation.value, |state| state.phase = if accepted {
                            RelaySendPhase::Accepted { message }
                        } else { RelaySendPhase::Refused { message } });
                        break;
                    }
                }
                Some(ConnectionNotice::Frame { .. }) => {}
                None => {
                    finish_send(&operation.value, cancelled_send_end(&runtime));
                    break;
                }
            }
        }
    }
    drop(writing);
    drop(connection);
    operation.value.close();
}

fn cancelled_send_end(runtime: &Runtime) -> RelaySendEnd {
    if runtime.shutdown.load(Ordering::Acquire) {
        RelaySendEnd::OwnerShutdown
    } else {
        RelaySendEnd::Released
    }
}

/// Channel-backed implementation of the production transport contract.
pub mod channel_transport {
    use super::*;

    pub struct ConnectRequest {
        pub relay: RelayUrl,
        completion: oneshot::Sender<Result<TransportSession, TransportError>>,
    }
    impl ConnectRequest {
        /// Witnesses cancellation of the actual outstanding connect future.
        pub async fn cancelled(&mut self) {
            self.completion.closed().await;
        }

        pub fn succeed(self) -> ChannelConnection {
            let (writes, write_requests) = mpsc::channel(16);
            let (incoming, incoming_rx) = mpsc::channel(16);
            let (closed, close_rx) = oneshot::channel();
            let writer = Arc::new(ChannelWriter {
                writes,
                closed: Mutex::new(Some(closed)),
            });
            let _ = self.completion.send(Ok(TransportSession {
                writer,
                incoming: incoming_rx,
            }));
            ChannelConnection {
                writes: write_requests,
                incoming,
                closed: close_rx,
            }
        }
        pub fn fail(self, reason: impl Into<String>) {
            let _ = self.completion.send(Err(TransportError::new(reason)));
        }
    }

    pub struct WriteRequest {
        pub frame: OutboundFrame,
        completion: oneshot::Sender<Result<(), TransportError>>,
    }
    impl WriteRequest {
        /// Witnesses that no pending writer retains this completion anymore.
        pub async fn cancelled(&mut self) {
            self.completion.closed().await;
        }
        pub fn complete(self) {
            let _ = self.completion.send(Ok(()));
        }
        pub fn fail(self, reason: impl Into<String>) {
            let _ = self.completion.send(Err(TransportError::new(reason)));
        }
    }

    pub struct DocumentRequest {
        pub relay: RelayUrl,
        completion: oneshot::Sender<Result<DocumentResult, TransportError>>,
    }
    impl DocumentRequest {
        /// Witnesses cancellation of the pending document future.
        pub async fn cancelled(&mut self) {
            self.completion.closed().await;
        }
        pub fn complete(self, result: DocumentResult) {
            let _ = self.completion.send(Ok(result));
        }
        pub fn fail(self, reason: impl Into<String>) {
            let _ = self.completion.send(Err(TransportError::new(reason)));
        }
    }

    struct ChannelWriter {
        writes: mpsc::Sender<WriteRequest>,
        closed: Mutex<Option<oneshot::Sender<()>>>,
    }
    impl Drop for ChannelWriter {
        fn drop(&mut self) {
            if let Some(closed) = self
                .closed
                .get_mut()
                .expect("fixture close lock poisoned")
                .take()
            {
                let _ = closed.send(());
            }
        }
    }
    impl TransportWriter for ChannelWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let writes = self.writes.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                writes
                    .send(WriteRequest { frame, completion })
                    .await
                    .map_err(|_| TransportError::new("fixture connection closed"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("fixture dropped write completion"))?
            })
        }
        fn close(&self) -> BoxFuture<()> {
            let closed = self
                .closed
                .lock()
                .expect("fixture close lock poisoned")
                .take();
            Box::pin(async move {
                if let Some(closed) = closed {
                    let _ = closed.send(());
                }
            })
        }
    }

    pub struct ChannelConnection {
        pub writes: mpsc::Receiver<WriteRequest>,
        pub incoming: mpsc::Sender<Result<InboundFrame, TransportError>>,
        pub closed: oneshot::Receiver<()>,
    }

    pub struct ChannelTransport {
        connects: mpsc::Sender<ConnectRequest>,
        documents: mpsc::Sender<DocumentRequest>,
    }
    pub struct Control {
        pub connects: mpsc::Receiver<ConnectRequest>,
        pub documents: mpsc::Receiver<DocumentRequest>,
    }

    impl ChannelTransport {
        pub fn new() -> (Arc<Self>, Control) {
            let (connects, connect_rx) = mpsc::channel(16);
            let (documents, document_rx) = mpsc::channel(16);
            (
                Arc::new(Self {
                    connects,
                    documents,
                }),
                Control {
                    connects: connect_rx,
                    documents: document_rx,
                },
            )
        }
    }
    impl Transport for ChannelTransport {
        fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                connects
                    .send(ConnectRequest { relay, completion })
                    .await
                    .map_err(|_| TransportError::new("fixture controller closed"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("fixture dropped connect completion"))?
            })
        }
        fn document(&self, relay: RelayUrl) -> BoxFuture<Result<DocumentResult, TransportError>> {
            let documents = self.documents.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                documents
                    .send(DocumentRequest { relay, completion })
                    .await
                    .map_err(|_| TransportError::new("fixture controller closed"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("fixture dropped document completion"))?
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::convert::Infallible;
    use std::sync::Condvar;

    use super::*;
    use channel_transport::ChannelTransport;
    use fava_accounts::{Signer, SignerAvailability, SignerError};
    use fava_event_store_memory::MemoryEventStore;
    use fava_events::{EventStoreDecision, EventStoreTransactionError, EventsSnapshot};
    use nostr::event::SignEvent;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag, Timestamp, UnsignedEvent};

    struct Accept;
    impl EventAcceptor for Accept {
        fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
            Box::pin(async { EventAcceptance::Accepted })
        }
    }
    fn relay() -> RelayUrl {
        "wss://relay.example".parse().unwrap()
    }
    fn event() -> Event {
        EventBuilder::new(Kind::TextNote, "hello")
            .finalize(&Keys::generate())
            .unwrap()
    }

    struct AccountsSigner(Keys);

    impl Signer for AccountsSigner {
        fn public_key(&self) -> PublicKey {
            self.0.public_key()
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }

        fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
            self.0
                .sign_event(event)
                .map_err(|error| SignerError::new(error.to_string()))
        }
    }

    #[tokio::test]
    async fn direct_events_acceptance_records_the_relay_occurrence() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let events = Events::new(MemoryEventStore::new()).unwrap();
            let relays = Relays::with_events(transport, events.clone());
            let read = relays.read(relay(), [Filter::new()]);
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            connection.writes.recv().await.unwrap().complete();
            let received = event();
            connection
                .incoming
                .send(Ok(InboundFrame::Event {
                    subscription_id: format!("fava-{}", read.id().get()),
                    event: received.clone(),
                }))
                .await
                .unwrap();
            connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: format!("fava-{}", read.id().get()),
                }))
                .await
                .unwrap();
            let mut live = read.live();
            while read.snapshot().processed_initial_response.is_none() {
                live.changed().await.unwrap();
            }
            let record = events.current().unwrap().record(&received.id).unwrap();
            assert!(record.occurrences().contains(&relay()));
            assert_eq!(read.snapshot().current_response.accepted_events, 1);
            drop(live);
            drop(read);
            connection.closed.await.unwrap();
        })
        .await
        .expect("direct Events acceptance did not settle");
    }

    #[derive(Clone)]
    struct BlockingAcceptanceStore {
        inner: MemoryEventStore,
        entered: mpsc::UnboundedSender<()>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl EventStore for BlockingAcceptanceStore {
        type Error = Infallible;

        fn read(&self) -> Result<EventsSnapshot, Self::Error> {
            self.inner.read()
        }

        fn transact<T>(
            &self,
            decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
        ) -> Result<T, EventStoreTransactionError<Self::Error>> {
            let _ = self.entered.send(());
            let (released, wake) = &*self.release;
            let mut released = released.lock().expect("release lock poisoned");
            while !*released {
                released = wake.wait(released).expect("release wait poisoned");
            }
            self.inner.transact(decide)
        }
    }

    #[tokio::test]
    async fn shutdown_waits_for_direct_events_blocking_acceptance() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (entered, mut entries) = mpsc::unbounded_channel();
            let release = Arc::new((Mutex::new(false), Condvar::new()));
            let events = Events::new(BlockingAcceptanceStore {
                inner: MemoryEventStore::new(),
                entered,
                release: Arc::clone(&release),
            })
            .unwrap();
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::with_events(transport, events);
            let read = relays.read(relay(), [Filter::new()]);
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            connection.writes.recv().await.unwrap().complete();
            connection
                .incoming
                .send(Ok(InboundFrame::Event {
                    subscription_id: format!("fava-{}", read.id().get()),
                    event: event(),
                }))
                .await
                .unwrap();
            entries.recv().await.unwrap();

            let shutdown = relays.shutdown();
            tokio::pin!(shutdown);
            assert!(
                tokio::time::timeout(Duration::from_millis(20), shutdown.as_mut())
                    .await
                    .is_err(),
                "shutdown completed while Events acceptance was blocked"
            );
            let (released, wake) = &*release;
            *released.lock().expect("release lock poisoned") = true;
            wake.notify_all();
            shutdown.await;
            drop(read);
            connection.closed.await.unwrap();
        })
        .await
        .expect("direct Events acceptance or shutdown did not settle");
    }

    #[tokio::test]
    async fn accounts_owned_request_signs_relay_authentication() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let keys = Keys::generate();
            let accounts = Accounts::new();
            accounts
                .add_signer(Arc::new(AccountsSigner(keys.clone())))
                .unwrap();
            let (transport, mut fixture) = ChannelTransport::new();
            let events = Events::new(MemoryEventStore::new()).unwrap();
            let relays = Relays::with_events_and_authentication(
                transport,
                events,
                Arc::new(Allow(keys.public_key())),
                accounts,
            );
            let read = relays.read(relay(), [Filter::new()]);
            let subscription_id = format!("fava-{}", read.id().get());
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            connection.writes.recv().await.unwrap().complete();
            connection
                .incoming
                .send(Ok(InboundFrame::Auth {
                    challenge: "prove-account-ownership".into(),
                }))
                .await
                .unwrap();
            let auth = connection.writes.recv().await.unwrap();
            let OutboundFrame::Auth { event: signed } = &auth.frame else {
                panic!("Accounts signing did not produce AUTH")
            };
            assert_eq!(signed.pubkey, keys.public_key());
            assert_eq!(signed.kind, Kind::from(22242));
            assert!(
                signed
                    .tags
                    .iter()
                    .any(|tag| { tag.as_slice() == ["challenge", "prove-account-ownership"] })
            );
            let auth_id = signed.id;
            auth.complete();
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: auth_id,
                    accepted: true,
                    message: None,
                }))
                .await
                .unwrap();
            connection
                .incoming
                .send(Ok(InboundFrame::Eose { subscription_id }))
                .await
                .unwrap();
            let mut live = read.live();
            while read.snapshot().processed_initial_response.is_none() {
                live.changed().await.unwrap();
            }
            drop(live);
            drop(read);
            connection.closed.await.unwrap();
        })
        .await
        .expect("Accounts-owned relay authentication did not settle");
    }

    struct AcceptanceRequest {
        event: Event,
        completion: oneshot::Sender<EventAcceptance>,
    }
    struct ControlledAccept {
        requests: mpsc::Sender<AcceptanceRequest>,
    }
    impl EventAcceptor for ControlledAccept {
        fn accept(&self, _: RelayUrl, event: Event) -> BoxFuture<EventAcceptance> {
            let requests = self.requests.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                requests
                    .send(AcceptanceRequest { event, completion })
                    .await
                    .unwrap();
                result.await.unwrap()
            })
        }
    }

    struct Allow(PublicKey);
    impl AuthenticationPolicy for Allow {
        fn decide(&self, _: AuthenticationChallenge) -> AuthenticationDecisionFuture {
            let account = self.0;
            Box::pin(async move { AuthenticationDecision::Authenticate { account } })
        }
    }

    struct SigningRequest {
        relay: RelayUrl,
        challenge: String,
        completion: oneshot::Sender<Result<Event, String>>,
    }
    struct ControlledSigner {
        requests: mpsc::Sender<SigningRequest>,
    }
    impl AuthenticationSigner for ControlledSigner {
        fn sign(
            &self,
            _: PublicKey,
            relay: RelayUrl,
            challenge: String,
        ) -> BoxFuture<Result<Event, String>> {
            let requests = self.requests.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                requests
                    .send(SigningRequest {
                        relay,
                        challenge,
                        completion,
                    })
                    .await
                    .unwrap();
                result.await.unwrap()
            })
        }
    }

    fn auth_event(keys: &Keys, relay: &RelayUrl, challenge: &str) -> Event {
        keys.sign_event(UnsignedEvent::new(
            keys.public_key(),
            Timestamp::now(),
            Kind::from(22242),
            [
                Tag::parse(["relay", relay.as_str()]).unwrap(),
                Tag::parse(["challenge", challenge]).unwrap(),
            ],
            "",
        ))
        .unwrap()
    }

    async fn witness_incoming_drained(
        incoming: &mpsc::Sender<Result<InboundFrame, TransportError>>,
    ) {
        let permits = incoming
            .reserve_many(incoming.max_capacity())
            .await
            .unwrap();
        drop(permits);
    }

    #[test]
    fn frame_codecs_live_with_relay_vocabulary() {
        let frame = OutboundFrame::Req {
            subscription_id: "r1".into(),
            filters: vec![Filter::new()],
        };
        assert_eq!(encode(&frame).unwrap(), "[\"REQ\",\"r1\",{}]");
        assert_eq!(
            decode("[\"EOSE\",\"r1\"]").unwrap(),
            InboundFrame::Eose {
                subscription_id: "r1".into()
            }
        );
    }

    async fn await_read_receiving(read: &RelayRead) {
        let mut live = read.live();
        while read.snapshot().phase != RelayReadPhase::Receiving {
            live.changed().await.unwrap();
        }
    }

    async fn await_send_closed(send: &RelaySend) {
        let mut live = send.live();
        while !live.is_closed() {
            let _ = live.changed().await;
        }
    }

    #[tokio::test]
    async fn independent_reads_and_send_share_connection_with_independent_release() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let alice = relays.read(relay(), [Filter::new().kind(Kind::Metadata)]);
            // The first demand has already begun connecting, before another
            // operation exists or the transport can become ready.
            let connect = fixture.connects.recv().await.unwrap();
            let bob = relays.read(relay(), [Filter::new().kind(Kind::TextNote)]);
            let published = event();
            let send = relays.send(relay(), published.clone());
            let mut connection = connect.succeed();
            let mut requests = BTreeMap::new();
            for _ in 0..3 {
                let write = connection.writes.recv().await.unwrap();
                match &write.frame {
                    OutboundFrame::Req {
                        subscription_id,
                        filters,
                    } => {
                        requests.insert(subscription_id.clone(), filters.clone());
                    }
                    OutboundFrame::Event { event } => assert_eq!(event.id, published.id),
                    other => panic!("unexpected frame {other:?}"),
                }
                write.complete();
            }
            assert_eq!(requests.len(), 2);
            await_read_receiving(&alice).await;
            await_read_receiving(&bob).await;
            assert!(fixture.connects.try_recv().is_err());
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: published.id,
                    accepted: true,
                    message: None,
                }))
                .await
                .unwrap();
            await_send_closed(&send).await;
            assert!(matches!(
                send.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
            assert!(matches!(
                connection.closed.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            ));

            let alice_id = format!("fava-{}", alice.id().get());
            drop(alice);
            let close = connection.writes.recv().await.unwrap();
            assert_eq!(
                close.frame,
                OutboundFrame::Close {
                    subscription_id: alice_id
                }
            );
            close.complete();
            connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: format!("fava-{}", bob.id().get()),
                }))
                .await
                .unwrap();
            let mut bob_live = bob.live();
            while bob.snapshot().processed_initial_response.is_none() {
                bob_live.changed().await.unwrap();
            }
            assert!(matches!(
                connection.closed.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            ));
            drop(bob_live);
            drop(bob);
            connection.closed.await.unwrap();
            // Retaining a terminal send outcome does not retain connection work.
            assert!(matches!(
                send.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
        })
        .await
        .expect("shared connection release did not complete");
    }

    #[tokio::test]
    async fn released_send_observation_keeps_final_outcome_without_retaining_work() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let send = relays.send(relay(), event());
            let id = send.id();
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            let held_write = connection.writes.recv().await.unwrap();
            let mut observation = send.release();
            while !observation.is_closed() {
                let _ = observation.changed().await;
            }
            connection.closed.await.unwrap();
            held_write.complete();
            drop(relays);
            assert_eq!(observation.snapshot().id, id);
            assert_eq!(
                observation.snapshot().phase,
                RelaySendPhase::Ended(RelaySendEnd::Released)
            );
        })
        .await
        .expect("nonretaining final observation kept wire work alive");
    }

    #[tokio::test]
    async fn releasing_one_send_handle_preserves_other_claims_and_observes_their_terminal_fact() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let published = event();
            let first = relays.send(relay(), published.clone());
            let retained = first.clone();
            let mut observation = first.release();
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            connection.writes.recv().await.unwrap().complete();
            while retained.snapshot().phase != RelaySendPhase::AwaitingReply {
                observation.changed().await.unwrap();
            }
            assert!(matches!(
                connection.closed.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            ));
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: published.id,
                    accepted: true,
                    message: Some("saved".into()),
                }))
                .await
                .unwrap();
            while !observation.is_closed() {
                let _ = observation.changed().await;
            }
            assert_eq!(
                observation.snapshot().phase,
                RelaySendPhase::Accepted {
                    message: Some("saved".into())
                }
            );
            assert!(Arc::ptr_eq(&observation.snapshot(), &retained.snapshot()));
            connection.closed.await.unwrap();
            drop(retained);
            drop(relays);
            assert_eq!(observation.snapshot().event_id, published.id);
        })
        .await
        .expect("releasing one view changed another retained claim or lost its final outcome");
    }

    #[tokio::test]
    async fn final_demand_cancels_connect_and_late_success_cannot_revive_it() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let read = relays.read(relay(), [Filter::new()]);
            let mut stale = fixture.connects.recv().await.unwrap();
            drop(read);
            stale.cancelled().await;
            let mut obsolete = stale.succeed();
            obsolete.closed.await.unwrap();
            assert!(obsolete.writes.try_recv().is_err());

            let replacement = relays.read(relay(), [Filter::new()]);
            let mut current = fixture.connects.recv().await.unwrap().succeed();
            current.writes.recv().await.unwrap().complete();
            await_read_receiving(&replacement).await;
            assert_eq!(replacement.snapshot().attempt, 1);
            drop(replacement);
            current.closed.await.unwrap();
        })
        .await
        .expect("cancelled connect retained or revived work");
    }

    #[tokio::test(start_paused = true)]
    async fn final_demand_cancels_backoff_before_its_next_attempt() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let read = relays.read(relay(), [Filter::new()]);
        fixture.connects.recv().await.unwrap().fail("offline");
        let mut live = read.live();
        tokio::time::timeout(Duration::from_secs(2), async {
            while !matches!(read.snapshot().phase, RelayReadPhase::Interrupted(_)) {
                live.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        drop(live);
        drop(read);
        tokio::time::advance(Duration::from_secs(60)).await;
        let other: RelayUrl = "wss://backoff-witness.example".parse().unwrap();
        let probe = relays.read(other.clone(), [Filter::new()]);
        let mut request = tokio::time::timeout(Duration::from_secs(2), fixture.connects.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            request.relay, other,
            "retired relay backoff started another physical attempt"
        );
        assert!(fixture.connects.try_recv().is_err());
        drop(probe);
        tokio::time::timeout(Duration::from_secs(2), request.cancelled())
            .await
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn later_demand_joins_existing_backoff_without_restarting_its_deadline() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let start = tokio::time::Instant::now();
            let first = relays.read(relay(), [Filter::new().kind(Kind::Metadata)]);
            fixture.connects.recv().await.unwrap().fail("offline");
            let mut first_live = first.live();
            while !matches!(first.snapshot().phase, RelayReadPhase::Interrupted(_)) {
                first_live.changed().await.unwrap();
            }
            assert_eq!(tokio::time::Instant::now() - start, Duration::ZERO);

            tokio::time::advance(Duration::from_millis(50)).await;
            let second = relays.read(relay(), [Filter::new().kind(Kind::TextNote)]);
            let mut second_live = second.live();
            while !matches!(second.snapshot().phase, RelayReadPhase::Interrupted(_)) {
                second_live.changed().await.unwrap();
            }
            assert_eq!(
                second.snapshot().last_interruption,
                first.snapshot().last_interruption
            );
            assert!(fixture.connects.try_recv().is_err());
            tokio::time::advance(Duration::from_millis(149)).await;
            assert!(fixture.connects.try_recv().is_err());
            tokio::time::advance(Duration::from_millis(1)).await;
            let reconnect = fixture.connects.recv().await.unwrap();
            assert_eq!(
                tokio::time::Instant::now() - start,
                Duration::from_millis(200),
                "a later claim restarted or bypassed the original backoff"
            );
            let mut connection = reconnect.succeed();
            let mut requests = BTreeSet::new();
            for _ in 0..2 {
                let write = connection.writes.recv().await.unwrap();
                let OutboundFrame::Req {
                    subscription_id, ..
                } = &write.frame
                else {
                    panic!("expected the two retained reads, got {:?}", write.frame);
                };
                assert!(requests.insert(subscription_id.clone()));
                write.complete();
            }
            await_read_receiving(&first).await;
            await_read_receiving(&second).await;
            assert_eq!(first.snapshot().attempt, 2);
            assert_eq!(second.snapshot().attempt, 2);
            assert!(fixture.connects.try_recv().is_err());
            drop((first_live, second_live, first, second));
            connection.closed.await.unwrap();
        })
        .await
        .expect("retained claims did not share the original reconnect deadline");
    }

    #[tokio::test]
    async fn shared_connection_loss_keeps_read_demand_but_does_not_resend_completed_event() {
        tokio::time::timeout(Duration::from_secs(3), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let read = relays.read(relay(), [Filter::new()]);
            let send = relays.send(relay(), event());
            let mut first = fixture.connects.recv().await.unwrap().succeed();
            for _ in 0..2 {
                first.writes.recv().await.unwrap().complete();
            }
            let mut send_live = send.live();
            while send.snapshot().phase != RelaySendPhase::AwaitingReply {
                send_live.changed().await.unwrap();
            }
            first
                .incoming
                .send(Err(TransportError::new("shared socket lost")))
                .await
                .unwrap();
            first.closed.await.unwrap();
            await_send_closed(&send).await;
            assert!(matches!(
                send.snapshot().phase,
                RelaySendPhase::Ended(RelaySendEnd::Unconfirmed { .. })
            ));
            let mut second = fixture.connects.recv().await.unwrap().succeed();
            let write = second.writes.recv().await.unwrap();
            assert_eq!(
                write.frame,
                OutboundFrame::Req {
                    subscription_id: format!("fava-{}", read.id().get()),
                    filters: vec![Filter::new()],
                }
            );
            write.complete();
            await_read_receiving(&read).await;
            assert_eq!(read.snapshot().attempt, 2);
            assert!(second.writes.try_recv().is_err());
            drop(read);
            second.closed.await.unwrap();
        })
        .await
        .expect("shared loss retried a terminal send or abandoned a retained read");
    }

    #[tokio::test]
    async fn ambiguous_send_write_never_replays_in_either_failure_notification_order() {
        tokio::time::timeout(Duration::from_secs(3), async {
            for write_error_first in [true, false] {
                let (transport, mut fixture) = ChannelTransport::new();
                let relays = Relays::new(transport, Arc::new(Accept));
                let read = relays.read(relay(), [Filter::new()]);
                let send = relays.send(relay(), event());
                let mut first = fixture.connects.recv().await.unwrap().succeed();
                let mut held = None;
                for _ in 0..2 {
                    let write = first.writes.recv().await.unwrap();
                    if matches!(write.frame, OutboundFrame::Event { .. }) {
                        held = Some(write);
                    } else {
                        write.complete();
                    }
                }
                await_read_receiving(&read).await;
                let reason = if write_error_first {
                    "ambiguous write error"
                } else {
                    "loss before write completion"
                };
                if write_error_first {
                    held.take().unwrap().fail(reason);
                } else {
                    first
                        .incoming
                        .send(Err(TransportError::new(reason)))
                        .await
                        .unwrap();
                }
                await_send_closed(&send).await;
                assert_eq!(
                    send.snapshot().phase,
                    RelaySendPhase::Ended(RelaySendEnd::Unconfirmed {
                        reason: reason.into()
                    })
                );
                if let Some(late) = held {
                    late.fail("obsolete write result");
                }
                assert_eq!(
                    send.snapshot()
                        .last_interruption
                        .as_ref()
                        .map(|loss| loss.attempt),
                    Some(1)
                );
                let mut next = fixture.connects.recv().await.unwrap().succeed();
                let req = next.writes.recv().await.unwrap();
                assert!(
                    matches!(req.frame, OutboundFrame::Req { .. }),
                    "ambiguous EVENT was retried"
                );
                req.complete();
                await_read_receiving(&read).await;
                assert!(next.writes.try_recv().is_err());
                assert_eq!(
                    send.snapshot().phase,
                    RelaySendPhase::Ended(RelaySendEnd::Unconfirmed {
                        reason: reason.into()
                    })
                );
                drop(read);
                next.closed.await.unwrap();
            }
        })
        .await
        .expect("write notification order changed delivery policy");
    }

    #[tokio::test]
    async fn repeated_and_concurrent_same_event_sends_use_ordinary_dispatch() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let read = relays.read(relay(), [Filter::new()]);
            let published = event();
            let first = relays.send(relay(), published.clone());
            let simultaneous = relays.send(relay(), published.clone());
            let mut shared = fixture.connects.recv().await.unwrap().succeed();
            for _ in 0..3 {
                shared.writes.recv().await.unwrap().complete();
            }
            assert!(fixture.connects.try_recv().is_err());
            let ok = InboundFrame::Ok {
                event_id: published.id,
                accepted: true,
                message: None,
            };
            shared.incoming.send(Ok(ok.clone())).await.unwrap();
            await_send_closed(&first).await;
            await_send_closed(&simultaneous).await;
            assert!(matches!(
                first.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
            assert!(matches!(
                simultaneous.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));

            let later = relays.send(relay(), published.clone());
            let write = shared.writes.recv().await.unwrap();
            assert_eq!(write.frame, OutboundFrame::Event { event: published });
            write.complete();
            assert!(fixture.connects.try_recv().is_err());
            shared.incoming.send(Ok(ok)).await.unwrap();
            await_send_closed(&later).await;
            assert!(matches!(
                later.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
            drop(read);
            shared.closed.await.unwrap();
        })
        .await
        .expect("ordinary same-event dispatch stalled or isolated a send");
    }

    #[tokio::test]
    async fn released_started_req_settles_before_close_while_neighbor_remains_live() {
        tokio::time::timeout(Duration::from_secs(3), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let neighbor = relays.read(relay(), [Filter::new().kind(Kind::Metadata)]);
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            connection.writes.recv().await.unwrap().complete();
            await_read_receiving(&neighbor).await;
            let released = relays.read(relay(), [Filter::new().kind(Kind::TextNote)]);
            let released_id = format!("fava-{}", released.id().get());
            let held_req = connection.writes.recv().await.unwrap();
            assert!(matches!(&held_req.frame, OutboundFrame::Req { subscription_id, .. } if subscription_id == &released_id));
            drop(released);
            // The connection owner processes this later response while the
            // old write is still held; release must neither close the socket
            // nor allow CLOSE to race ahead of that write's completion.
            connection.incoming.send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", neighbor.id().get()),
            })).await.unwrap();
            let mut live = neighbor.live();
            while neighbor.snapshot().processed_initial_response.is_none() { live.changed().await.unwrap(); }
            assert!(connection.writes.try_recv().is_err(), "CLOSE overtook an unsettled REQ write");
            assert!(matches!(connection.closed.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
            held_req.complete();
            let close = connection.writes.recv().await.unwrap();
            assert_eq!(close.frame, OutboundFrame::Close { subscription_id: released_id });
            close.complete();
            // A new independent operation is an acknowledged wire barrier.
            let barrier = relays.read(relay(), [Filter::new().kind(Kind::ContactList)]);
            let req = connection.writes.recv().await.unwrap();
            assert!(matches!(&req.frame, OutboundFrame::Req { subscription_id, .. } if subscription_id == &format!("fava-{}", barrier.id().get())));
            req.complete();
            await_read_receiving(&barrier).await;
            assert!(connection.writes.try_recv().is_err(), "released REQ resumed after CLOSE");
            drop(barrier);
            drop(live);
            drop(neighbor);
            connection.closed.await.unwrap();
        }).await.expect("released REQ or its cleanup broke shared connection ordering");
    }

    #[tokio::test]
    async fn send_admission_has_no_historical_event_id_capacity() {
        tokio::time::timeout(Duration::from_secs(4), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let read = relays.read(relay(), [Filter::new()]);
            let mut shared = fixture.connects.recv().await.unwrap().succeed();
            shared.writes.recv().await.unwrap().complete();
            for _ in 0..65 {
                let published = event();
                let send = relays.send(relay(), published.clone());
                let write = shared.writes.recv().await.unwrap();
                assert_eq!(
                    write.frame,
                    OutboundFrame::Event {
                        event: published.clone()
                    }
                );
                write.complete();
                shared
                    .incoming
                    .send(Ok(InboundFrame::Ok {
                        event_id: published.id,
                        accepted: true,
                        message: None,
                    }))
                    .await
                    .unwrap();
                await_send_closed(&send).await;
            }
            assert!(fixture.connects.try_recv().is_err());
            let beyond_old_capacity = relays.send(relay(), event());
            let event_write = shared.writes.recv().await.unwrap();
            assert!(matches!(event_write.frame, OutboundFrame::Event { .. }));
            event_write.complete();
            assert!(fixture.connects.try_recv().is_err());
            // Read demand remains compatible after more sends than the removed
            // historical admission limit.
            let later_read = relays.read(relay(), [Filter::new().kind(Kind::Metadata)]);
            let req = shared.writes.recv().await.unwrap();
            assert!(matches!(req.frame, OutboundFrame::Req { .. }));
            req.complete();
            await_read_receiving(&later_read).await;
            assert!(matches!(
                shared.closed.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            ));
            drop(beyond_old_capacity);
            drop(later_read);
            drop(read);
            shared.closed.await.unwrap();
        })
        .await
        .expect("historical event count limited admission or disrupted retained work");
    }

    #[tokio::test]
    async fn arbitrary_authentication_policies_use_isolated_connection_owners() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::with_authentication(
                transport,
                Arc::new(Accept),
                Arc::new(Decline),
                Arc::new(NoSigner),
            );
            let first = relays.read(relay(), [Filter::new()]);
            let second = relays.read(relay(), [Filter::new()]);
            let send = relays.send(relay(), event());
            let mut connections = Vec::new();
            for _ in 0..3 {
                let mut connection = fixture.connects.recv().await.unwrap().succeed();
                connection.writes.recv().await.unwrap().complete();
                connections.push(connection);
            }
            relays.shutdown().await;
            for connection in connections {
                connection.closed.await.unwrap();
            }
            let mut live = first.live();
            while !live.is_closed() {
                let _ = live.changed().await;
            }
            assert_eq!(
                first.snapshot().phase,
                RelayReadPhase::Ended(RelayReadEnd::OwnerShutdown)
            );
            drop(second);
            drop(send);
        })
        .await
        .expect("custom policy gained implicit sharing");
    }

    #[tokio::test]
    async fn pooled_default_auth_decline_ends_live_claims_without_replaying_accepted_send() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(Accept));
            let first = relays.read(relay(), [Filter::new().kind(Kind::Metadata)]);
            let second = relays.read(relay(), [Filter::new().kind(Kind::TextNote)]);
            let accepted_event = event();
            let accepted = relays.send(relay(), accepted_event.clone());
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            let mut requests = BTreeSet::new();
            let mut events = 0;
            for _ in 0..3 {
                let write = connection.writes.recv().await.unwrap();
                match &write.frame {
                    OutboundFrame::Req {
                        subscription_id, ..
                    } => {
                        assert!(requests.insert(subscription_id.clone()));
                    }
                    OutboundFrame::Event { event } => {
                        assert_eq!(event.id, accepted_event.id);
                        events += 1;
                    }
                    other => panic!("unexpected initial frame: {other:?}"),
                }
                write.complete();
            }
            assert_eq!(requests.len(), 2);
            assert_eq!(events, 1);
            await_read_receiving(&first).await;
            await_read_receiving(&second).await;
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: accepted_event.id,
                    accepted: true,
                    message: Some("saved before challenge".into()),
                }))
                .await
                .unwrap();
            await_send_closed(&accepted).await;
            let accepted_level = accepted.snapshot();
            assert_eq!(
                accepted_level.phase,
                RelaySendPhase::Accepted {
                    message: Some("saved before challenge".into()),
                }
            );

            let pending_event = event();
            let pending = relays.send(relay(), pending_event.clone());
            let mut held_event = connection.writes.recv().await.unwrap();
            assert_eq!(
                held_event.frame,
                OutboundFrame::Event {
                    event: pending_event
                }
            );
            assert!(
                fixture.connects.try_recv().is_err(),
                "compatible live operations were isolated"
            );
            connection
                .incoming
                .send(Ok(InboundFrame::Auth {
                    challenge: "default policy remains non-authenticating".into(),
                }))
                .await
                .unwrap();
            let mut first_live = first.live();
            let mut second_live = second.live();
            while !first_live.is_closed() {
                let _ = first_live.changed().await;
            }
            while !second_live.is_closed() {
                let _ = second_live.changed().await;
            }
            await_send_closed(&pending).await;
            assert_eq!(
                first.snapshot().phase,
                RelayReadPhase::Ended(RelayReadEnd::Authentication {
                    reason: "authentication declined".into(),
                })
            );
            assert_eq!(second.snapshot().phase, first.snapshot().phase);
            assert_eq!(
                pending.snapshot().phase,
                RelaySendPhase::Ended(RelaySendEnd::Authentication {
                    reason: "authentication declined".into(),
                })
            );
            held_event.cancelled().await;
            // A late write completion cannot revive an ended send or change
            // the already accepted, independently retained delivery episode.
            held_event.complete();
            connection.closed.await.unwrap();
            relays.shutdown().await;
            assert!(Arc::ptr_eq(&accepted.snapshot(), &accepted_level));
            assert!(
                connection.writes.try_recv().is_err(),
                "decline emitted AUTH or replayed operation work"
            );
            assert!(
                fixture.connects.try_recv().is_err(),
                "decline reconnected terminal operations"
            );
        })
        .await
        .expect("shared default authentication decline did not settle all claims");
    }

    #[tokio::test]
    async fn blocked_acceptance_overflow_releases_only_that_operation() {
        tokio::time::timeout(Duration::from_secs(3), async {
            let (requests, mut acceptances) = mpsc::channel(4);
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
            let blocked = relays.read(relay(), [Filter::new()]);
            let healthy = relays.read(relay(), [Filter::new().kind(Kind::Metadata)]);
            let published = event();
            let send = relays.send(relay(), published.clone());
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            for _ in 0..3 {
                connection.writes.recv().await.unwrap().complete();
            }
            await_read_receiving(&blocked).await;
            await_read_receiving(&healthy).await;
            let incoming = InboundFrame::Event {
                subscription_id: format!("fava-{}", blocked.id().get()),
                event: event(),
            };
            connection
                .incoming
                .send(Ok(incoming.clone()))
                .await
                .unwrap();
            let acceptance = acceptances.recv().await.unwrap();
            for _ in 0..connection::OPERATION_EVENT_CAPACITY {
                connection
                    .incoming
                    .send(Ok(incoming.clone()))
                    .await
                    .unwrap();
            }
            let mut blocked_live = blocked.live();
            while !blocked_live.is_closed() {
                let _ = blocked_live.changed().await;
            }
            assert_eq!(
                blocked.snapshot().phase,
                RelayReadPhase::Ended(RelayReadEnd::Transport {
                    reason: connection::OVERFLOW_REASON.into(),
                })
            );
            assert!(
                acceptance
                    .completion
                    .send(EventAcceptance::Accepted)
                    .is_err()
            );
            let close = connection.writes.recv().await.unwrap();
            assert_eq!(
                close.frame,
                OutboundFrame::Close {
                    subscription_id: format!("fava-{}", blocked.id().get())
                }
            );
            close.complete();
            connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: format!("fava-{}", healthy.id().get()),
                }))
                .await
                .unwrap();
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: published.id,
                    accepted: true,
                    message: None,
                }))
                .await
                .unwrap();
            await_send_closed(&send).await;
            let mut healthy_live = healthy.live();
            while healthy.snapshot().processed_initial_response.is_none() {
                healthy_live.changed().await.unwrap();
            }
            assert!(matches!(
                send.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
            assert!(fixture.connects.try_recv().is_err());
            assert!(matches!(
                connection.closed.try_recv(),
                Err(oneshot::error::TryRecvError::Empty)
            ));
            drop(healthy_live);
            drop(healthy);
            connection.closed.await.unwrap();
        })
        .await
        .expect("overflow stalled unrelated connection work");
    }

    #[tokio::test]
    async fn connection_event_budget_spans_operation_inboxes_and_pending_acceptance() {
        tokio::time::timeout(Duration::from_secs(4), async {
            let (requests, mut acceptances) = mpsc::channel(16);
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
            let count =
                connection::CONNECTION_EVENT_CAPACITY / connection::OPERATION_EVENT_CAPACITY;
            let reads = (0..count)
                .map(|index| {
                    relays.read(
                        relay(),
                        [Filter::new().kind(Kind::from(100 + index as u16))],
                    )
                })
                .collect::<Vec<_>>();
            let overflow = relays.read(relay(), [Filter::new().kind(Kind::from(200))]);
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            for _ in 0..=count {
                connection.writes.recv().await.unwrap().complete();
            }
            let mut held = Vec::new();
            for read in &reads {
                await_read_receiving(read).await;
                let frame = InboundFrame::Event {
                    subscription_id: format!("fava-{}", read.id().get()),
                    event: event(),
                };
                connection.incoming.send(Ok(frame.clone())).await.unwrap();
                held.push(acceptances.recv().await.unwrap());
                for _ in 1..connection::OPERATION_EVENT_CAPACITY {
                    connection.incoming.send(Ok(frame.clone())).await.unwrap();
                }
            }
            connection
                .incoming
                .send(Ok(InboundFrame::Event {
                    subscription_id: format!("fava-{}", overflow.id().get()),
                    event: event(),
                }))
                .await
                .unwrap();
            let mut overflow_live = overflow.live();
            while !overflow_live.is_closed() {
                let _ = overflow_live.changed().await;
            }
            assert_eq!(
                overflow.snapshot().phase,
                RelayReadPhase::Ended(RelayReadEnd::Transport {
                    reason: connection::OVERFLOW_REASON.into(),
                })
            );
            for read in &reads {
                assert_eq!(read.snapshot().phase, RelayReadPhase::Receiving);
            }
            let close = connection.writes.recv().await.unwrap();
            assert!(matches!(close.frame, OutboundFrame::Close { .. }));
            close.complete();
            let control = relays.read(relay(), [Filter::new().kind(Kind::Metadata)]);
            connection.writes.recv().await.unwrap().complete();
            connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: format!("fava-{}", control.id().get()),
                }))
                .await
                .unwrap();
            let mut control_live = control.live();
            while control.snapshot().processed_initial_response.is_none() {
                control_live.changed().await.unwrap();
            }
            assert!(fixture.connects.try_recv().is_err());
            drop(control_live);
            drop(control);
            drop(reads);
            connection.closed.await.unwrap();
            drop(held);
        })
        .await
        .expect("aggregate event budget did not bound or isolate overflow");
    }

    #[tokio::test]
    async fn views_share_one_operation_and_queueing_is_not_write_completion() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let read = relays.read(relay(), [Filter::new()]);
        let same = read.clone();
        let live = read.live();
        assert_eq!(read.id(), same.id());
        assert_eq!(read.id(), live.snapshot().id);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let write = connection.writes.recv().await.unwrap();
        assert_eq!(read.snapshot().phase, RelayReadPhase::Writing);
        assert!(fixture.connects.try_recv().is_err());
        write.complete();
        tokio::task::yield_now().await;
        assert_eq!(read.snapshot().phase, RelayReadPhase::Receiving);
        assert_eq!(read.snapshot().processed_initial_response, None);
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", read.id().get()),
            }))
            .await
            .unwrap();
        let mut changes = read.live();
        changes.changed().await.unwrap();
        assert_eq!(read.snapshot().phase, RelayReadPhase::Receiving);
        assert_eq!(
            read.snapshot().processed_initial_response,
            Some(RelayProcessedInitialResponse {
                attempt: 1,
                response: RelayReadResponse {
                    eose_received: true,
                    ..RelayReadResponse::default()
                },
                outcome: RelayInitialResponseOutcome::Succeeded,
            })
        );
    }

    #[tokio::test]
    async fn send_loss_after_completed_write_is_unconfirmed() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let send = relays.send(relay(), event());
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Err(TransportError::new("socket lost")))
            .await
            .unwrap();
        let mut live = send.live();
        while !live.is_closed() {
            let _ = live.changed().await;
        }
        assert!(matches!(
            send.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::Unconfirmed { .. })
        ));
        assert!(fixture.connects.try_recv().is_err());
    }

    #[tokio::test]
    async fn document_outcomes_are_public_and_distinct() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let document = relays.document(relay());
        fixture
            .documents
            .recv()
            .await
            .unwrap()
            .complete(DocumentResult::Missing);
        let mut live = document.live();
        while document.snapshot().as_ref() == &RelayDocumentState::Loading {
            live.changed().await.unwrap();
        }
        assert_eq!(document.snapshot().as_ref(), &RelayDocumentState::Missing);

        let keys = Keys::generate();
        document.refresh();
        fixture
            .documents
            .recv()
            .await
            .unwrap()
            .complete(DocumentResult::Present(json!({
                "self": keys.public_key().to_hex(),
                "name": "fixture",
            })));
        live.changed().await.unwrap();
        assert!(
            matches!(document.snapshot().as_ref(), RelayDocumentState::Present(result)
            if result.self_key == Some(keys.public_key()))
        );

        document.refresh();
        fixture
            .documents
            .recv()
            .await
            .unwrap()
            .fail("document unavailable");
        live.changed().await.unwrap();
        assert!(
            matches!(document.snapshot().as_ref(), RelayDocumentState::Failed { reason }
            if reason == "document unavailable")
        );

        relays.shutdown().await;
        while !live.is_closed() {
            let _ = live.changed().await;
        }
    }

    #[tokio::test]
    async fn shutdown_closes_work_but_leaves_final_snapshot() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let read = relays.read(relay(), [Filter::new()]);
        let connection = fixture.connects.recv().await.unwrap().succeed();
        relays.shutdown().await;
        connection.closed.await.unwrap();
        let mut live = read.live();
        while !live.is_closed() {
            let _ = live.changed().await;
        }
        assert_eq!(
            read.snapshot().phase,
            RelayReadPhase::Ended(RelayReadEnd::OwnerShutdown)
        );
    }

    #[tokio::test]
    async fn dropping_last_relays_owner_closes_retained_read_and_send() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let read_relay: RelayUrl = "wss://read.example".parse().unwrap();
        let send_relay: RelayUrl = "wss://send.example".parse().unwrap();
        let read = relays.read(read_relay.clone(), [Filter::new()]);
        let send = relays.send(send_relay.clone(), event());
        let mut read_connection = None;
        let mut send_connection = None;
        for _ in 0..2 {
            let request = fixture.connects.recv().await.unwrap();
            let relay = request.relay.clone();
            let connection = request.succeed();
            if relay == read_relay {
                read_connection = Some(connection);
            } else if relay == send_relay {
                send_connection = Some(connection);
            } else {
                panic!("unexpected relay {relay}");
            }
        }
        let read_connection = read_connection.unwrap();
        let send_connection = send_connection.unwrap();

        drop(relays);
        read_connection.closed.await.unwrap();
        send_connection.closed.await.unwrap();

        let mut read_live = read.live();
        while !read_live.is_closed() {
            let _ = read_live.changed().await;
        }
        let mut send_live = send.live();
        while !send_live.is_closed() {
            let _ = send_live.changed().await;
        }
        assert_eq!(
            read.snapshot().phase,
            RelayReadPhase::Ended(RelayReadEnd::OwnerShutdown)
        );
        assert_eq!(
            send.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::OwnerShutdown)
        );
    }

    #[tokio::test]
    async fn eose_is_visible_while_acceptance_waits_and_other_connection_progresses() {
        let (requests, mut acceptances) = mpsc::channel(8);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
        let first = relays.read(relay(), [Filter::new()]);
        let second_relay: RelayUrl = "wss://second.example".parse().unwrap();
        let second = relays.read(second_relay, [Filter::new()]);
        let mut first_connection = fixture.connects.recv().await.unwrap().succeed();
        let mut second_connection = fixture.connects.recv().await.unwrap().succeed();
        first_connection.writes.recv().await.unwrap().complete();
        second_connection.writes.recv().await.unwrap().complete();
        let accepted_event = event();
        first_connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: format!("fava-{}", first.id().get()),
                event: accepted_event.clone(),
            }))
            .await
            .unwrap();
        let acceptance = acceptances.recv().await.unwrap();
        assert_eq!(acceptance.event.id, accepted_event.id);
        first_connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", first.id().get()),
            }))
            .await
            .unwrap();
        second_connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", second.id().get()),
            }))
            .await
            .unwrap();
        tokio::task::yield_now().await;
        assert!(first.snapshot().current_response.eose_received);
        assert_eq!(first.snapshot().phase, RelayReadPhase::Receiving);
        assert_eq!(first.snapshot().processed_initial_response, None);
        assert_eq!(second.snapshot().phase, RelayReadPhase::Receiving);
        assert_eq!(
            second
                .snapshot()
                .processed_initial_response
                .as_ref()
                .map(|response| &response.outcome),
            Some(&RelayInitialResponseOutcome::Succeeded)
        );
        acceptance
            .completion
            .send(EventAcceptance::Accepted)
            .unwrap();
        let mut changes = first.live();
        while first.snapshot().processed_initial_response.is_none() {
            changes.changed().await.unwrap();
        }
        assert_eq!(first.snapshot().current_response.accepted_events, 1);
        assert_eq!(
            first
                .snapshot()
                .processed_initial_response
                .as_ref()
                .map(|response| &response.outcome),
            Some(&RelayInitialResponseOutcome::Succeeded)
        );
    }

    #[tokio::test]
    async fn reconnect_preserves_eose_with_unprocessed_acceptance_as_an_exact_prior_attempt() {
        let (requests, mut acceptances) = mpsc::channel(2);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
        let read = relays.read(relay(), [Filter::new()]);
        let subscription_id = format!("fava-{}", read.id().get());
        let mut first = fixture.connects.recv().await.unwrap().succeed();
        first.writes.recv().await.unwrap().complete();
        first
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event: event(),
            }))
            .await
            .unwrap();
        let pending = acceptances.recv().await.unwrap();
        first
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
        tokio::task::yield_now().await;
        assert!(read.snapshot().current_response.eose_received);
        assert_eq!(read.snapshot().processed_initial_response, None);

        first
            .incoming
            .send(Err(TransportError::new("interrupted before acceptance")))
            .await
            .unwrap();
        let mut second = tokio::time::timeout(Duration::from_secs(1), fixture.connects.recv())
            .await
            .unwrap()
            .unwrap()
            .succeed();
        second.writes.recv().await.unwrap().complete();
        tokio::task::yield_now().await;

        let late = read.snapshot();
        assert_eq!(late.attempt, 2);
        assert_eq!(late.phase, RelayReadPhase::Receiving);
        assert_eq!(late.processed_initial_response, None);
        assert_eq!(
            late.previous_attempt,
            Some(RelayReadAttemptResponse {
                attempt: 1,
                response: RelayReadResponse {
                    eose_received: true,
                    ..RelayReadResponse::default()
                },
            })
        );
        assert!(
            pending.completion.send(EventAcceptance::Accepted).is_err(),
            "interrupted attempt still awaited acceptance"
        );
    }

    #[tokio::test]
    async fn ordered_eose_boundary_does_not_wait_for_or_absorb_later_live_acceptance() {
        let (requests, mut acceptances) = mpsc::channel(3);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
        let read = relays.read(relay(), [Filter::new()]);
        let subscription_id = format!("fava-{}", read.id().get());
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event: event(),
            }))
            .await
            .unwrap();
        let preceding = acceptances.recv().await.unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id,
                event: event(),
            }))
            .await
            .unwrap();
        preceding
            .completion
            .send(EventAcceptance::Accepted)
            .unwrap();
        let later = acceptances.recv().await.unwrap();

        let settled_before_later_acceptance = read.snapshot();
        assert_eq!(
            settled_before_later_acceptance.phase,
            RelayReadPhase::Receiving
        );
        assert_eq!(
            settled_before_later_acceptance.processed_initial_response,
            Some(RelayProcessedInitialResponse {
                attempt: 1,
                response: RelayReadResponse {
                    eose_received: true,
                    accepted_events: 1,
                    ..RelayReadResponse::default()
                },
                outcome: RelayInitialResponseOutcome::Succeeded,
            })
        );
        later
            .completion
            .send(EventAcceptance::Failed("live store failure".into()))
            .unwrap();
        tokio::task::yield_now().await;

        let after_later_failure = read.snapshot();
        assert_eq!(
            after_later_failure.processed_initial_response,
            settled_before_later_acceptance.processed_initial_response
        );
        assert_eq!(
            after_later_failure.current_response.acceptance_failure,
            Some(RelayEventAcceptanceFailure::Failed {
                reason: "live store failure".into()
            })
        );
    }

    #[tokio::test]
    async fn invalid_and_failed_acceptance_remain_distinct_after_eose() {
        let (requests, mut acceptances) = mpsc::channel(8);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
        let invalid = relays.read(relay(), [Filter::new()]);
        let failed_relay: RelayUrl = "wss://failed.example".parse().unwrap();
        let failed = relays.read(failed_relay, [Filter::new()]);
        let mut invalid_connection = fixture.connects.recv().await.unwrap().succeed();
        let mut failed_connection = fixture.connects.recv().await.unwrap().succeed();
        invalid_connection.writes.recv().await.unwrap().complete();
        failed_connection.writes.recv().await.unwrap().complete();
        invalid_connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: format!("fava-{}", invalid.id().get()),
                event: event(),
            }))
            .await
            .unwrap();
        let invalid_acceptance = acceptances.recv().await.unwrap();
        invalid_connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", invalid.id().get()),
            }))
            .await
            .unwrap();
        invalid_acceptance
            .completion
            .send(EventAcceptance::Invalid("bad signature".into()))
            .unwrap();
        failed_connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: format!("fava-{}", failed.id().get()),
                event: event(),
            }))
            .await
            .unwrap();
        let failed_acceptance = acceptances.recv().await.unwrap();
        failed_connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", failed.id().get()),
            }))
            .await
            .unwrap();
        failed_acceptance
            .completion
            .send(EventAcceptance::Failed("store offline".into()))
            .unwrap();
        tokio::task::yield_now().await;
        assert_eq!(invalid.snapshot().current_response.invalid_events, 1);
        assert_eq!(invalid.snapshot().phase, RelayReadPhase::Receiving);
        assert_eq!(
            invalid
                .snapshot()
                .processed_initial_response
                .as_ref()
                .map(|response| &response.outcome),
            Some(&RelayInitialResponseOutcome::Succeeded)
        );
        assert!(failed.snapshot().current_response.eose_received);
        assert_eq!(failed.snapshot().phase, RelayReadPhase::Receiving);
        assert_eq!(
            failed.snapshot().current_response.acceptance_failure,
            Some(RelayEventAcceptanceFailure::Failed {
                reason: "store offline".into()
            })
        );
        assert_eq!(
            failed
                .snapshot()
                .processed_initial_response
                .as_ref()
                .map(|response| &response.outcome),
            Some(&RelayInitialResponseOutcome::AcceptanceFailed(
                RelayEventAcceptanceFailure::Failed {
                    reason: "store offline".into()
                }
            ))
        );
    }

    #[tokio::test]
    async fn indeterminate_acceptance_remains_typed_after_eose() {
        let (requests, mut acceptances) = mpsc::channel(1);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
        let read = relays.read(relay(), [Filter::new()]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: format!("fava-{}", read.id().get()),
                event: event(),
            }))
            .await
            .unwrap();
        let acceptance = acceptances.recv().await.unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", read.id().get()),
            }))
            .await
            .unwrap();
        acceptance
            .completion
            .send(EventAcceptance::Indeterminate(
                "commit acknowledgement lost".into(),
            ))
            .unwrap();
        tokio::task::yield_now().await;
        assert_eq!(
            read.snapshot().current_response.acceptance_failure,
            Some(RelayEventAcceptanceFailure::Indeterminate {
                reason: "commit acknowledgement lost".into()
            })
        );
        assert_eq!(read.snapshot().phase, RelayReadPhase::Receiving);
        assert_eq!(
            read.snapshot()
                .processed_initial_response
                .as_ref()
                .map(|response| &response.outcome),
            Some(&RelayInitialResponseOutcome::AcceptanceFailed(
                RelayEventAcceptanceFailure::Indeterminate {
                    reason: "commit acknowledgement lost".into()
                }
            ))
        );
    }

    #[tokio::test]
    async fn retry_keeps_prior_response_facts_out_of_current_attempt() {
        let (requests, mut acceptances) = mpsc::channel(2);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(ControlledAccept { requests }));
        let read = relays.read(relay(), [Filter::new()]);
        let subscription_id = format!("fava-{}", read.id().get());
        let mut first = fixture.connects.recv().await.unwrap().succeed();
        first.writes.recv().await.unwrap().complete();
        first
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event: event(),
            }))
            .await
            .unwrap();
        let first_acceptance = acceptances.recv().await.unwrap();
        first
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
        first_acceptance
            .completion
            .send(EventAcceptance::Failed("first attempt failed".into()))
            .unwrap();
        first
            .incoming
            .send(Err(TransportError::new("reconnect")))
            .await
            .unwrap();

        let mut second = tokio::time::timeout(Duration::from_secs(1), fixture.connects.recv())
            .await
            .unwrap()
            .unwrap()
            .succeed();
        second.writes.recv().await.unwrap().complete();
        second
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id,
                event: event(),
            }))
            .await
            .unwrap();
        let second_acceptance = acceptances.recv().await.unwrap();
        second_acceptance
            .completion
            .send(EventAcceptance::Accepted)
            .unwrap();
        tokio::task::yield_now().await;

        let state = read.snapshot();
        assert_eq!(state.attempt, 2);
        assert!(!state.current_response.eose_received);
        assert_eq!(state.current_response.accepted_events, 1);
        assert_eq!(state.current_response.acceptance_failure, None);
        assert_eq!(state.phase, RelayReadPhase::Receiving);
        assert_eq!(
            state.previous_attempt,
            Some(RelayReadAttemptResponse {
                attempt: 1,
                response: RelayReadResponse {
                    eose_received: true,
                    accepted_events: 0,
                    invalid_events: 0,
                    acceptance_failure: Some(RelayEventAcceptanceFailure::Failed {
                        reason: "first attempt failed".into()
                    }),
                },
            })
        );
        assert_eq!(
            state.processed_initial_response,
            Some(RelayProcessedInitialResponse {
                attempt: 1,
                response: RelayReadResponse {
                    eose_received: true,
                    accepted_events: 0,
                    invalid_events: 0,
                    acceptance_failure: Some(RelayEventAcceptanceFailure::Failed {
                        reason: "first attempt failed".into()
                    }),
                },
                outcome: RelayInitialResponseOutcome::AcceptanceFailed(
                    RelayEventAcceptanceFailure::Failed {
                        reason: "first attempt failed".into()
                    }
                ),
            })
        );
    }

    #[tokio::test]
    async fn one_shared_handle_keeps_work_and_last_release_closes_it() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let first = relays.read(relay(), [Filter::new()]);
        let second = first.clone();
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        drop(first);
        tokio::task::yield_now().await;
        assert!(matches!(
            connection.closed.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        drop(second);
        connection.closed.await.unwrap();
    }

    #[tokio::test]
    async fn unrelated_frames_do_not_renew_send_reply_deadline() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::with_test_send_reply_timeout(
            transport,
            Arc::new(Accept),
            Duration::from_millis(50),
        );
        let send = relays.send(relay(), event());
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(15)).await;
            if connection
                .incoming
                .send(Ok(InboundFrame::Eose {
                    subscription_id: "unrelated".into(),
                }))
                .await
                .is_err()
            {
                break;
            }
        }
        let mut live = send.live();
        tokio::time::timeout(Duration::from_millis(100), async {
            while !live.is_closed() {
                let _ = live.changed().await;
            }
        })
        .await
        .expect("absolute reply deadline did not expire");
        assert_eq!(
            send.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::Unconfirmed {
                reason: "relay reply deadline elapsed".into()
            })
        );
    }

    #[tokio::test]
    async fn retryable_failures_publish_attempt_attributed_interruptions_first() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));

        let read_connect = relays.read(relay(), [Filter::new()]);
        let mut connect_live = read_connect.live();
        fixture.connects.recv().await.unwrap().fail("dial failed");
        tokio::time::timeout(Duration::from_secs(1), async {
            while !matches!(
                read_connect.snapshot().phase,
                RelayReadPhase::Interrupted(_)
            ) {
                connect_live.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            read_connect.snapshot().last_interruption,
            Some(RelayInterruption {
                attempt: 1,
                stage: RelayOperationStage::Connecting,
                reason: "dial failed".into(),
            })
        );
        drop(connect_live);
        drop(read_connect);

        let read_write = relays.read(relay(), [Filter::new()]);
        let mut read_write_connection = fixture.connects.recv().await.unwrap().succeed();
        let mut read_write_live = read_write.live();
        read_write_connection
            .writes
            .recv()
            .await
            .unwrap()
            .fail("REQ write failed");
        tokio::time::timeout(Duration::from_secs(1), async {
            while !matches!(read_write.snapshot().phase, RelayReadPhase::Interrupted(_)) {
                read_write_live.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            read_write.snapshot().last_interruption,
            Some(RelayInterruption {
                attempt: 1,
                stage: RelayOperationStage::Writing,
                reason: "REQ write failed".into(),
            })
        );
        drop(read_write_live);
        drop(read_write);

        let send_connect = relays.send(relay(), event());
        let mut send_connect_live = send_connect.live();
        fixture
            .connects
            .recv()
            .await
            .unwrap()
            .fail("send dial failed");
        tokio::time::timeout(Duration::from_secs(1), async {
            while !matches!(
                send_connect.snapshot().phase,
                RelaySendPhase::Interrupted(_)
            ) {
                send_connect_live.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            send_connect.snapshot().last_interruption,
            Some(RelayInterruption {
                attempt: 1,
                stage: RelayOperationStage::Connecting,
                reason: "send dial failed".into(),
            })
        );
        drop(send_connect_live);
        drop(send_connect);

        let send_write = relays.send(relay(), event());
        let mut send_connection = fixture.connects.recv().await.unwrap().succeed();
        let mut send_live = send_write.live();
        send_connection
            .writes
            .recv()
            .await
            .unwrap()
            .fail("write failed");
        tokio::time::timeout(Duration::from_secs(1), async {
            while !send_live.is_closed() {
                let _ = send_live.changed().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            send_write.snapshot().last_interruption,
            Some(RelayInterruption {
                attempt: 1,
                stage: RelayOperationStage::Writing,
                reason: "write failed".into(),
            })
        );
        assert_eq!(
            send_write.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::Unconfirmed {
                reason: "write failed".into(),
            })
        );
        drop(send_live);
        drop(send_write);

        let read_receive = relays.read(relay(), [Filter::new()]);
        let mut read_connection = fixture.connects.recv().await.unwrap().succeed();
        read_connection.writes.recv().await.unwrap().complete();
        let mut receive_live = read_receive.live();
        read_connection
            .incoming
            .send(Err(TransportError::new("socket exploded")))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !matches!(
                read_receive.snapshot().phase,
                RelayReadPhase::Interrupted(_)
            ) {
                receive_live.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            read_receive.snapshot().last_interruption,
            Some(RelayInterruption {
                attempt: 1,
                stage: RelayOperationStage::Receiving,
                reason: "socket exploded".into(),
            })
        );
    }

    #[tokio::test]
    async fn read_auth_waits_for_current_ok_then_resumes_closed_request() {
        let keys = Keys::generate();
        let (signing, mut signing_requests) = mpsc::channel(4);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::with_authentication(
            transport,
            Arc::new(Accept),
            Arc::new(Allow(keys.public_key())),
            Arc::new(ControlledSigner { requests: signing }),
        );
        let read = relays.read(relay(), [Filter::new()]);
        let subscription_id = format!("fava-{}", read.id().get());
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();

        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "first".into(),
            }))
            .await
            .unwrap();
        let first_signature = signing_requests.recv().await.unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Closed {
                subscription_id: subscription_id.clone(),
                message: "auth-required: sign in".into(),
            }))
            .await
            .unwrap();
        witness_incoming_drained(&connection.incoming).await;
        assert_eq!(read.snapshot().phase, RelayReadPhase::Authenticating);

        first_signature
            .completion
            .send(Ok(auth_event(
                &keys,
                &first_signature.relay,
                &first_signature.challenge,
            )))
            .unwrap();
        let first_auth = connection.writes.recv().await.unwrap();
        let first_auth_id = match &first_auth.frame {
            OutboundFrame::Auth { event } => event.id,
            other => panic!("expected AUTH, got {other:?}"),
        };
        first_auth.complete();

        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "current".into(),
            }))
            .await
            .unwrap();
        let current_signature = signing_requests.recv().await.unwrap();
        current_signature
            .completion
            .send(Ok(auth_event(
                &keys,
                &current_signature.relay,
                &current_signature.challenge,
            )))
            .unwrap();
        let current_auth = connection.writes.recv().await.unwrap();
        let current_auth_id = match &current_auth.frame {
            OutboundFrame::Auth { event } => event.id,
            other => panic!("expected AUTH, got {other:?}"),
        };

        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: first_auth_id,
                accepted: true,
                message: Some("stale authentication".into()),
            }))
            .await
            .unwrap();
        witness_incoming_drained(&connection.incoming).await;
        assert!(
            connection.writes.try_recv().is_err(),
            "superseded AUTH acknowledgement resumed the REQ"
        );

        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: current_auth_id,
                accepted: true,
                message: Some("authenticated".into()),
            }))
            .await
            .unwrap();
        witness_incoming_drained(&connection.incoming).await;
        current_auth.complete();
        let resumed = tokio::time::timeout(Duration::from_millis(500), connection.writes.recv())
            .await
            .expect("current AUTH acknowledgement did not resume the REQ")
            .unwrap();
        assert!(matches!(
            resumed.frame,
            OutboundFrame::Req {
                ref subscription_id,
                ..
            } if subscription_id == &format!("fava-{}", read.id().get())
        ));
        assert_ne!(read.snapshot().phase, RelayReadPhase::Receiving);
        resumed.complete();
        let mut live = read.live();
        while read.snapshot().phase != RelayReadPhase::Receiving {
            live.changed().await.unwrap();
        }
    }

    #[tokio::test]
    async fn read_auth_success_before_original_write_completion_preserves_newer_suspensions() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let keys = Keys::generate();
            let (signing, mut signatures) = mpsc::channel(1);
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::with_authentication(
                transport,
                Arc::new(Accept),
                Arc::new(Allow(keys.public_key())),
                Arc::new(ControlledSigner { requests: signing }),
            );
            let read = relays.read(relay(), [Filter::new()]);
            let mut live = read.live();
            let subscription_id = format!("fava-{}", read.id().get());
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            let original = connection.writes.recv().await.unwrap();
            let expected = original.frame.clone();
            connection
                .incoming
                .send(Ok(InboundFrame::Auth {
                    challenge: "held-original-read".into(),
                }))
                .await
                .unwrap();
            let signature = signatures.recv().await.unwrap();
            let closed = InboundFrame::Closed {
                subscription_id,
                message: "auth-required: sign in".into(),
            };
            connection.incoming.send(Ok(closed.clone())).await.unwrap();
            while read.snapshot().phase != RelayReadPhase::Authenticating {
                live.changed().await.unwrap();
            }
            signature
                .completion
                .send(Ok(auth_event(
                    &keys,
                    &signature.relay,
                    &signature.challenge,
                )))
                .unwrap();
            let auth = connection.writes.recv().await.unwrap();
            let auth_id = match &auth.frame {
                OutboundFrame::Auth { event } => event.id,
                other => panic!("expected AUTH, got {other:?}"),
            };
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: auth_id,
                    accepted: true,
                    message: None,
                }))
                .await
                .unwrap();
            witness_incoming_drained(&connection.incoming).await;
            auth.complete();
            original.complete();
            let resumed = connection.writes.recv().await.unwrap();
            assert_eq!(resumed.frame, expected);
            // A second rejection belongs to a newer suspension than this
            // in-flight replay, so its completion cannot clear that rejection.
            connection.incoming.send(Ok(closed)).await.unwrap();
            while read.snapshot().phase != RelayReadPhase::Authenticating {
                live.changed().await.unwrap();
            }
            resumed.complete();
            let newer = connection.writes.recv().await.unwrap();
            assert_eq!(newer.frame, expected);
            newer.complete();
            await_read_receiving(&read).await;
            drop(live);
            drop(read);
            connection.closed.await.unwrap();
        })
        .await
        .expect("an older REQ write completion erased a newer AUTH suspension");
    }

    #[tokio::test]
    async fn send_auth_success_before_original_write_completion_preserves_newer_suspensions() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let keys = Keys::generate();
            let (signing, mut signatures) = mpsc::channel(1);
            let (transport, mut fixture) = ChannelTransport::new();
            let relays = Relays::with_authentication(
                transport,
                Arc::new(Accept),
                Arc::new(Allow(keys.public_key())),
                Arc::new(ControlledSigner { requests: signing }),
            );
            let published = EventBuilder::new(Kind::TextNote, "held-original-send")
                .finalize(&keys)
                .unwrap();
            let send = relays.send(relay(), published.clone());
            let mut live = send.live();
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            let original = connection.writes.recv().await.unwrap();
            let expected = original.frame.clone();
            connection
                .incoming
                .send(Ok(InboundFrame::Auth {
                    challenge: "held-original-send".into(),
                }))
                .await
                .unwrap();
            let signature = signatures.recv().await.unwrap();
            let refused = InboundFrame::Ok {
                event_id: published.id,
                accepted: false,
                message: Some("auth-required: sign in".into()),
            };
            connection.incoming.send(Ok(refused.clone())).await.unwrap();
            while send.snapshot().phase != RelaySendPhase::Authenticating {
                live.changed().await.unwrap();
            }
            signature
                .completion
                .send(Ok(auth_event(
                    &keys,
                    &signature.relay,
                    &signature.challenge,
                )))
                .unwrap();
            let auth = connection.writes.recv().await.unwrap();
            let auth_id = match &auth.frame {
                OutboundFrame::Auth { event } => event.id,
                other => panic!("expected AUTH, got {other:?}"),
            };
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: auth_id,
                    accepted: true,
                    message: None,
                }))
                .await
                .unwrap();
            witness_incoming_drained(&connection.incoming).await;
            auth.complete();
            original.complete();
            let resumed = connection.writes.recv().await.unwrap();
            assert_eq!(resumed.frame, expected);
            connection.incoming.send(Ok(refused)).await.unwrap();
            while send.snapshot().phase != RelaySendPhase::Authenticating {
                live.changed().await.unwrap();
            }
            resumed.complete();
            let newer = connection.writes.recv().await.unwrap();
            assert_eq!(newer.frame, expected);
            newer.complete();
            while send.snapshot().phase != RelaySendPhase::AwaitingReply {
                live.changed().await.unwrap();
            }
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: published.id,
                    accepted: true,
                    message: None,
                }))
                .await
                .unwrap();
            await_send_closed(&send).await;
            assert!(matches!(
                send.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
        })
        .await
        .expect("an older EVENT write completion erased a newer AUTH suspension");
    }

    #[tokio::test]
    async fn send_auth_acknowledgement_resumes_event_without_accepting_it() {
        let keys = Keys::generate();
        let (signing, mut signing_requests) = mpsc::channel(2);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::with_authentication(
            transport,
            Arc::new(Accept),
            Arc::new(Allow(keys.public_key())),
            Arc::new(ControlledSigner { requests: signing }),
        );
        let published = EventBuilder::new(Kind::TextNote, "authenticate me")
            .finalize(&keys)
            .unwrap();
        let send = relays.send(relay(), published.clone());
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "send".into(),
            }))
            .await
            .unwrap();
        let signature = signing_requests.recv().await.unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: published.id,
                accepted: false,
                message: Some("auth-required: sign in".into()),
            }))
            .await
            .unwrap();
        witness_incoming_drained(&connection.incoming).await;
        assert_eq!(send.snapshot().phase, RelaySendPhase::Authenticating);

        signature
            .completion
            .send(Ok(auth_event(
                &keys,
                &signature.relay,
                &signature.challenge,
            )))
            .unwrap();
        let auth = connection.writes.recv().await.unwrap();
        let auth_id = match &auth.frame {
            OutboundFrame::Auth { event } => event.id,
            other => panic!("expected AUTH, got {other:?}"),
        };

        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: auth_id,
                accepted: true,
                message: Some("authenticated".into()),
            }))
            .await
            .unwrap();
        witness_incoming_drained(&connection.incoming).await;
        assert!(
            !matches!(send.snapshot().phase, RelaySendPhase::Accepted { .. }),
            "AUTH acknowledgement was mistaken for EVENT acceptance"
        );
        auth.complete();
        let resumed = tokio::time::timeout(Duration::from_millis(500), connection.writes.recv())
            .await
            .expect("current AUTH acknowledgement did not resume the EVENT")
            .unwrap();
        assert_eq!(
            resumed.frame,
            OutboundFrame::Event {
                event: published.clone()
            }
        );
        resumed.complete();
        let mut live = send.live();
        while send.snapshot().phase != RelaySendPhase::AwaitingReply {
            live.changed().await.unwrap();
        }
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: published.id,
                accepted: true,
                message: Some("saved".into()),
            }))
            .await
            .unwrap();
        while !live.is_closed() {
            let _ = live.changed().await;
        }
        assert_eq!(
            send.snapshot().phase,
            RelaySendPhase::Accepted {
                message: Some("saved".into())
            }
        );
    }

    #[tokio::test]
    async fn relay_auth_refusal_is_distinct_from_local_authentication_failure() {
        let keys = Keys::generate();
        let (signing, mut signing_requests) = mpsc::channel(1);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::with_authentication(
            transport,
            Arc::new(Accept),
            Arc::new(Allow(keys.public_key())),
            Arc::new(ControlledSigner { requests: signing }),
        );
        let read = relays.read(relay(), [Filter::new()]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "refused".into(),
            }))
            .await
            .unwrap();
        let signature = signing_requests.recv().await.unwrap();
        signature
            .completion
            .send(Ok(auth_event(
                &keys,
                &signature.relay,
                &signature.challenge,
            )))
            .unwrap();
        let auth = connection.writes.recv().await.unwrap();
        let auth_id = match &auth.frame {
            OutboundFrame::Auth { event } => event.id,
            other => panic!("expected AUTH, got {other:?}"),
        };
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: auth_id,
                accepted: false,
                message: Some("restricted: account denied".into()),
            }))
            .await
            .unwrap();
        let mut live = read.live();
        while !live.is_closed() {
            let _ = live.changed().await;
        }
        assert_eq!(
            read.snapshot().phase,
            RelayReadPhase::Ended(RelayReadEnd::AuthenticationRefused {
                message: Some("restricted: account denied".into())
            })
        );
        auth.complete();
    }

    #[tokio::test]
    async fn send_auth_refusal_survives_pending_write_notification() {
        let keys = Keys::generate();
        let (signing, mut signing_requests) = mpsc::channel(1);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::with_authentication(
            transport,
            Arc::new(Accept),
            Arc::new(Allow(keys.public_key())),
            Arc::new(ControlledSigner { requests: signing }),
        );
        let published = EventBuilder::new(Kind::TextNote, "refuse auth")
            .finalize(&keys)
            .unwrap();
        let send = relays.send(relay(), published.clone());
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "refused-send".into(),
            }))
            .await
            .unwrap();
        let signature = signing_requests.recv().await.unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: published.id,
                accepted: false,
                message: Some("auth-required: sign in".into()),
            }))
            .await
            .unwrap();
        witness_incoming_drained(&connection.incoming).await;
        signature
            .completion
            .send(Ok(auth_event(
                &keys,
                &signature.relay,
                &signature.challenge,
            )))
            .unwrap();
        let auth = connection.writes.recv().await.unwrap();
        let auth_id = match &auth.frame {
            OutboundFrame::Auth { event } => event.id,
            other => panic!("expected AUTH, got {other:?}"),
        };
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: auth_id,
                accepted: false,
                message: Some("restricted: account denied".into()),
            }))
            .await
            .unwrap();
        let mut live = send.live();
        while !live.is_closed() {
            let _ = live.changed().await;
        }
        assert_eq!(
            send.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::AuthenticationRefused {
                message: Some("restricted: account denied".into())
            })
        );
        auth.complete();
    }

    #[tokio::test]
    async fn authentication_is_attempt_scoped_and_never_enters_events() {
        let keys = Keys::generate();
        let (signing, mut signing_requests) = mpsc::channel(4);
        let (accepting, mut acceptance_requests) = mpsc::channel(2);
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::with_authentication(
            transport,
            Arc::new(ControlledAccept {
                requests: accepting,
            }),
            Arc::new(Allow(keys.public_key())),
            Arc::new(ControlledSigner { requests: signing }),
        );
        let read = relays.read(relay(), [Filter::new()]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "superseded-read".into(),
            }))
            .await
            .unwrap();
        let superseded_read = signing_requests.recv().await.unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "current-read".into(),
            }))
            .await
            .unwrap();
        let current_read = signing_requests.recv().await.unwrap();
        assert_eq!(current_read.challenge, "current-read");
        assert!(
            superseded_read
                .completion
                .send(Ok(auth_event(
                    &keys,
                    &superseded_read.relay,
                    &superseded_read.challenge,
                )))
                .is_err(),
            "superseded read challenge still awaited its signature"
        );
        current_read
            .completion
            .send(Ok(auth_event(
                &keys,
                &current_read.relay,
                &current_read.challenge,
            )))
            .unwrap();
        let auth_write = connection.writes.recv().await.unwrap();
        assert!(matches!(auth_write.frame, OutboundFrame::Auth { .. }));
        auth_write.complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", read.id().get()),
            }))
            .await
            .unwrap();
        let mut live = read.live();
        while read.snapshot().processed_initial_response.is_none() {
            live.changed().await.unwrap();
        }
        assert_eq!(read.snapshot().phase, RelayReadPhase::Receiving);
        assert!(
            acceptance_requests.try_recv().is_err(),
            "NIP-42 event entered ordinary Events acceptance"
        );
        connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "disconnected-read".into(),
            }))
            .await
            .unwrap();
        let disconnected_read = signing_requests.recv().await.unwrap();
        connection
            .incoming
            .send(Err(TransportError::new("disconnected during read signing")))
            .await
            .unwrap();
        connection.closed.await.unwrap();
        let disconnected_read_event = auth_event(
            &keys,
            &disconnected_read.relay,
            &disconnected_read.challenge,
        );
        assert!(
            disconnected_read
                .completion
                .send(Ok(disconnected_read_event))
                .is_err(),
            "disconnected read still awaited its signature"
        );
        drop(read);

        let stale = relays.send(
            relay(),
            EventBuilder::new(Kind::TextNote, "authenticated send")
                .finalize(&keys)
                .unwrap(),
        );
        let mut stale_connection = fixture.connects.recv().await.unwrap().succeed();
        stale_connection.writes.recv().await.unwrap().complete();
        stale_connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "superseded-send".into(),
            }))
            .await
            .unwrap();
        let superseded_send = signing_requests.recv().await.unwrap();
        stale_connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "disconnected-send".into(),
            }))
            .await
            .unwrap();
        let disconnected_send = signing_requests.recv().await.unwrap();
        assert_eq!(disconnected_send.challenge, "disconnected-send");
        assert!(
            superseded_send
                .completion
                .send(Ok(auth_event(
                    &keys,
                    &superseded_send.relay,
                    &superseded_send.challenge,
                )))
                .is_err(),
            "superseded send challenge still awaited its signature"
        );
        stale_connection
            .incoming
            .send(Err(TransportError::new("disconnected during signing")))
            .await
            .unwrap();
        stale_connection.closed.await.unwrap();
        assert!(
            disconnected_send
                .completion
                .send(Ok(auth_event(
                    &keys,
                    &disconnected_send.relay,
                    &disconnected_send.challenge,
                )))
                .is_err(),
            "disconnected send still awaited its signature"
        );
        assert!(
            stale_connection.writes.try_recv().is_err(),
            "obsolete signature emitted AUTH"
        );
        assert!(matches!(
            stale.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::Unconfirmed { .. })
        ));
    }
}
