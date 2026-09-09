//! Retained autonomous relay operations and their injected I/O contracts.

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fava_events::RelayUrl;
use fava_live::{Live, Value};
use nostr::prelude::{Event, EventId, Filter, Kind, PublicKey};
use serde_json::{Value as JsonValue, json};
use tokio::sync::{mpsc, oneshot, watch};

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
    /// May await signer availability; relay work never polls Accounts.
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
    Connecting,
    Writing,
    /// The REQ write completed and the relay may deliver both stored and live
    /// events. Initial-response processing is reported separately.
    Receiving,
    /// The relay closed the REQ as authentication-required and Fava is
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
    pub filters: Arc<[Filter]>,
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

struct Cancellation {
    sender: watch::Sender<bool>,
}
impl Drop for Cancellation {
    fn drop(&mut self) {
        self.sender.send_replace(true);
    }
}

struct Control<T> {
    value: Value<T>,
    cancel: watch::Sender<bool>,
}
impl<T> Control<T> {
    fn stop(&self) {
        self.cancel.send_replace(true);
    }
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
    events: Arc<dyn EventAcceptor>,
    policy: Arc<dyn AuthenticationPolicy>,
    signer: Arc<dyn AuthenticationSigner>,
    next_id: AtomicU64,
    shutdown: AtomicBool,
    controls: Mutex<BTreeMap<OperationId, Weak<dyn Stoppable>>>,
    send_reply_timeout: Duration,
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
        Self::with_authentication(transport, events, Arc::new(Decline), Arc::new(NoSigner))
    }

    pub fn with_authentication(
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventAcceptor>,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: Arc<dyn AuthenticationSigner>,
    ) -> Self {
        Self::construct(transport, events, policy, signer, Duration::from_secs(30))
    }

    fn construct(
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventAcceptor>,
        policy: Arc<dyn AuthenticationPolicy>,
        signer: Arc<dyn AuthenticationSigner>,
        send_reply_timeout: Duration,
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
                }),
            }),
        }
    }

    pub fn read(&self, relay: RelayUrl, filters: impl IntoIterator<Item = Filter>) -> RelayRead {
        let id = self.next_id();
        let filters: Arc<[Filter]> = filters.into_iter().collect::<Vec<_>>().into();
        let (cancel, receiver) = watch::channel(false);
        let control = Arc::new(Control {
            value: Value::new(RelayReadState {
                id,
                relay: relay.clone(),
                filters: Arc::clone(&filters),
                attempt: 0,
                phase: RelayReadPhase::Connecting,
                current_response: RelayReadResponse::default(),
                previous_attempt: None,
                processed_initial_response: None,
                last_interruption: None,
            }),
            cancel,
        });
        let view = control
            .value
            .live()
            .retain_registration(Arc::new(Cancellation {
                sender: control.cancel.clone(),
            }));
        self.register(id, &control);
        if self.is_shutdown() {
            finish_read(&control.value, RelayReadEnd::OwnerShutdown);
            control.value.close();
        } else {
            tokio::spawn(run_read(
                Arc::clone(&self.owner.runtime),
                control,
                receiver,
                relay,
                filters,
            ));
        }
        RelayRead { id, view }
    }

    pub fn send(&self, relay: RelayUrl, event: Event) -> RelaySend {
        let id = self.next_id();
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
        });
        let view = control
            .value
            .live()
            .retain_registration(Arc::new(Cancellation {
                sender: control.cancel.clone(),
            }));
        self.register(id, &control);
        if self.is_shutdown() {
            finish_send(&control.value, RelaySendEnd::OwnerShutdown);
            control.value.close();
        } else {
            tokio::spawn(run_send(
                Arc::clone(&self.owner.runtime),
                control,
                receiver,
                relay,
                event,
            ));
        }
        RelaySend { id, view }
    }

    pub fn document(&self, relay: RelayUrl) -> RelayDocumentRead {
        let id = self.next_id();
        let (cancel, receiver) = watch::channel(false);
        let (refresh, refreshes) = mpsc::unbounded_channel();
        let control = Arc::new(Control {
            value: Value::new(RelayDocumentState::Loading),
            cancel,
        });
        let view = control
            .value
            .live()
            .retain_registration(Arc::new(Cancellation {
                sender: control.cancel.clone(),
            }));
        self.register(id, &control);
        if self.is_shutdown() {
            let _ = control.value.set(RelayDocumentState::Failed {
                reason: "relay owner shut down".into(),
            });
            control.value.close();
        } else {
            let _ = refresh.send(());
            tokio::spawn(run_document(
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

    pub fn shutdown(&self) {
        self.owner.shutdown();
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
            events,
            Arc::new(Decline),
            Arc::new(NoSigner),
            timeout,
        )
    }
}

impl Owner {
    fn shutdown(&self) {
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
        for control in controls {
            control.stop();
        }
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

async fn retry_or_cancel(cancelled: &mut watch::Receiver<bool>, attempt: u64) -> bool {
    let factor = 1_u64 << attempt.min(5);
    let delay = Duration::from_millis((100 * factor).min(5_000));
    tokio::select! { _ = wait_cancel(cancelled) => false, _ = tokio::time::sleep(delay) => true }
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
    let event = runtime
        .signer
        .sign(account, relay.clone(), challenge.clone())
        .await?;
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

async fn run_read(
    runtime: Arc<Runtime>,
    operation: Arc<Control<RelayReadState>>,
    mut cancelled: watch::Receiver<bool>,
    relay: RelayUrl,
    filters: Arc<[Filter]>,
) {
    enum ResponseItem {
        Event(Event),
        Eose,
    }

    let subscription_id = format!("fava-{}", operation.value.snapshot().id.get());
    let mut attempt = 0;
    'attempts: loop {
        attempt += 1;
        publish_read(&operation.value, |state| begin_read_attempt(state, attempt));
        let connected = tokio::select! {
            _ = wait_cancel(&mut cancelled) => None,
            result = runtime.transport.connect(relay.clone()) => Some(result),
        };
        let mut session = match connected {
            None => {
                finish_read(&operation.value, cancelled_read_end(&runtime));
                break;
            }
            Some(Ok(session)) => session,
            Some(Err(error)) => {
                interrupt_read(
                    &operation.value,
                    attempt,
                    RelayOperationStage::Connecting,
                    error.to_string(),
                );
                if retry_or_cancel(&mut cancelled, attempt).await {
                    continue;
                }
                finish_read(&operation.value, cancelled_read_end(&runtime));
                break;
            }
        };
        publish_read(&operation.value, |state| {
            state.phase = RelayReadPhase::Writing
        });
        let written = tokio::select! {
            _ = wait_cancel(&mut cancelled) => None,
            result = session.writer.write(OutboundFrame::Req { subscription_id: subscription_id.clone(), filters: filters.to_vec() }) => Some(result),
        };
        match written {
            None => {
                session.writer.close().await;
                finish_read(&operation.value, cancelled_read_end(&runtime));
                break;
            }
            Some(Err(error)) => {
                interrupt_read(
                    &operation.value,
                    attempt,
                    RelayOperationStage::Writing,
                    error.to_string(),
                );
                session.writer.close().await;
                if retry_or_cancel(&mut cancelled, attempt).await {
                    continue;
                }
                finish_read(&operation.value, cancelled_read_end(&runtime));
                break;
            }
            Some(Ok(())) => publish_read(&operation.value, |state| {
                state.phase = RelayReadPhase::Receiving
            }),
        }

        let mut pending: Option<BoxFuture<EventAcceptance>> = None;
        let mut authentication: Option<BoxFuture<Result<Event, String>>> = None;
        let mut authentication_write: Option<BoxFuture<Result<(), TransportError>>> = None;
        let mut awaiting_auth_ok: Option<EventId> = None;
        let mut authenticated = false;
        let mut request_suspended = false;
        let mut resumed_request: Option<BoxFuture<Result<(), TransportError>>> = None;
        let mut queued = VecDeque::new();
        loop {
            tokio::select! {
                _ = wait_cancel(&mut cancelled) => {
                    drop(authentication.take());
                    drop(authentication_write.take());
                    drop(resumed_request.take());
                    session.writer.close().await;
                    finish_read(&operation.value, cancelled_read_end(&runtime));
                    break 'attempts;
                }
                result = async { authentication.as_mut().expect("guarded authentication").await }, if authentication.is_some() => {
                    authentication = None;
                    match result {
                        Ok(event) => {
                            // Publish the current AUTH identity before its write
                            // future can transmit bytes and receive a reply.
                            awaiting_auth_ok = Some(event.id);
                            authentication_write = Some(
                                session.writer.write(OutboundFrame::Auth { event })
                            );
                        }
                        Err(reason) => {
                            finish_read(&operation.value, RelayReadEnd::Authentication { reason });
                            session.writer.close().await;
                            break 'attempts;
                        }
                    }
                }
                result = async { authentication_write.as_mut().expect("guarded authentication write").await }, if authentication_write.is_some() => {
                    authentication_write = None;
                    if let Err(error) = result {
                        let reason = error.to_string();
                            interrupt_read(
                                &operation.value,
                                attempt,
                                RelayOperationStage::Writing,
                                reason,
                            );
                            session.writer.close().await;
                            if retry_or_cancel(&mut cancelled, attempt).await { continue 'attempts; }
                            finish_read(&operation.value, cancelled_read_end(&runtime));
                            break 'attempts;
                    }
                }
                result = async { resumed_request.as_mut().expect("guarded resumed request").await }, if resumed_request.is_some() => {
                    resumed_request = None;
                    match result {
                        Ok(()) => {
                            request_suspended = false;
                            publish_read(&operation.value, |state| state.phase = RelayReadPhase::Receiving);
                        }
                        Err(error) => {
                            interrupt_read(
                                &operation.value,
                                attempt,
                                RelayOperationStage::Writing,
                                error.to_string(),
                            );
                            drop(authentication.take());
                            drop(authentication_write.take());
                            session.writer.close().await;
                            if retry_or_cancel(&mut cancelled, attempt).await { continue 'attempts; }
                            finish_read(&operation.value, cancelled_read_end(&runtime));
                            break 'attempts;
                        }
                    }
                }
                acceptance = async { pending.as_mut().expect("guarded acceptance").await }, if pending.is_some() => {
                    publish_read(&operation.value, |state| record_read_acceptance(state, acceptance));
                    pending = None;
                    while let Some(item) = queued.pop_front() {
                        match item {
                            ResponseItem::Event(event) => {
                                pending = Some(runtime.events.accept(relay.clone(), event));
                                break;
                            }
                            ResponseItem::Eose => process_initial_response(&operation.value, attempt),
                        }
                    }
                }
                incoming = session.incoming.recv() => match incoming {
                    Some(Ok(InboundFrame::Event { subscription_id: current, event })) if current == subscription_id => {
                        if pending.is_some() || !queued.is_empty() {
                            queued.push_back(ResponseItem::Event(event));
                        }
                        else { pending = Some(runtime.events.accept(relay.clone(), event)); }
                    }
                    Some(Ok(InboundFrame::Eose { subscription_id: current })) if current == subscription_id => {
                        let first_eose = !operation.value.snapshot().current_response.eose_received;
                        if first_eose {
                            publish_read(&operation.value, |state| {
                                state.current_response.eose_received = true;
                            });
                            if pending.is_some() || !queued.is_empty() {
                                queued.push_back(ResponseItem::Eose);
                            } else {
                                process_initial_response(&operation.value, attempt);
                            }
                        }
                    }
                    Some(Ok(InboundFrame::Closed { subscription_id: current, message })) if current == subscription_id => {
                        if auth_required(&message)
                            && (authentication.is_some()
                                || authentication_write.is_some()
                                || awaiting_auth_ok.is_some()
                                || authenticated)
                        {
                            request_suspended = true;
                            publish_read(&operation.value, |state| state.phase = RelayReadPhase::Authenticating);
                            if authenticated && resumed_request.is_none() {
                                publish_read(&operation.value, |state| state.phase = RelayReadPhase::Writing);
                                resumed_request = Some(session.writer.write(OutboundFrame::Req {
                                    subscription_id: subscription_id.clone(),
                                    filters: filters.to_vec(),
                                }));
                            }
                        } else {
                            drop(authentication.take());
                            drop(authentication_write.take());
                            drop(resumed_request.take());
                            finish_read(&operation.value, RelayReadEnd::Closed { message });
                            session.writer.close().await;
                            break 'attempts;
                        }
                    }
                    Some(Ok(InboundFrame::Auth { challenge })) => {
                        drop(authentication_write.take());
                        awaiting_auth_ok = None;
                        authenticated = false;
                        authentication = Some(Box::pin(prepare_authentication(
                            Arc::clone(&runtime),
                            relay.clone(),
                            attempt,
                            challenge,
                            None,
                        )));
                    }
                    Some(Ok(InboundFrame::Ok { event_id, accepted, message }))
                        if awaiting_auth_ok.as_ref() == Some(&event_id) =>
                    {
                        awaiting_auth_ok = None;
                        drop(authentication_write.take());
                        if !accepted {
                            drop(authentication.take());
                            drop(resumed_request.take());
                            finish_read(
                                &operation.value,
                                RelayReadEnd::AuthenticationRefused { message },
                            );
                            session.writer.close().await;
                            break 'attempts;
                        }
                        authenticated = true;
                        if request_suspended && resumed_request.is_none() {
                            publish_read(&operation.value, |state| state.phase = RelayReadPhase::Writing);
                            resumed_request = Some(session.writer.write(OutboundFrame::Req {
                                subscription_id: subscription_id.clone(),
                                filters: filters.to_vec(),
                            }));
                        }
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        let reason = error.to_string();
                        drop(authentication.take());
                        drop(authentication_write.take());
                        drop(resumed_request.take());
                        interrupt_read(
                            &operation.value,
                            attempt,
                            RelayOperationStage::Receiving,
                            reason,
                        );
                        session.writer.close().await;
                        if retry_or_cancel(&mut cancelled, attempt).await { continue 'attempts; }
                        finish_read(&operation.value, cancelled_read_end(&runtime));
                        break 'attempts;
                    }
                    None => {
                        drop(authentication.take());
                        drop(authentication_write.take());
                        drop(resumed_request.take());
                        interrupt_read(
                            &operation.value,
                            attempt,
                            RelayOperationStage::Receiving,
                            "connection ended",
                        );
                        session.writer.close().await;
                        if retry_or_cancel(&mut cancelled, attempt).await { continue 'attempts; }
                        finish_read(&operation.value, cancelled_read_end(&runtime));
                        break 'attempts;
                    }
                }
            }
        }
    }
    operation.value.close();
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
    relay: RelayUrl,
    event: Event,
) {
    let mut attempt = 0;
    loop {
        attempt += 1;
        publish_send(&operation.value, |state| {
            state.attempt = attempt;
            state.phase = RelaySendPhase::Connecting;
        });
        let connected = tokio::select! {
            _ = wait_cancel(&mut cancelled) => None,
            result = runtime.transport.connect(relay.clone()) => Some(result),
        };
        let mut session = match connected {
            None => {
                finish_send(&operation.value, cancelled_send_end(&runtime));
                break;
            }
            Some(Ok(session)) => session,
            Some(Err(error)) => {
                interrupt_send(
                    &operation.value,
                    attempt,
                    RelayOperationStage::Connecting,
                    error.to_string(),
                );
                if retry_or_cancel(&mut cancelled, attempt).await {
                    continue;
                }
                finish_send(&operation.value, cancelled_send_end(&runtime));
                break;
            }
        };
        publish_send(&operation.value, |state| {
            state.phase = RelaySendPhase::Writing
        });
        let written = tokio::select! {
            _ = wait_cancel(&mut cancelled) => None,
            result = session.writer.write(OutboundFrame::Event { event: event.clone() }) => Some(result),
        };
        match written {
            None => {
                session.writer.close().await;
                finish_send(&operation.value, cancelled_send_end(&runtime));
                break;
            }
            Some(Err(error)) => {
                interrupt_send(
                    &operation.value,
                    attempt,
                    RelayOperationStage::Writing,
                    error.to_string(),
                );
                session.writer.close().await;
                if retry_or_cancel(&mut cancelled, attempt).await {
                    continue;
                }
                finish_send(&operation.value, cancelled_send_end(&runtime));
                break;
            }
            Some(Ok(())) => publish_send(&operation.value, |state| {
                state.phase = RelaySendPhase::AwaitingReply
            }),
        }
        let reply_deadline = tokio::time::Instant::now() + runtime.send_reply_timeout;
        let mut authentication: Option<BoxFuture<Result<Event, String>>> = None;
        let mut authentication_write: Option<BoxFuture<Result<(), TransportError>>> = None;
        let mut awaiting_auth_ok: Option<EventId> = None;
        let mut authenticated = false;
        let mut event_suspended = false;
        let mut resumed_event: Option<BoxFuture<Result<(), TransportError>>> = None;
        loop {
            tokio::select! {
                _ = wait_cancel(&mut cancelled) => {
                    drop(authentication.take());
                    drop(authentication_write.take());
                    drop(resumed_event.take());
                    session.writer.close().await;
                    finish_send(&operation.value, cancelled_send_end(&runtime));
                    break;
                }
                _ = tokio::time::sleep_until(reply_deadline) => {
                    drop(authentication.take());
                    drop(authentication_write.take());
                    drop(resumed_event.take());
                    finish_send(
                        &operation.value,
                        RelaySendEnd::Unconfirmed {
                            reason: "relay reply deadline elapsed".into(),
                        },
                    );
                    session.writer.close().await;
                    operation.value.close();
                    return;
                }
                result = async { authentication.as_mut().expect("guarded authentication").await }, if authentication.is_some() => {
                    authentication = None;
                    match result {
                        Ok(auth_event) => {
                            // Record the identity before the transport is
                            // allowed to transmit the AUTH frame.
                            awaiting_auth_ok = Some(auth_event.id);
                            authentication_write = Some(
                                session.writer.write(OutboundFrame::Auth { event: auth_event })
                            );
                        }
                        Err(reason) => {
                            finish_send(&operation.value, RelaySendEnd::Authentication { reason });
                            session.writer.close().await;
                            operation.value.close();
                            return;
                        }
                    }
                }
                result = async { authentication_write.as_mut().expect("guarded authentication write").await }, if authentication_write.is_some() => {
                    authentication_write = None;
                    if let Err(error) = result {
                        let reason = error.to_string();
                            interrupt_send(
                                &operation.value,
                                attempt,
                                RelayOperationStage::Writing,
                                reason.clone(),
                            );
                            finish_send(
                                &operation.value,
                                RelaySendEnd::Unconfirmed { reason },
                            );
                            session.writer.close().await;
                            operation.value.close();
                            return;
                    }
                }
                result = async { resumed_event.as_mut().expect("guarded resumed event").await }, if resumed_event.is_some() => {
                    resumed_event = None;
                    match result {
                        Ok(()) => {
                            event_suspended = false;
                            publish_send(&operation.value, |state| state.phase = RelaySendPhase::AwaitingReply);
                        }
                        Err(error) => {
                            interrupt_send(
                                &operation.value,
                                attempt,
                                RelayOperationStage::Writing,
                                error.to_string(),
                            );
                            finish_send(
                                &operation.value,
                                RelaySendEnd::Unconfirmed { reason: error.to_string() },
                            );
                            session.writer.close().await;
                            operation.value.close();
                            return;
                        }
                    }
                }
                incoming = session.incoming.recv() => match incoming {
                Some(Ok(InboundFrame::Ok {
                    event_id,
                    accepted,
                    message,
                })) if event_id == event.id => {
                    if !accepted
                        && message.as_deref().is_some_and(auth_required)
                        && (authentication.is_some()
                            || authentication_write.is_some()
                            || awaiting_auth_ok.is_some()
                            || authenticated)
                    {
                        event_suspended = true;
                        publish_send(&operation.value, |state| state.phase = RelaySendPhase::Authenticating);
                        if authenticated && resumed_event.is_none() {
                            publish_send(&operation.value, |state| state.phase = RelaySendPhase::Writing);
                            resumed_event = Some(session.writer.write(OutboundFrame::Event {
                                event: event.clone(),
                            }));
                        }
                    } else {
                        drop(authentication.take());
                        drop(authentication_write.take());
                        drop(resumed_event.take());
                        publish_send(&operation.value, |state| {
                            state.phase = if accepted {
                                RelaySendPhase::Accepted { message }
                            } else {
                                RelaySendPhase::Refused { message }
                            }
                        });
                        session.writer.close().await;
                        operation.value.close();
                        return;
                    }
                }
                Some(Ok(InboundFrame::Auth { challenge })) => {
                    drop(authentication_write.take());
                    awaiting_auth_ok = None;
                    authenticated = false;
                    authentication = Some(Box::pin(prepare_authentication(
                        Arc::clone(&runtime),
                        relay.clone(),
                        attempt,
                        challenge,
                        Some(event.pubkey),
                    )));
                }
                Some(Ok(InboundFrame::Ok { event_id, accepted, message }))
                    if awaiting_auth_ok.as_ref() == Some(&event_id) =>
                {
                    awaiting_auth_ok = None;
                    drop(authentication_write.take());
                    if !accepted {
                        drop(authentication.take());
                        drop(resumed_event.take());
                        finish_send(
                            &operation.value,
                            RelaySendEnd::AuthenticationRefused { message },
                        );
                        session.writer.close().await;
                        operation.value.close();
                        return;
                    }
                    authenticated = true;
                    if event_suspended && resumed_event.is_none() {
                        publish_send(&operation.value, |state| state.phase = RelaySendPhase::Writing);
                        resumed_event = Some(session.writer.write(OutboundFrame::Event {
                            event: event.clone(),
                        }));
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    drop(authentication.take());
                    drop(authentication_write.take());
                    drop(resumed_event.take());
                    // A completed socket write followed by loss is factual but unconfirmed.
                    interrupt_send(
                        &operation.value,
                        attempt,
                        RelayOperationStage::AwaitingReply,
                        error.to_string(),
                    );
                    finish_send(
                        &operation.value,
                        RelaySendEnd::Unconfirmed {
                            reason: error.to_string(),
                        },
                    );
                    session.writer.close().await;
                    operation.value.close();
                    return;
                }
                None => {
                    drop(authentication.take());
                    drop(authentication_write.take());
                    drop(resumed_event.take());
                    interrupt_send(
                        &operation.value,
                        attempt,
                        RelayOperationStage::AwaitingReply,
                        "connection ended",
                    );
                    finish_send(
                        &operation.value,
                        RelaySendEnd::Unconfirmed {
                            reason: "connection ended".into(),
                        },
                    );
                    session.writer.close().await;
                    operation.value.close();
                    return;
                }
                }
            }
        }
        break;
    }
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
    use super::*;
    use channel_transport::ChannelTransport;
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

        relays.shutdown();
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
        relays.shutdown();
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
            while !matches!(send_write.snapshot().phase, RelaySendPhase::Interrupted(_)) {
                send_live.changed().await.unwrap();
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
