use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use fava_event_model::{Event, EventRecord};
use fava_live::{Live, Value};
use nostr::prelude::{Event as NostrEvent, EventId, Filter, PublicKey, RelayUrl, Timestamp};
use serde_json::Value as JsonValue;
use tokio::sync::{Notify, oneshot, watch};

use crate::{InboundFrame, OutboundFrame, Transport, TransportSession};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Accepted { message: String },
    Refused { message: String },
}

/// A relay's NIP-11 document, retaining its original JSON fields.
#[derive(Clone, Debug, PartialEq)]
pub struct RelayDocument {
    pub fields: JsonValue,
    pub self_key: Option<PublicKey>,
}

type DocumentState = Option<Result<RelayDocument, String>>;
pub type RecordSink = Arc<dyn Fn(EventRecord) + std::marker::Send + Sync>;

/// Actual connection attempts made while this send is retained.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendProgress {
    pub attempts: u32,
}

/// A relay REQ's current wire progress. EOSE is progress only: holding a REQ
/// continues to ask for later matching events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReqProgress {
    pub state: ReqState,
    pub eose: bool,
}

/// Whether a retained REQ is currently on the relay connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ReqState {
    #[default]
    Pending,
    Active,
    Closed(String),
}

/// One retained relay demand. Dropping it sends CLOSE when the relay is connected.
pub struct Req {
    demand: u64,
    inner: Arc<Inner>,
    progress: Value<ReqProgress>,
}

impl Req {
    pub fn progress(&self) -> Live<ReqProgress> {
        self.progress.live()
    }

    pub fn filters(&self, filters: Vec<Filter>) {
        let _admission = self
            .inner
            .admission
            .lock()
            .expect("relay admission lock poisoned");
        if self.inner.closed.load(Ordering::Acquire) {
            return;
        }
        move_demand(&self.inner, self.demand, self.progress.clone(), filters);
        self.inner.wake.notify_one();
    }
}

impl Drop for Req {
    fn drop(&mut self) {
        detach_demand(&self.inner, self.demand);
        self.inner.wake.notify_one();
    }
}

pub struct Send {
    answer: Option<oneshot::Receiver<Sent>>,
    progress: Value<SendProgress>,
    event_id: EventId,
    demand: u64,
    inner: Arc<Inner>,
}

impl Send {
    pub fn progress(&self) -> Live<SendProgress> {
        self.progress.live()
    }

    /// Stops reconnecting and rewriting this event, while retaining an answer
    /// that may already arrive on the current connection.
    pub fn release(mut self) -> SendReply {
        release_send(&self.inner, self.event_id, self.demand);
        SendReply {
            answer: self
                .answer
                .take()
                .expect("released send has no answer receiver"),
        }
    }
}

pub struct SendReply {
    answer: oneshot::Receiver<Sent>,
}

impl Future for SendReply {
    type Output = Option<Sent>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.answer).poll(cx).map(Result::ok)
    }
}

impl Future for Send {
    type Output = Option<Sent>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(
            self.answer
                .as_mut()
                .expect("released send cannot be awaited"),
        )
        .poll(cx)
        .map(Result::ok)
    }
}

impl Drop for Send {
    fn drop(&mut self) {
        if self.answer.is_none() {
            return;
        }
        let mut pending = self
            .inner
            .pending
            .lock()
            .expect("relay pending lock poisoned");
        let Some(pending_answer) = pending.get_mut(&self.event_id) else {
            return;
        };
        pending_answer
            .answers
            .retain(|answer| answer.demand != self.demand && !answer.sender.is_closed());
        if pending_answer.answers.is_empty() && pending_answer.sent_on == 0 {
            pending.remove(&self.event_id);
        } else {
            pending_answer.cancelled = !pending_answer.answers.iter().any(|answer| answer.active);
            self.inner.wake.notify_one();
        }
    }
}

fn release_send(inner: &Inner, event_id: EventId, demand: u64) {
    let mut pending = inner.pending.lock().expect("relay pending lock poisoned");
    let mut remove = false;
    if let Some(pending) = pending.get_mut(&event_id) {
        if let Some(answer) = pending
            .answers
            .iter_mut()
            .find(|answer| answer.demand == demand)
        {
            answer.active = false;
            answer.reply_on = (pending.sent_on != 0).then_some(pending.sent_on);
        }
        if pending.sent_on == 0 {
            pending.answers.retain(|answer| answer.demand != demand);
        }
        pending.cancelled = !pending.answers.iter().any(|answer| answer.active);
        remove = pending.answers.is_empty();
    }
    if remove {
        pending.remove(&event_id);
    }
    inner.wake.notify_one();
}

struct Pending {
    event: NostrEvent,
    answers: Vec<PendingAnswer>,
    sent_on: u64,
    cancelled: bool,
}

struct PendingAnswer {
    demand: u64,
    sender: oneshot::Sender<Sent>,
    progress: Value<SendProgress>,
    active: bool,
    reply_on: Option<u64>,
}

struct Request {
    filters: Vec<Filter>,
    sent_on: u64,
    progress: ReqProgress,
    demands: BTreeMap<u64, Value<ReqProgress>>,
}

