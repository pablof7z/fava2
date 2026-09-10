//! A connection has one lifetime and one AUTH exchange, independently of the
//! operations retaining it. This module never sees a query or REQ filter.

use super::*;
use std::collections::BTreeSet;
use std::sync::atomic::AtomicUsize;

// A relay's OK identifies only an event, not a delivery episode. Retain a
// bounded history until the physical owner is retired; never recycle an ID on
// that owner. At capacity existing demands remain live, but sends choose a new
// owner. This is bookkeeping, not a relay lifetime timer.
pub(super) const SEND_EPISODE_CAPACITY: usize = 64;
pub(super) const OPERATION_EVENT_CAPACITY: usize = 128;
pub(super) const CONNECTION_EVENT_CAPACITY: usize = 1024;
const HANDOFF_CAPACITY: usize = 128;
const CLEANUP_CAPACITY: usize = 1024;
pub(super) const OVERFLOW_REASON: &str = "relay operation inbound capacity exceeded";

pub(super) async fn wait_overflow(receiver: &mut watch::Receiver<bool>) {
    loop {
        if *receiver.borrow() {
            return;
        }
        if receiver.changed().await.is_err() {
            // Normal claim release also drops the sender. Absence of this
            // owner is not evidence that its buffer ever overflowed.
            std::future::pending::<()>().await;
        }
    }
}

#[derive(Clone)]
pub(super) enum ConnectionNotice {
    Connecting(u64),
    Ready {
        attempt: u64,
    },
    Interrupted {
        attempt: u64,
        stage: RelayOperationStage,
        reason: String,
    },
    AuthenticationPending,
    Authenticated,
    AuthenticationFailed(String),
    AuthenticationRefused(Option<String>),
    Frame {
        frame: InboundFrame,
        buffer: Option<EventBuffer>,
    },
}

#[derive(Clone)]
pub(super) struct EventBuffer {
    _permit: Arc<EventPermit>,
}

struct EventPermit {
    operation: Arc<AtomicUsize>,
    connection: Arc<AtomicUsize>,
}

impl EventBuffer {
    fn acquire(operation: &Arc<AtomicUsize>, connection: &Arc<AtomicUsize>) -> Option<Self> {
        let reserve = |counter: &AtomicUsize, capacity| {
            counter
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                    (count < capacity).then_some(count + 1)
                })
                .is_ok()
        };
        if !reserve(operation, OPERATION_EVENT_CAPACITY) {
            return None;
        }
        if !reserve(connection, CONNECTION_EVENT_CAPACITY) {
            operation.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        Some(Self {
            _permit: Arc::new(EventPermit {
                operation: Arc::clone(operation),
                connection: Arc::clone(connection),
            }),
        })
    }
}

impl Drop for EventPermit {
    fn drop(&mut self) {
        self.operation.fetch_sub(1, Ordering::AcqRel);
        self.connection.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone)]
enum DispatchKey {
    Read(String),
    Send(EventId),
}

impl DispatchKey {
    fn matches(&self, frame: &InboundFrame) -> bool {
        match (self, frame) {
            (
                Self::Read(expected),
                InboundFrame::Event {
                    subscription_id, ..
                }
                | InboundFrame::Eose { subscription_id }
                | InboundFrame::Closed {
                    subscription_id, ..
                },
            ) => expected == subscription_id,
            (Self::Send(expected), InboundFrame::Ok { event_id, .. }) => expected == event_id,
            _ => false,
        }
    }
}

struct Demand {
    key: DispatchKey,
    notices: mpsc::Sender<ConnectionNotice>,
    overflow: watch::Sender<bool>,
    buffered_events: Arc<AtomicUsize>,
    overflowed: bool,
}

struct ConnectionState {
    demands: BTreeMap<OperationId, Demand>,
    send_episodes: BTreeSet<EventId>,
    current: ConnectionNotice,
    authentication: Option<ConnectionNotice>,
    cleanup: VecDeque<(OperationId, OutboundFrame)>,
    accepting: bool,
    reset_required: bool,
}

struct Connection {
    relay: RelayUrl,
    required_account: Option<PublicKey>,
    state: Mutex<ConnectionState>,
    changed: watch::Sender<u64>,
    writes: mpsc::Sender<WriteDemand>,
    buffered_events: Arc<AtomicUsize>,
}