struct Inner {
    relay: RelayUrl,
    transport: Arc<dyn Transport>,
    records: RecordSink,
    pending: Mutex<BTreeMap<EventId, Pending>>,
    requests: Mutex<BTreeMap<String, Request>>,
    next_request: AtomicU64,
    next_demand: AtomicU64,
    document: Value<DocumentState>,
    document_requested: AtomicBool,
    document_fetch_order: Mutex<u64>,
    connected: Value<bool>,
    wake: Notify,
    #[cfg(test)]
    before_idle_wait: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
    admission: Mutex<()>,
    closed: AtomicBool,
    stopping: watch::Sender<bool>,
    runtime: Mutex<Option<tokio::task::JoinHandle<()>>>,
    document_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    shutdown: Mutex<Option<watch::Receiver<bool>>>,
    shutdown_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// One shared reconnecting relay runtime.
#[derive(Clone)]
pub struct Relay(Arc<Inner>);

impl Relay {
    pub fn new(relay: RelayUrl, transport: Arc<dyn Transport>, records: RecordSink) -> Self {
        let (stopping, _) = watch::channel(false);
        let relay = Self(Arc::new(Inner {
            relay,
            transport,
            records,
            pending: Mutex::new(BTreeMap::new()),
            requests: Mutex::new(BTreeMap::new()),
            next_request: AtomicU64::new(1),
            next_demand: AtomicU64::new(1),
            document: Value::new(None),
            document_requested: AtomicBool::new(false),
            document_fetch_order: Mutex::new(0),
            connected: Value::new(false),
            wake: Notify::new(),
            #[cfg(test)]
            before_idle_wait: Mutex::new(None),
            admission: Mutex::new(()),
            closed: AtomicBool::new(false),
            stopping,
            runtime: Mutex::new(None),
            document_tasks: Mutex::new(Vec::new()),
            shutdown: Mutex::new(None),
            shutdown_task: Mutex::new(None),
        }));
        let task = tokio::spawn(run(Arc::clone(&relay.0)));
        *relay.0.runtime.lock().expect("relay runtime lock poisoned") = Some(task);
        relay
    }

    pub fn send(&self, event: NostrEvent) -> Send {
        let _admission = self
            .0
            .admission
            .lock()
            .expect("relay admission lock poisoned");
        let (answer, receiver) = oneshot::channel();
        let event_id = event.id;
        let demand = self.0.next_demand.fetch_add(1, Ordering::Relaxed);
        let progress = Value::new(SendProgress::default());
        if self.0.closed.load(Ordering::Acquire) {
            drop(answer);
            return Send {
                answer: Some(receiver),
                progress,
                event_id,
                demand,
                inner: Arc::clone(&self.0),
            };
        }
        let progress = {
            let mut pending = self.0.pending.lock().expect("relay pending lock poisoned");
            pending
                .entry(event.id)
                .or_insert_with(|| Pending {
                    event,
                    answers: Vec::new(),
                    sent_on: 0,
                    cancelled: false,
                })
                .cancelled = false;
            let pending = pending
                .get_mut(&event_id)
                .expect("pending event was inserted");
            pending.answers.retain(|answer| !answer.sender.is_closed());
            pending.answers.push(PendingAnswer {
                demand,
                sender: answer,
                progress: progress.clone(),
                active: true,
                reply_on: None,
            });
            progress
        };
        self.0.wake.notify_one();
        Send {
            answer: Some(receiver),
            progress,
            event_id,
            demand,
            inner: Arc::clone(&self.0),
        }
    }

    /// Retains one ordinary Nostr REQ. Events remain ordinary full records on
    /// the relay's record channel; EOSE never completes this demand.
    pub fn request(&self, filters: Vec<Filter>) -> Req {
        let _admission = self
            .0
            .admission
            .lock()
            .expect("relay admission lock poisoned");
        let demand = self.0.next_demand.fetch_add(1, Ordering::Relaxed);
        let progress = Value::new(ReqProgress::default());
        if self.0.closed.load(Ordering::Acquire) {
            let _ = progress.set(ReqProgress {
                state: ReqState::Closed("fava shut down".into()),
                eose: false,
            });
            return Req {
                demand,
                inner: Arc::clone(&self.0),
                progress,
            };
        }
        move_demand(&self.0, demand, progress.clone(), filters);
        self.0.wake.notify_one();
        Req {
            demand,
            inner: Arc::clone(&self.0),
            progress,
        }
    }

    /// Whether an actual transport session is open: true from the moment one
    /// is acquired until its physical completion, including a completion
    /// reached through a failed initial write, a stop, no work, or a read
    /// failure. Observing it opens no connection.
    pub fn connected(&self) -> Live<bool> {
        self.0.connected.live()
    }

    /// The NIP-11 document, fetched once on first observation and again when
    /// a later connection opens. Observing it does not open a connection.
    pub fn nip11(&self) -> Live<DocumentState> {
        let fetch = {
            let _admission = self
                .0
                .admission
                .lock()
                .expect("relay admission lock poisoned");
            !self.0.closed.load(Ordering::Acquire)
                && !self.0.document_requested.swap(true, Ordering::AcqRel)
        };
        if fetch {
            fetch_document(Arc::clone(&self.0));
        }
        self.0.document.live()
    }

    /// Stops new relay work, closes retained REQs and waits for runtime and
    /// document tasks. Open sends complete with `None`, never a made-up reply.
    pub fn shutdown(&self) -> impl Future<Output = ()> + std::marker::Send + 'static + use<> {
        let _admission = self
            .0
            .admission
            .lock()
            .expect("relay admission lock poisoned");
        let (mut complete, work) = {
            let mut shutdown = self
                .0
                .shutdown
                .lock()
                .expect("relay shutdown lock poisoned");
            if let Some(complete) = shutdown.as_ref() {
                (complete.clone(), None)
            } else {
                let (done, complete) = watch::channel(false);
                *shutdown = Some(complete.clone());
                self.0.closed.store(true, Ordering::Release);
                self.0.stopping.send_replace(true);
                self.0.document.close();
                self.0.wake.notify_waiters();
                {
                    let mut pending = self.0.pending.lock().expect("relay pending lock poisoned");
                    pending.clear();
                }
                let demand_progress = {
                    let mut requests = self
                        .0
                        .requests
                        .lock()
                        .expect("relay requests lock poisoned");
                    let mut demand_progress = Vec::new();
                    for request in requests.values_mut() {
                        set_progress(
                            request,
                            ReqProgress {
                                state: ReqState::Closed("fava shut down".into()),
                                eose: false,
                            },
                        );
                        demand_progress.extend(request.demands.values().cloned());
                    }
                    requests.clear();
                    demand_progress
                };
                // Closing a demand releases consumers' retained Req handles.
                // Do it after releasing the request map so Req::drop can
                // detach without re-entering the same lock.
                for demand in demand_progress {
                    demand.close();
                }
                let runtime = self
                    .0
                    .runtime
                    .lock()
                    .expect("relay runtime lock poisoned")
                    .take();
                let documents = std::mem::take(
                    &mut *self
                        .0
                        .document_tasks
                        .lock()
                        .expect("relay document tasks lock poisoned"),
                );
                let connected = self.0.connected.clone();
                (complete, Some((done, runtime, documents, connected)))
            }
        };
        if let Some((done, runtime, documents, connected)) = work {
            let task = tokio::spawn(async move {
                if let Some(runtime) = runtime {
                    let _ = runtime.await;
                }
                for document in documents {
                    document.abort();
                    let _ = document.await;
                }
                // The run loop above has already returned, so any acquired
                // transport session has already reached its physical
                // completion and published `false`; closing here cannot
                // precede that publish.
                connected.close();
                done.send_replace(true);
            });
            *self
                .0
                .shutdown_task
                .lock()
                .expect("relay shutdown task lock poisoned") = Some(task);
        }
        async move {
            while !*complete.borrow() {
                complete
                    .changed()
                    .await
                    .expect("relay shutdown task ended before completion");
            }
        }
    }
}

fn note_connection_opened(inner: &Arc<Inner>) {
    if inner.document_requested.load(Ordering::Acquire) {
        fetch_document(Arc::clone(inner));
    }
}

fn fetch_document(inner: Arc<Inner>) {
    let _admission = inner
        .admission
        .lock()
        .expect("relay admission lock poisoned");
    if inner.closed.load(Ordering::Acquire) {
        return;
    }
    let fetch_order = {
        let mut latest = inner
            .document_fetch_order
            .lock()
            .expect("relay document fetch order lock poisoned");
        *latest += 1;
        *latest
    };
    let transport = Arc::clone(&inner.transport);
    let relay = inner.relay.clone();
    let task_inner = Arc::clone(&inner);
    let task = tokio::spawn(async move {
        let result = transport.document(relay).await;
        let latest = task_inner
            .document_fetch_order
            .lock()
            .expect("relay document fetch order lock poisoned");
        if *latest != fetch_order {
            return;
        }
        let state = match result {
            Ok(Some(fields)) => {
                let self_key = fields
                    .get("self")
                    .and_then(JsonValue::as_str)
                    .and_then(|key| PublicKey::parse(key).ok());
                Ok(RelayDocument { fields, self_key })
            }
            Ok(None) => Err("relay serves no NIP-11 document".into()),
            Err(_) if matches!(task_inner.document.snapshot().as_ref(), Some(Ok(_))) => return,
            Err(error) => Err(error.to_string()),
        };
        if !task_inner.closed.load(Ordering::Acquire) {
            let _ = task_inner.document.set(Some(state));
        }
    });
    inner
        .document_tasks
        .lock()
        .expect("relay document tasks lock poisoned")
        .push(task);
}

fn detach_demand(inner: &Inner, demand: u64) {
    let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
    for request in requests.values_mut() {
        request.demands.remove(&demand);
    }
}

fn move_demand(inner: &Inner, demand: u64, progress: Value<ReqProgress>, filters: Vec<Filter>) {
    let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
    if requests
        .values()
        .any(|request| request.demands.contains_key(&demand) && request.filters == filters)
    {
        return;
    }
    for request in requests.values_mut() {
        request.demands.remove(&demand);
    }
    let subscription_id = requests
        .iter()
        .find_map(|(id, request)| {
            (!request.demands.is_empty() && request.filters == filters).then(|| id.clone())
        })
        .unwrap_or_else(|| {
            format!(
                "fava-{}",
                inner.next_request.fetch_add(1, Ordering::Relaxed)
            )
        });
    let request = requests.entry(subscription_id).or_insert_with(|| Request {
        filters,
        sent_on: 0,
        progress: ReqProgress::default(),
        demands: BTreeMap::new(),
    });
    let _ = progress.set(request.progress.clone());
    request.demands.insert(demand, progress);
}

fn set_progress(request: &mut Request, progress: ReqProgress) {
    request.progress = progress.clone();
    for demand in request.demands.values() {
        let _ = demand.set(progress.clone());
    }
}