struct WriteDemand {
    operation: OperationId,
    attempt: u64,
    frame: OutboundFrame,
    completion: oneshot::Sender<Result<(), TransportError>>,
}

struct PendingWrite {
    future: BoxFuture<Result<(), TransportError>>,
    completion: oneshot::Sender<Result<(), TransportError>>,
    started: bool,
}

pub(super) struct ConnectionRegistry {
    share_non_authenticating: bool,
    connections: Mutex<Vec<Weak<Connection>>>,
}

impl ConnectionRegistry {
    pub(super) fn new(share_non_authenticating: bool) -> Self {
        Self {
            share_non_authenticating,
            connections: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn read(
        &self,
        runtime: Arc<Runtime>,
        relay: RelayUrl,
        id: OperationId,
    ) -> ConnectionClaim {
        self.acquire(
            runtime,
            relay,
            id,
            DispatchKey::Read(format!("fava-{}", id.get())),
            None,
        )
    }

    pub(super) fn send(
        &self,
        runtime: Arc<Runtime>,
        relay: RelayUrl,
        id: OperationId,
        event: EventId,
        account: PublicKey,
    ) -> ConnectionClaim {
        self.acquire(runtime, relay, id, DispatchKey::Send(event), Some(account))
    }

    fn acquire(
        &self,
        runtime: Arc<Runtime>,
        relay: RelayUrl,
        id: OperationId,
        key: DispatchKey,
        required_account: Option<PublicKey>,
    ) -> ConnectionClaim {
        let (notices, incoming) = mpsc::channel(HANDOFF_CAPACITY);
        let (overflow, overflowed) = watch::channel(false);
        let mut registry = self
            .connections
            .lock()
            .expect("connection registry poisoned");
        registry.retain(|connection| connection.strong_count() != 0);
        if self.share_non_authenticating {
            for connection in registry.iter().filter_map(Weak::upgrade) {
                if connection.relay == relay
                    && connection.admit(id, key.clone(), notices.clone(), overflow.clone())
                {
                    drop(registry);
                    connection.wake();
                    return ConnectionClaim::new(connection, id, incoming, overflowed);
                }
            }
        }
        let (changed, changes) = watch::channel(0);
        let (writes, write_rx) = mpsc::channel(HANDOFF_CAPACITY);
        let connection = Arc::new(Connection {
            relay,
            required_account: if self.share_non_authenticating {
                None
            } else {
                required_account
            },
            state: Mutex::new(ConnectionState {
                demands: BTreeMap::new(),
                send_episodes: BTreeSet::new(),
                current: ConnectionNotice::Connecting(1),
                authentication: None,
                cleanup: VecDeque::new(),
                accepting: true,
                reset_required: false,
            }),
            changed,
            writes,
            buffered_events: Arc::new(AtomicUsize::new(0)),
        });
        assert!(connection.admit(id, key, notices, overflow));
        registry.push(Arc::downgrade(&connection));
        drop(registry);
        runtime.tasks.spawn(run_connection(
            Arc::clone(&runtime),
            Arc::clone(&connection),
            changes,
            write_rx,
        ));
        ConnectionClaim::new(connection, id, incoming, overflowed)
    }
}

impl Connection {
    fn admit(
        &self,
        id: OperationId,
        key: DispatchKey,
        notices: mpsc::Sender<ConnectionNotice>,
        overflow: watch::Sender<bool>,
    ) -> bool {
        let mut state = self.state.lock().expect("connection state poisoned");
        if !state.accepting {
            return false;
        }
        if let DispatchKey::Send(event) = &key {
            if state.send_episodes.len() == SEND_EPISODE_CAPACITY
                || state.send_episodes.contains(event)
            {
                return false;
            }
            state.send_episodes.insert(*event);
        }
        // The inbox is private and unpolled until this function returns. Install
        // the demand before exposing the connection's current state to it.
        state.demands.insert(
            id,
            Demand {
                key,
                notices: notices.clone(),
                overflow,
                buffered_events: Arc::new(AtomicUsize::new(0)),
                overflowed: false,
            },
        );
        let _ = notices.try_send(state.current.clone());
        if let Some(authentication) = &state.authentication {
            let _ = notices.try_send(authentication.clone());
        }
        drop(state);
        true
    }

    fn wake(&self) {
        self.changed.send_modify(|revision| *revision += 1);
    }

    fn needed(&self) -> bool {
        let mut state = self.state.lock().expect("connection state poisoned");
        if state.demands.is_empty() {
            // Retiring and refusing new claims is one transition. A late
            // connect completion cannot resurrect a claim-free owner.
            state.accepting = false;
            false
        } else {
            true
        }
    }

    fn publish(&self, notice: ConnectionNotice) {
        let recipients = {
            let mut state = self.state.lock().expect("connection state poisoned");
            match &notice {
                ConnectionNotice::AuthenticationPending | ConnectionNotice::Authenticated => {
                    state.authentication = Some(notice.clone());
                }
                ConnectionNotice::AuthenticationFailed(_)
                | ConnectionNotice::AuthenticationRefused(_) => {
                    state.accepting = false;
                    state.current = notice.clone();
                }
                ConnectionNotice::Connecting(_) | ConnectionNotice::Interrupted { .. } => {
                    state.authentication = None;
                    state.current = notice.clone();
                }
                _ => state.current = notice.clone(),
            }
            state
                .demands
                .iter()
                .filter(|(_, demand)| !demand.overflowed)
                .map(|(id, demand)| (*id, demand.notices.clone()))
                .collect::<Vec<_>>()
        };
        for (id, recipient) in recipients {
            if recipient.try_send(notice.clone()).is_err() {
                self.overflow(id);
            }
        }
    }

    fn dispatch(&self, frame: InboundFrame) {
        let recipients = self
            .state
            .lock()
            .expect("connection state poisoned")
            .demands
            .iter()
            .filter(|(_, demand)| !demand.overflowed && demand.key.matches(&frame))
            .map(|(id, demand)| {
                (
                    *id,
                    demand.notices.clone(),
                    Arc::clone(&demand.buffered_events),
                )
            })
            .collect::<Vec<_>>();
        for (id, recipient, buffered) in recipients {
            let buffer = if matches!(frame, InboundFrame::Event { .. }) {
                let Some(buffer) = EventBuffer::acquire(&buffered, &self.buffered_events) else {
                    self.overflow(id);
                    continue;
                };
                Some(buffer)
            } else {
                None
            };
            if recipient
                .try_send(ConnectionNotice::Frame {
                    frame: frame.clone(),
                    buffer,
                })
                .is_err()
            {
                self.overflow(id);
            }
        }
    }

    fn remove(&self, id: OperationId, finalizer: Option<OutboundFrame>) -> Option<Demand> {
        let mut state = self.state.lock().expect("connection state poisoned");
        let removed = state.demands.remove(&id);
        if let Some(finalizer) = finalizer.filter(|_| removed.is_some()) {
            if state.cleanup.len() == CLEANUP_CAPACITY {
                state.cleanup.clear();
                state.reset_required = true;
            } else {
                state.cleanup.push_back((id, finalizer));
            }
        }
        if state.demands.is_empty() {
            state.accepting = false;
        }
        removed
    }

    fn overflow(&self, id: OperationId) {
        let signal = {
            let mut state = self.state.lock().expect("connection state poisoned");
            state.demands.get_mut(&id).map(|demand| {
                demand.overflowed = true;
                demand.overflow.clone()
            })
        };
        if let Some(signal) = signal {
            signal.send_replace(true);
        }
    }
}

pub(super) struct ConnectionClaim {
    connection: Arc<Connection>,
    registration: Arc<ConnectionRegistration>,
    pub(super) incoming: mpsc::Receiver<ConnectionNotice>,
    pub(super) overflowed: watch::Receiver<bool>,
}

impl ConnectionClaim {
    fn new(
        connection: Arc<Connection>,
        id: OperationId,
        incoming: mpsc::Receiver<ConnectionNotice>,
        overflowed: watch::Receiver<bool>,
    ) -> Self {
        let registration = Arc::new(ConnectionRegistration {
            connection: Arc::downgrade(&connection),
            id,
            released: AtomicBool::new(false),
        });
        Self {
            connection,
            registration,
            incoming,
            overflowed,
        }
    }

    pub(super) fn registration(&self) -> Arc<ConnectionRegistration> {
        Arc::clone(&self.registration)
    }

    pub(super) fn write(
        &self,
        attempt: u64,
        frame: OutboundFrame,
    ) -> BoxFuture<Result<(), TransportError>> {
        let writes = self.connection.writes.clone();
        let operation = self.registration.id;
        Box::pin(async move {
            let (completion, result) = oneshot::channel();
            writes
                .send(WriteDemand {
                    operation,
                    attempt,
                    frame,
                    completion,
                })
                .await
                .map_err(|_| TransportError::new("connection owner ended"))?;
            result
                .await
                .map_err(|_| TransportError::new("connection attempt ended"))?
        })
    }
}

impl Drop for ConnectionClaim {
    fn drop(&mut self) {
        self.registration.release();
    }
}

pub(super) struct ConnectionRegistration {
    connection: Weak<Connection>,
    id: OperationId,
    released: AtomicBool,
}

impl ConnectionRegistration {
    pub(super) fn release(&self) {
        self.release_with(None);
    }

    pub(super) fn release_with(&self, finalizer: Option<OutboundFrame>) {
        if self.released.swap(true, Ordering::AcqRel) {
            return;
        }
        let Some(connection) = self.connection.upgrade() else {
            return;
        };
        drop(connection.remove(self.id, finalizer));
        connection.wake();
    }
}

async fn run_connection(
    runtime: Arc<Runtime>,
    connection: Arc<Connection>,
    mut changes: watch::Receiver<u64>,
    mut write_demands: mpsc::Receiver<WriteDemand>,
) {
    let mut attempt = 0;
    'attempts: loop {
        if !connection.needed() {
            return;
        }
        attempt += 1;
        // Finalizers belong to the physical session where their operation
        // could have written; disconnected sessions retain no wire state.
        {
            let mut state = connection.state.lock().expect("connection state poisoned");
            state.cleanup.clear();
            state.reset_required = false;
        }
        if attempt > 1 {
            connection.publish(ConnectionNotice::Connecting(attempt));
        }
        let connect = runtime.transport.connect(connection.relay.clone());
        tokio::pin!(connect);
        let connected = loop {
            tokio::select! {
                biased;
                _ = changes.changed() => if !connection.needed() { return; },
                result = &mut connect => break result,
            }
        };
        let mut session = match connected {
            Ok(session) => session,
            Err(error) => {
                connection.publish(ConnectionNotice::Interrupted {
                    attempt,
                    stage: RelayOperationStage::Connecting,
                    reason: error.to_string(),
                });
                if connection_retry(&connection, &mut changes, attempt).await {
                    continue;
                }
                return;
            }
        };
        if !connection.needed() {
            session.writer.close().await;
            return;
        }
        connection.publish(ConnectionNotice::Ready { attempt });
        let mut authentication: Option<BoxFuture<Result<Event, String>>> = None;
        let mut authentication_write: Option<BoxFuture<Result<(), TransportError>>> = None;
        let mut awaiting_auth_ok = None;
        let mut cleanup_write: Option<BoxFuture<Result<(), TransportError>>> = None;
        let mut writes = BTreeMap::<OperationId, PendingWrite>::new();
        let interruption = loop {
            if !connection.needed() {
                drop(authentication.take());
                drop(authentication_write.take());
                drop(cleanup_write.take());
                writes.clear();
                session.writer.close().await;
                return;
            }
            if std::mem::take(
                &mut connection
                    .state
                    .lock()
                    .expect("connection state poisoned")
                    .reset_required,
            ) {
                break (
                    RelayOperationStage::Writing,
                    "relay cleanup backlog capacity exceeded".into(),
                );
            }
            if cleanup_write.is_none() {
                let cleanup = {
                    let mut state = connection.state.lock().expect("connection state poisoned");
                    let eligible = state
                        .cleanup
                        .iter()
                        .position(|(id, _)| !writes.contains_key(id));
                    eligible.and_then(|index| state.cleanup.remove(index))
                };
                if let Some((_, frame)) = cleanup {
                    cleanup_write = Some(session.writer.write(frame));
                }
            }
            tokio::select! {
                _ = changes.changed() => {
                    let (active, finalized) = {
                        let state = connection.state.lock().expect("connection state poisoned");
                        (state.demands.keys().copied().collect::<BTreeSet<_>>(),
                         state.cleanup.iter().map(|(id, _)| *id).collect::<BTreeSet<_>>())
                    };
                    // An owner-supplied finalizer follows an already-started
                    // write. Connectivity neither chooses nor interprets it.
                    writes.retain(|id, write| active.contains(id) || (write.started && finalized.contains(id)));
                },
                result = async { authentication.as_mut().expect("guarded authentication").await }, if authentication.is_some() => {
                    authentication = None;
                    match result {
                        Ok(event) => {
                            // Identity becomes authoritative before any AUTH bytes
                            // can reach the relay, including a synchronous ACK.
                            awaiting_auth_ok = Some(event.id);
                            authentication_write = Some(session.writer.write(OutboundFrame::Auth { event }));
                        }
                        Err(reason) => {
                            connection.publish(ConnectionNotice::AuthenticationFailed(reason));
                            session.writer.close().await;
                            return;
                        }
                    }
                }
                result = async { authentication_write.as_mut().expect("guarded AUTH write").await }, if authentication_write.is_some() => {
                    authentication_write = None;
                    if let Err(error) = result { break (RelayOperationStage::Writing, error.to_string()); }
                }
                result = async { cleanup_write.as_mut().expect("guarded cleanup write").await }, if cleanup_write.is_some() => {
                    cleanup_write = None;
                    if let Err(error) = result { break (RelayOperationStage::Writing, error.to_string()); }
                }
                result = std::future::poll_fn(|context| {
                    for (id, write) in &mut writes {
                        write.started = true;
                        if let std::task::Poll::Ready(result) = write.future.as_mut().poll(context) {
                            return std::task::Poll::Ready((*id, result));
                        }
                    }
                    std::task::Poll::Pending
                }), if !writes.is_empty() => {
                    let (id, result) = result;
                    let failed = result.as_ref().err().map(ToString::to_string);
                    let write = writes.remove(&id).expect("completed write remains registered");
                    let _ = write.completion.send(result);
                    if let Some(reason) = failed { break (RelayOperationStage::Writing, reason); }
                }
                Some(write) = write_demands.recv(), if writes.len() < HANDOFF_CAPACITY => {
                    let admitted = write.attempt == attempt
                        && connection.state.lock().expect("connection state poisoned").demands.get(&write.operation).is_some_and(|demand| !demand.overflowed);
                    if admitted && !write.completion.is_closed() && !writes.contains_key(&write.operation) {
                        let writer = Arc::clone(&session.writer);
                        writes.insert(write.operation, PendingWrite {
                            // Do not call an injected writer before first poll;
                            // implementations may start effects in write().
                            future: Box::pin(async move { writer.write(write.frame).await }), completion: write.completion,
                            started: false,
                        });
                    } else {
                        let _ = write.completion.send(Err(TransportError::new("write demand is no longer current")));
                    }
                }
                incoming = session.incoming.recv() => match incoming {
                    Some(Ok(InboundFrame::Auth { challenge })) => {
                        drop(authentication_write.take());
                        awaiting_auth_ok = None;
                        connection.publish(ConnectionNotice::AuthenticationPending);
                        authentication = Some(Box::pin(prepare_authentication(Arc::clone(&runtime), connection.relay.clone(), attempt, challenge, connection.required_account)));
                    }
                    Some(Ok(InboundFrame::Ok { event_id, accepted, message })) if awaiting_auth_ok == Some(event_id) => {
                        awaiting_auth_ok = None;
                        drop(authentication_write.take());
                        if accepted { connection.publish(ConnectionNotice::Authenticated); }
                        else {
                            drop(authentication.take());
                            connection.publish(ConnectionNotice::AuthenticationRefused(message));
                            session.writer.close().await;
                            return;
                        }
                    }
                    Some(Ok(frame)) => connection.dispatch(frame),
                    Some(Err(error)) => break (RelayOperationStage::Receiving, error.to_string()),
                    None => break (RelayOperationStage::Receiving, "connection ended".into()),
                }
            }
        };
        drop(authentication);
        drop(authentication_write);
        drop(cleanup_write);
        drop(writes);
        connection.publish(ConnectionNotice::Interrupted {
            attempt,
            stage: interruption.0,
            reason: interruption.1,
        });
        session.writer.close().await;
        if !connection_retry(&connection, &mut changes, attempt).await {
            return;
        }
        continue 'attempts;
    }
}

async fn connection_retry(
    connection: &Connection,
    changes: &mut watch::Receiver<u64>,
    attempt: u64,
) -> bool {
    let factor = 1_u64 << attempt.min(5);
    let delay = tokio::time::sleep(Duration::from_millis((100 * factor).min(5_000)));
    tokio::pin!(delay);
    loop {
        if !connection.needed() {
            return false;
        }
        tokio::select! {
            biased;
            _ = changes.changed() => {},
            _ = &mut delay => return connection.needed(),
        }
    }
}