async fn run(inner: Arc<Inner>) {
    let mut connection = 0;
    let mut stopping = inner.stopping.subscribe();
    loop {
        if inner.closed.load(Ordering::Acquire) || *stopping.borrow() {
            return;
        }
        discard_cancelled(&inner);
        if !has_demand(&inner) {
            #[cfg(test)]
            let before_idle_wait = inner
                .before_idle_wait
                .lock()
                .expect("relay idle-wait test hook poisoned")
                .take();
            #[cfg(test)]
            if let Some((reached, release)) = before_idle_wait {
                let _ = reached.send(());
                let _ = release.await;
            }
            tokio::select! {
                _ = inner.wake.notified() => {}
                _ = stopping.changed() => return,
            }
            continue;
        }
        note_send_attempt(&inner);
        let connect = inner.transport.connect(inner.relay.clone());
        tokio::pin!(connect);
        let result = loop {
            tokio::select! {
                _ = stopping.changed() => return,
                _ = inner.wake.notified() => {
                    if inner.closed.load(Ordering::Acquire) {
                        return;
                    }
                }
                result = &mut connect => break result,
            }
        };
        let Ok(session) = result else {
            if inner.closed.load(Ordering::Acquire) {
                return;
            }
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
                _ = stopping.changed() => return,
            }
            continue;
        };
        let TransportSession {
            writer,
            mut incoming,
            completion,
        } = session;
        connection += 1;
        let _ = inner.connected.set(true);
        note_connection_opened(&inner);
        if write_pending_until_stopped(&inner, &writer, connection, &mut stopping)
            .await
            .is_ok()
            && !inner.closed.load(Ordering::Acquire)
            && has_session_work(&inner, connection)
        {
            loop {
                if inner.closed.load(Ordering::Acquire) {
                    break;
                }
                tokio::select! {
                    _ = stopping.changed() => break,
                    _ = inner.wake.notified() => {
                        if inner.closed.load(Ordering::Acquire)
                            || write_pending_until_stopped(&inner, &writer, connection, &mut stopping).await.is_err()
                            || !has_session_work(&inner, connection)
                        {
                            break;
                        }
                    },
                    frame = incoming.recv() => match frame {
                        Some(Ok(frame)) => if !receive(&inner, frame, connection) { break; },
                        Some(Err(_)) | None => break,
                    }
                }
            }
        }
        completion.await;
        let _ = inner.connected.set(false);
        disconnect_pending(&inner, connection);
        disconnect_requests(&inner);
    }
}

async fn write_pending_until_stopped(
    inner: &Inner,
    writer: &Arc<dyn crate::TransportWriter>,
    connection: u64,
    stopping: &mut watch::Receiver<bool>,
) -> Result<(), ()> {
    if *stopping.borrow() {
        return Err(());
    }
    tokio::select! {
        result = write_pending(inner, writer, connection) => result,
        changed = stopping.changed() => {
            let _ = changed;
            Err(())
        }
    }
}

fn note_send_attempt(inner: &Inner) {
    let pending = inner.pending.lock().expect("relay pending lock poisoned");
    for pending in pending.values().filter(|pending| !pending.cancelled) {
        for answer in pending.answers.iter().filter(|answer| answer.active) {
            let attempts = answer.progress.snapshot().attempts;
            let _ = answer.progress.set(SendProgress {
                attempts: attempts + 1,
            });
        }
    }
}

fn discard_cancelled(inner: &Inner) {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .retain(|_, pending| !pending.cancelled);
}

fn disconnect_pending(inner: &Inner, connection: u64) {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .retain(|_, pending| {
            pending
                .answers
                .retain(|answer| answer.active || answer.reply_on != Some(connection));
            if pending.sent_on == connection {
                pending.sent_on = 0;
            }
            pending.cancelled = !pending.answers.iter().any(|answer| answer.active);
            !pending.answers.is_empty()
        });
}

fn has_demand(inner: &Inner) -> bool {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .values()
        .any(|pending| !pending.cancelled)
        || inner
            .requests
            .lock()
            .expect("relay requests lock poisoned")
            .values()
            .any(|request| {
                !request.demands.is_empty()
                    && !matches!(request.progress.state, ReqState::Closed(_))
            })
}

fn has_session_work(inner: &Inner, connection: u64) -> bool {
    inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .values()
        .any(|pending| !pending.cancelled)
        || inner
            .requests
            .lock()
            .expect("relay requests lock poisoned")
            .values()
            .any(|request| {
                !request.demands.is_empty()
                    || (request.demands.is_empty() && request.sent_on == connection)
            })
}

fn disconnect_requests(inner: &Inner) {
    let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
    requests.retain(|_, request| {
        if request.demands.is_empty() {
            return false;
        }
        request.sent_on = 0;
        set_progress(request, ReqProgress::default());
        true
    });
}

async fn write_pending(
    inner: &Inner,
    writer: &Arc<dyn crate::TransportWriter>,
    connection: u64,
) -> Result<(), ()> {
    let events = inner
        .pending
        .lock()
        .expect("relay pending lock poisoned")
        .iter()
        .filter(|(_, pending)| !pending.cancelled && pending.sent_on != connection)
        .map(|(id, pending)| (*id, pending.event.clone()))
        .collect::<Vec<_>>();
    for (id, event) in events {
        writer
            .write(OutboundFrame::Event(event))
            .await
            .map_err(|_| ())?;
        if let Some(pending) = inner
            .pending
            .lock()
            .expect("relay pending lock poisoned")
            .get_mut(&id)
        {
            pending.sent_on = connection;
        }
    }
    let requests = {
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        requests.retain(|_, request| !request.demands.is_empty() || request.sent_on == connection);
        requests
            .iter()
            .filter_map(|(id, request)| {
                if request.demands.is_empty() {
                    Some((id.clone(), None))
                } else if request.sent_on != connection
                    && !matches!(request.progress.state, ReqState::Closed(_))
                {
                    Some((id.clone(), Some(request.filters.clone())))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    for (subscription_id, filters) in requests {
        let closing = filters.is_none();
        let frame = match filters {
            Some(filters) => OutboundFrame::Req {
                subscription_id: subscription_id.clone(),
                filters,
            },
            None => OutboundFrame::Close {
                subscription_id: subscription_id.clone(),
            },
        };
        writer.write(frame).await.map_err(|_| ())?;
        let mut requests = inner.requests.lock().expect("relay requests lock poisoned");
        let Some(request) = requests.get_mut(&subscription_id) else {
            continue;
        };
        if closing && request.demands.is_empty() {
            requests.remove(&subscription_id);
        } else if closing {
            request.sent_on = 0;
            set_progress(request, ReqProgress::default());
        } else {
            request.sent_on = connection;
            if !request.demands.is_empty() && !matches!(request.progress.state, ReqState::Closed(_))
            {
                set_progress(
                    request,
                    ReqProgress {
                        state: ReqState::Active,
                        eose: false,
                    },
                );
            }
        }
    }
    Ok(())
}

fn receive(inner: &Inner, frame: InboundFrame, connection: u64) -> bool {
    match frame {
        InboundFrame::Event { event, .. } if event.verify().is_ok() => emit(inner, event),
        InboundFrame::Eose { subscription_id } => {
            if let Some(request) = inner
                .requests
                .lock()
                .expect("relay requests lock poisoned")
                .get_mut(&subscription_id)
            {
                set_progress(
                    request,
                    ReqProgress {
                        state: ReqState::Active,
                        eose: true,
                    },
                );
            }
        }
        InboundFrame::Closed {
            subscription_id,
            message,
        } => {
            if let Some(request) = inner
                .requests
                .lock()
                .expect("relay requests lock poisoned")
                .get_mut(&subscription_id)
            {
                set_progress(
                    request,
                    ReqProgress {
                        state: ReqState::Closed(message),
                        eose: false,
                    },
                );
            }
        }
        InboundFrame::Ok {
            event_id,
            accepted,
            message,
        } => {
            let pending = inner
                .pending
                .lock()
                .expect("relay pending lock poisoned")
                .remove(&event_id);
            if let Some(pending) = pending {
                let answer = if accepted {
                    Sent::Accepted {
                        message: message.unwrap_or_default(),
                    }
                } else {
                    Sent::Refused {
                        message: message.unwrap_or_default(),
                    }
                };
                for waiter in pending.answers {
                    let _ = waiter.sender.send(answer.clone());
                }
                if accepted {
                    emit(inner, pending.event);
                }
            }
        }
        _ => {}
    }
    has_session_work(inner, connection)
}

fn emit(inner: &Inner, event: NostrEvent) {
    let event: Event = event.into();
    (inner.records)(EventRecord::new(
        Arc::new(event),
        BTreeMap::from([(inner.relay.clone(), Some(Timestamp::now()))]),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BoxFuture, TransportError, TransportSession, TransportWriter};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};
    use tokio::sync::mpsc;

    #[derive(Clone)]
    struct TestTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    struct GateWriter {
        writes: mpsc::UnboundedSender<OutboundFrame>,
        permits: Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<()>>>,
    }

    struct ErrorWriter;

    fn record_sink(records: mpsc::UnboundedSender<EventRecord>) -> RecordSink {
        Arc::new(move |record| {
            let _ = records.send(record);
        })
    }

    fn discarded_records() -> RecordSink {
        Arc::new(|_| {})
    }

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    impl TransportWriter for GateWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let writes = self.writes.clone();
            let permits = Arc::clone(&self.permits);
            Box::pin(async move {
                writes
                    .send(frame)
                    .map_err(|_| TransportError::new("test connection closed"))?;
                permits
                    .lock()
                    .await
                    .recv()
                    .await
                    .ok_or_else(|| TransportError::new("test connection closed"))
            })
        }
    }

    impl TransportWriter for ErrorWriter {
        fn write(&self, _: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            Box::pin(async { Err(TransportError::new("controlled write failure")) })
        }
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("test connection refused"))
            })
        }

        fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
            Box::pin(async { Err(TransportError::new("test transport has no document")) })
        }
    }

    struct DocumentTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
        documents:
            mpsc::UnboundedSender<oneshot::Sender<Result<Option<JsonValue>, TransportError>>>,
    }

    impl Transport for DocumentTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("document test stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("document test refused connection"))
            })
        }

        fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
            let documents = self.documents.clone();
            Box::pin(async move {
                let (completion, result) = oneshot::channel();
                documents
                    .send(completion)
                    .map_err(|_| TransportError::new("document test stopped"))?;
                result
                    .await
                    .map_err(|_| TransportError::new("document test dropped completion"))?
            })
        }
    }

    fn event(content: &str) -> NostrEvent {
        EventBuilder::new(Kind::TextNote, content)
            .finalize(&Keys::generate())
            .unwrap()
    }

    #[tokio::test]
    async fn nip11_is_cached_on_the_relay_without_connecting() {
        let (connects, mut connection_requests) = mpsc::unbounded_channel();
        let (documents, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(DocumentTransport {
                connects,
                documents,
            }),
            discarded_records(),
        );

        let mut document = relay.nip11();
        assert_eq!(*document.snapshot(), None);
        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        request
            .send(Ok(Some(serde_json::json!({"name": "fixture"}))))
            .unwrap();
        document.changed().await.unwrap();
        assert_eq!(
            document.snapshot().as_ref(),
            &Some(Ok(RelayDocument {
                fields: serde_json::json!({"name": "fixture"}),
                self_key: None,
            }))
        );
        assert!(matches!(
            connection_requests.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty)
        ));
    }

    #[tokio::test]
    async fn nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch() {
        let (connects, mut connection_requests) = mpsc::unbounded_channel();
        let (documents, mut document_requests) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(DocumentTransport {
                connects,
                documents,
            }),
            discarded_records(),
        );
        let mut document = relay.nip11();
        let lazy = document_requests.recv().await.unwrap();

        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let first = connection_requests.recv().await.unwrap();
        let (_writes, _incoming, first_session) = session();
        assert!(first.send(first_session).is_ok());
        let refresh = document_requests.recv().await.unwrap();
        refresh
            .send(Ok(Some(serde_json::json!({"name": "connected"}))))
            .unwrap();
        document.changed().await.unwrap();
        lazy.send(Ok(Some(serde_json::json!({"name": "lazy"}))))
            .unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), document.changed())
                .await
                .is_err()
        );
        assert_eq!(
            document
                .snapshot()
                .as_ref()
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .fields,
            serde_json::json!({"name": "connected"})
        );
        drop(request);
    }

    fn session() -> (
        mpsc::UnboundedReceiver<OutboundFrame>,
        mpsc::Sender<Result<InboundFrame, TransportError>>,
        TransportSession,
    ) {
        let (writes, written) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        (
            written,
            incoming,
            TransportSession {
                writer: Arc::new(TestWriter(writes)),
                incoming: received,
                completion: Box::pin(async {}),
            },
        )
    }

    fn gated_session() -> (
        mpsc::UnboundedReceiver<OutboundFrame>,
        mpsc::UnboundedSender<()>,
        mpsc::Sender<Result<InboundFrame, TransportError>>,
        TransportSession,
    ) {
        let (writes, written) = mpsc::unbounded_channel();
        let (permits, permitted) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        (
            written,
            permits,
            incoming,
            TransportSession {
                writer: Arc::new(GateWriter {
                    writes,
                    permits: Arc::new(tokio::sync::Mutex::new(permitted)),
                }),
                incoming: received,
                completion: Box::pin(async {}),
            },
        )
    }

    #[tokio::test]
    async fn send_progress_counts_connections_while_the_send_is_retained() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );

        let send = relay.send(event("count connections"));
        let _connection = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(send.progress().snapshot().attempts, 1);
    }

    #[tokio::test]
    async fn shared_event_sends_keep_independent_attempt_counts() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );

        let event = event("shared event");
        let first = relay.send(event.clone());
        let _connection = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let second = relay.send(event);

        assert_eq!(first.progress().snapshot().attempts, 1);
        assert_eq!(second.progress().snapshot().attempts, 0);
    }

    #[tokio::test]
    async fn shares_demand_reconnects_and_emits_full_records() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, mut received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );

        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );

        let first = event("first");
        let first_send = relay.send(first.clone());
        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (mut writes, incoming, first_session) = session();
        assert!(request.send(first_session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Event(written)) if written.id == first.id)
        );

        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: "read".into(),
                event: first.clone(),
            }))
            .await
            .unwrap();
        let observed = received.recv().await.unwrap();
        assert_eq!(observed.id(), first.id);
        assert_eq!(observed.relays().len(), 1);
        assert!(observed.relays().values().all(Option::is_some));

        let second = event("second");
        let second_send = relay.send(second.clone());
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Event(written)) if written.id == second.id)
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );

        drop(incoming);
        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (mut writes, incoming, second_session) = session();
        assert!(request.send(second_session).is_ok());
        let resent = [writes.recv().await.unwrap(), writes.recv().await.unwrap()]
            .into_iter()
            .map(|frame| match frame {
                OutboundFrame::Event(event) => event.id,
                _ => panic!("relay wrote a non-event"),
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            resent,
            std::collections::BTreeSet::from([first.id, second.id])
        );

        for event in [&first, &second] {
            incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: event.id,
                    accepted: true,
                    message: Some("stored".into()),
                }))
                .await
                .unwrap();
        }
        assert_eq!(
            first_send.await,
            Some(Sent::Accepted {
                message: "stored".into()
            })
        );
        assert_eq!(
            second_send.await,
            Some(Sent::Accepted {
                message: "stored".into()
            })
        );
        let accepted = [
            received.recv().await.unwrap(),
            received.recv().await.unwrap(),
        ];
        assert_eq!(
            accepted
                .into_iter()
                .map(|record| record.id())
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([first.id, second.id])
        );
        drop(incoming);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn released_written_send_receives_an_answer_while_another_demand_keeps_the_socket_open() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, mut received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let demand = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let event = event("late answer");
        let send = relay.send(event.clone());
        let request = requested.recv().await.unwrap();
        let (mut writes, incoming, session) = session();
        assert!(request.send(session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Event(written)) if written.id == event.id)
        );

        drop(send);
        incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();
        assert_eq!(received.recv().await.unwrap().id(), event.id);
        drop(demand);
        drop(incoming);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn released_same_event_reply_ends_on_disconnect_before_another_send_retries() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let event = event("shared late answer");
        let old = relay.send(event.clone());
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, first_session) = session();
        assert!(connect.send(first_session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Event(written)) if written.id == event.id)
        );

        let other = relay.send(event.clone());
        let old_reply = old.release();
        drop(incoming);

        let reconnect = requested.recv().await.unwrap();
        let (mut writes, incoming, second_session) = session();
        assert!(reconnect.send(second_session).is_ok());
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Event(written)) if written.id == event.id)
        );
        incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();

        assert_eq!(
            other.await,
            Some(Sent::Accepted {
                message: "stored".into()
            })
        );
        assert_eq!(old_reply.await, None);
    }

    #[tokio::test]
    async fn request_stays_open_after_eose_and_reports_progress() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let connect = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (mut writes, incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };
        assert_eq!(request.progress().snapshot().state, ReqState::Active);
        incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if request.progress().snapshot().eose {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(matches!(
            request.progress().snapshot().state,
            ReqState::Active
        ));
        drop(request);
    }

    #[tokio::test]
    async fn shutdown_closes_retained_requests_and_leaves_sends_unanswered() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let send = relay.send(event("shutdown"));
        let connect = requested.recv().await.unwrap();
        let (_writes, _incoming, session) = session();
        assert!(connect.send(session).is_ok());

        let mut document = relay.nip11();
        relay.shutdown().await;

        assert_eq!(send.await, None);
        assert!(matches!(
            request.progress().snapshot().state,
            ReqState::Closed(ref message) if message == "fava shut down"
        ));
        let closed = request.progress().snapshot();
        request.filters(vec![Filter::new().kind(Kind::Metadata)]);
        assert_eq!(*request.progress().snapshot(), *closed);
        assert!(request.progress().changes().changed().await.is_err());
        assert_eq!(relay.send(event("after shutdown")).await, None);
        assert!(document.changed().await.is_err());
        assert!(relay.nip11().changed().await.is_err());
    }

    #[tokio::test]
    async fn shutdown_survives_the_idle_check_to_wait_registration_handoff() {
        let (connects, _requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let initial = relay
            .0
            .runtime
            .lock()
            .expect("relay runtime lock poisoned")
            .take()
            .unwrap();
        initial.abort();
        let _ = initial.await;

        let (reached, handoff) = oneshot::channel();
        let (release, continue_wait) = oneshot::channel();
        *relay
            .0
            .before_idle_wait
            .lock()
            .expect("relay idle-wait test hook poisoned") = Some((reached, continue_wait));
        let runtime = tokio::spawn(run(Arc::clone(&relay.0)));
        *relay.0.runtime.lock().expect("relay runtime lock poisoned") = Some(runtime);
        handoff.await.unwrap();

        let shutdown = relay.shutdown();
        release.send(()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), shutdown)
            .await
            .expect("durable stop wakes an idle runtime after the notify handoff");
    }

    #[tokio::test]
    async fn abandoned_shutdown_cancels_a_blocked_write_and_waits_for_physical_completion() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let _request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let session = requested.recv().await.unwrap();
        let (writes, mut written) = mpsc::unbounded_channel();
        let (_permits, permitted) = mpsc::unbounded_channel();
        let (_incoming, received) = mpsc::channel(1);
        let (completion_started, started) = oneshot::channel();
        let (completed, completion) = oneshot::channel();
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(GateWriter {
                        writes,
                        permits: Arc::new(tokio::sync::Mutex::new(permitted)),
                    }),
                    incoming: received,
                    completion: Box::pin(async move {
                        let _ = completion_started.send(());
                        let _ = completion.await;
                    }),
                })
                .is_ok()
        );
        assert!(matches!(
            written.recv().await,
            Some(OutboundFrame::Req { .. })
        ));

        let initiating = relay.shutdown();
        let shutdown = relay.shutdown();
        tokio::pin!(shutdown);
        drop(initiating);
        started.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), &mut shutdown,)
                .await
                .is_err()
        );
        completed.send(()).unwrap();
        shutdown.await;
    }

    #[tokio::test]
    async fn every_acquired_session_completes_after_initial_failure_or_no_work() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let session = requested.recv().await.unwrap();
        let (_incoming, received) = mpsc::channel(1);
        let (failed_completed, failed_completion) = oneshot::channel();
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(ErrorWriter),
                    incoming: received,
                    completion: Box::pin(async move {
                        let _ = failed_completed.send(());
                    }),
                })
                .is_ok()
        );
        failed_completion.await.unwrap();

        let next = requested.recv().await.unwrap();
        drop(request);
        let (writes, _written) = mpsc::unbounded_channel();
        let (_incoming, received) = mpsc::channel(1);
        let (idle_completed, idle_completion) = oneshot::channel();
        assert!(
            next.send(TransportSession {
                writer: Arc::new(TestWriter(writes)),
                incoming: received,
                completion: Box::pin(async move {
                    let _ = idle_completed.send(());
                }),
            })
            .is_ok()
        );
        idle_completion.await.unwrap();
        relay.shutdown().await;
    }

    #[tokio::test]
    async fn shutdown_owns_an_in_flight_document_after_the_first_waiter_is_dropped() {
        let (connects, _connections) = mpsc::unbounded_channel();
        let (documents, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(DocumentTransport {
                connects,
                documents,
            }),
            discarded_records(),
        );
        let mut document = relay.nip11();
        let pending = requested.recv().await.unwrap();

        let initiating = relay.shutdown();
        drop(initiating);
        relay.shutdown().await;

        assert!(
            pending
                .send(Ok(Some(serde_json::json!({"name": "late"}))))
                .is_err()
        );
        assert!(document.changed().await.is_err());
    }

    #[tokio::test]
    async fn refiltering_one_shared_request_keeps_the_other_on_its_old_wire_id() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let first = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let second = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let connect = requested.recv().await.unwrap();
        let (mut writes, _incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let old_id = match writes.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );

        first.filters(vec![Filter::new().kind(Kind::Metadata)]);

        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![Filter::new().kind(Kind::Metadata)])
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );
        drop(second);
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Close { subscription_id }) if subscription_id == old_id)
        );
    }

    #[tokio::test]
    async fn closed_request_is_not_restarted_by_an_unrelated_send() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Closed {
                subscription_id,
                message: "closed".into(),
            }))
            .await
            .unwrap();
        tokio::task::yield_now().await;
        assert!(matches!(
            request.progress().snapshot().state,
            ReqState::Closed(_)
        ));

        let sent = relay.send(event("other work"));
        assert!(matches!(writes.recv().await, Some(OutboundFrame::Event(_))));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), writes.recv())
                .await
                .is_err()
        );
        drop(sent);
    }

    #[tokio::test]
    async fn dropping_the_last_request_writes_close_while_an_event_keeps_the_socket_open() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let connect = requested.recv().await.unwrap();
        let (mut writes, _incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };
        let send = relay.send(event("keeps socket open"));
        assert!(matches!(writes.recv().await, Some(OutboundFrame::Event(_))));
        drop(request);
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Close { subscription_id: closed }) if closed == subscription_id)
        );
        drop(send);
    }

    #[tokio::test]
    async fn refilter_during_a_write_closes_the_written_old_request_then_sends_the_new_one() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let connect = requested.recv().await.unwrap();
        let (mut writes, permits, _incoming, session) = gated_session();
        assert!(connect.send(session).is_ok());
        let old_id = match writes.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };
        request.filters(vec![Filter::new().kind(Kind::Metadata)]);
        permits.send(()).unwrap();
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Close { subscription_id }) if subscription_id == old_id)
        );
        permits.send(()).unwrap();
        assert!(
            matches!(writes.recv().await, Some(OutboundFrame::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![Filter::new().kind(Kind::Metadata)])
        );
        permits.send(()).unwrap();
    }

    #[tokio::test]
    async fn disconnect_resets_active_eose_to_pending() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport { connects });
        let (records, _received) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            transport,
            record_sink(records),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let connect = requested.recv().await.unwrap();
        let (mut writes, incoming, session) = session();
        assert!(connect.send(session).is_ok());
        let subscription_id = match writes.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected REQ, got {frame:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        tokio::task::yield_now().await;
        assert!(request.progress().snapshot().eose);
        drop(incoming);
        requested.recv().await.unwrap();
        assert_eq!(*request.progress().snapshot(), ReqProgress::default());
    }

    #[tokio::test]
    async fn connected_stays_false_while_merely_observed_with_no_demand() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );

        let connected = relay.connected();

        assert!(!*connected.snapshot());
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), requested.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn connected_becomes_true_once_a_session_is_acquired_and_false_only_after_its_physical_completion()
     {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let mut connected = relay.connected();
        assert!(!*connected.snapshot());

        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let session = requested.recv().await.unwrap();
        let (writes, mut written) = mpsc::unbounded_channel();
        let (_incoming, received) = mpsc::channel(1);
        let (completion_started, started) = oneshot::channel();
        let (completed, completion) = oneshot::channel();
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                    completion: Box::pin(async move {
                        let _ = completion_started.send(());
                        let _ = completion.await;
                    }),
                })
                .is_ok()
        );

        connected.changed().await.unwrap();
        assert!(*connected.snapshot());
        assert!(matches!(
            written.recv().await,
            Some(OutboundFrame::Req { .. })
        ));

        drop(request);
        assert!(matches!(
            written.recv().await,
            Some(OutboundFrame::Close { .. })
        ));
        started.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), connected.changed())
                .await
                .is_err(),
            "connected must stay true until the acquired session's physical completion"
        );
        assert!(*connected.snapshot());

        completed.send(()).unwrap();
        connected.changed().await.unwrap();
        assert!(!*connected.snapshot());
    }

    #[tokio::test]
    async fn connected_toggles_true_false_true_across_a_reconnect() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let mut connected = relay.connected();

        let first = requested.recv().await.unwrap();
        let (_writes, incoming, first_session) = session();
        assert!(first.send(first_session).is_ok());
        connected.changed().await.unwrap();
        assert!(*connected.snapshot());

        drop(incoming);
        connected.changed().await.unwrap();
        assert!(!*connected.snapshot());

        let second = requested.recv().await.unwrap();
        let (_writes, _incoming, second_session) = session();
        assert!(second.send(second_session).is_ok());
        connected.changed().await.unwrap();
        assert!(*connected.snapshot());

        drop(request);
    }

    #[tokio::test]
    async fn shutdown_does_not_close_connected_synchronously_and_publishes_false_from_physical_completion()
     {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let relay = Relay::new(
            RelayUrl::parse("wss://relay.example").unwrap(),
            Arc::new(TestTransport { connects }),
            discarded_records(),
        );
        let _request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
        let session = requested.recv().await.unwrap();
        let (writes, mut written) = mpsc::unbounded_channel();
        let (_permits, permitted) = mpsc::unbounded_channel();
        let (_incoming, received) = mpsc::channel(1);
        let (completion_started, started) = oneshot::channel();
        let (completed, completion) = oneshot::channel();
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(GateWriter {
                        writes,
                        permits: Arc::new(tokio::sync::Mutex::new(permitted)),
                    }),
                    incoming: received,
                    completion: Box::pin(async move {
                        let _ = completion_started.send(());
                        let _ = completion.await;
                    }),
                })
                .is_ok()
        );
        assert!(matches!(
            written.recv().await,
            Some(OutboundFrame::Req { .. })
        ));

        let connected = relay.connected();
        assert!(*connected.snapshot());

        let shutdown = relay.shutdown();
        tokio::pin!(shutdown);
        started.await.unwrap();

        // Shutdown admission closes retained REQs synchronously (asserted
        // elsewhere), but must not falsify or close the physical connection
        // fact before the acquired session actually, physically completes.
        assert!(*relay.connected().snapshot());
        assert!(!connected.is_closed());
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), &mut shutdown)
                .await
                .is_err()
        );
        assert!(*connected.snapshot());

        completed.send(()).unwrap();
        shutdown.await;

        assert!(connected.is_closed());
        assert!(!*connected.snapshot());
        assert!(relay.connected().is_closed());
        assert!(!*relay.connected().snapshot());
    }
}
