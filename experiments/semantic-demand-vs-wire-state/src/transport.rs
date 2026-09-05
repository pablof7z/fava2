//! Deterministic fake transport for the experiment.
//!
//! [`ConnectionId`] and [`ReqId`] are the wire-identity types for this
//! experiment. They are defined here because the transport is what creates
//! connections; Relays stores and uses them, but does not invent them.
//!
//! [`FakeTransport`] is cheaply cloneable — all clones share state via
//! `Rc<RefCell<...>>`. This is single-threaded; the experiment is deterministic
//! with no concurrent threads.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use crate::demand::{Filter, RelayUrl, SignedEvent};

// ── FakeClock ─────────────────────────────────────────────────────────────────

/// Monotonic fake clock. Cloning shares the same underlying counter.
///
/// Relays uses this to measure backoff deadlines in real time-units rather than
/// in call-count units. The caller cannot circumvent a backoff by calling
/// `run()` repeatedly; the clock must actually advance.
#[derive(Clone)]
pub struct FakeClock(Rc<RefCell<u64>>);

impl FakeClock {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(0)))
    }

    /// Current clock value.
    pub fn now(&self) -> u64 {
        *self.0.borrow()
    }

    /// Advance the clock by `by` ticks (simulates elapsed real time).
    pub fn advance(&self, by: u64) {
        *self.0.borrow_mut() += by;
    }
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::new()
    }
}

/// Physical connection identity. Created once per socket opening; never reused.
///
/// Reconnecting creates a new `ConnectionId`; old-connection results qualified
/// by a stale `ConnectionId` settle nothing on current work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId(pub u64);

impl std::fmt::Display for ConnectionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "conn-{}", self.0)
    }
}

/// Wire subscription identity sent in `REQ` and `CLOSE`.
///
/// One immutable `ReqId` per handed-off replay attempt. A fresh Relays owner
/// creates new `ReqId` values; old `ReqId`-qualified `EOSE` and `CLOSED`
/// results cannot settle work on the replacement.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReqId(pub String);

impl std::fmt::Display for ReqId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Frame sent from `Relays` toward the relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutboundFrame {
    Req { req_id: ReqId, filter: Filter },
    Event { event: SignedEvent },
    Close { req_id: ReqId },
}

impl std::fmt::Display for OutboundFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OutboundFrame::Req { req_id, filter } => {
                write!(f, "REQ {req_id} kinds={:?}", filter.kinds)
            }
            OutboundFrame::Event { event } => write!(f, "EVENT {}", event.id),
            OutboundFrame::Close { req_id } => write!(f, "CLOSE {req_id}"),
        }
    }
}

/// Frame received by `Relays` from the relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InboundFrame {
    Eose { req_id: ReqId },
    Ok { event_id: String, accepted: bool, message: String },
}

impl std::fmt::Display for InboundFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InboundFrame::Eose { req_id } => write!(f, "EOSE {req_id}"),
            InboundFrame::Ok { event_id, accepted, .. } => {
                write!(f, "OK {} {accepted}", event_id)
            }
        }
    }
}

/// Log entry for a sent frame.
#[derive(Clone, Debug)]
pub struct SentRecord {
    pub conn_id: ConnectionId,
    pub frame: OutboundFrame,
}

impl std::fmt::Display for SentRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} → {}", self.conn_id, self.frame)
    }
}

/// Log entry for a connection opening.
#[derive(Clone, Debug)]
pub struct ConnectionRecord {
    pub conn_id: ConnectionId,
    pub relay: RelayUrl,
}

impl std::fmt::Display for ConnectionRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "opened {} to {}", self.conn_id, self.relay)
    }
}

struct TransportInner {
    online: bool,
    next_conn_id: u64,
    /// Pending inbound frames per connection, ready to be consumed by Relays.
    pending: HashMap<ConnectionId, VecDeque<InboundFrame>>,
    /// Held inbound frames per connection, waiting for the test to release.
    held: HashMap<ConnectionId, Vec<InboundFrame>>,
    /// Connections currently in holding mode.
    holding: HashSet<ConnectionId>,
    /// Disconnect notifications waiting to be consumed by Relays via `take_disconnected`.
    disconnected: Vec<ConnectionId>,
    sent_log: Vec<SentRecord>,
    connection_log: Vec<ConnectionRecord>,
}

/// Deterministic fake transport. Cloning shares the same underlying state.
///
/// # Test control
/// - [`set_online`][Self::set_online] — bring transport online or offline
/// - [`hold`][Self::hold] / [`release_held`][Self::release_held] — hold and
///   release inbound frames for deterministic delivery ordering
/// - [`deliver`][Self::deliver] — inject an inbound frame
///
/// # Relays API
/// - [`connect`][Self::connect] — attempt to open a connection
/// - [`send`][Self::send] — record a sent outbound frame
/// - [`take_pending`][Self::take_pending] — drain pending inbound frames
#[derive(Clone)]
pub struct FakeTransport(Rc<RefCell<TransportInner>>);

impl FakeTransport {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(TransportInner {
            online: false,
            next_conn_id: 0,
            pending: HashMap::new(),
            held: HashMap::new(),
            holding: HashSet::new(),
            disconnected: Vec::new(),
            sent_log: Vec::new(),
            connection_log: Vec::new(),
        })))
    }

    // ── Test control ──────────────────────────────────────────────────────────

    /// Set the transport online or offline. Does not close existing connections.
    pub fn set_online(&self, online: bool) {
        self.0.borrow_mut().online = online;
    }

    /// Signal that `conn_id` has been lost.
    ///
    /// Enqueues a disconnect notification for Relays to consume via
    /// `take_disconnected`. This is a test-control operation: the transport
    /// itself does not perform any cleanup — Relays handles the wire state
    /// reset when it next calls `take_disconnected`.
    pub fn disconnect(&self, conn_id: ConnectionId) {
        self.0.borrow_mut().disconnected.push(conn_id);
    }

    /// Begin holding inbound frames for `conn_id`. Subsequent `deliver` calls
    /// go to the held buffer until `release_held` is called.
    pub fn hold(&self, conn_id: ConnectionId) {
        self.0.borrow_mut().holding.insert(conn_id);
    }

    /// Release held frames for `conn_id` into the pending queue.
    pub fn release_held(&self, conn_id: ConnectionId) {
        let mut inner = self.0.borrow_mut();
        inner.holding.remove(&conn_id);
        if let Some(held) = inner.held.remove(&conn_id) {
            let pending = inner.pending.entry(conn_id).or_default();
            for frame in held {
                pending.push_back(frame);
            }
        }
    }

    /// Deliver an inbound frame to `conn_id`.
    /// Goes to the held buffer when holding is active; otherwise to pending.
    pub fn deliver(&self, conn_id: ConnectionId, frame: InboundFrame) {
        let mut inner = self.0.borrow_mut();
        if inner.holding.contains(&conn_id) {
            inner.held.entry(conn_id).or_default().push(frame);
        } else {
            inner.pending.entry(conn_id).or_default().push_back(frame);
        }
    }

    // ── Relays API ────────────────────────────────────────────────────────────

    /// Drain all pending disconnect notifications.
    ///
    /// Called by Relays at the start of each `tick` to detect connection loss
    /// before reconciling demand. This is the mechanism by which Relays learns
    /// about connectivity changes without the caller needing to drive recovery.
    pub fn take_disconnected(&self) -> Vec<ConnectionId> {
        std::mem::take(&mut self.0.borrow_mut().disconnected)
    }

    /// Attempt to open a connection to `relay`.
    /// Returns a new [`ConnectionId`] if online, `None` if offline.
    /// Each successful call creates a unique `ConnectionId`; none are reused.
    pub fn connect(&self, relay: &RelayUrl) -> Option<ConnectionId> {
        let mut inner = self.0.borrow_mut();
        if !inner.online {
            return None;
        }
        let id = ConnectionId(inner.next_conn_id);
        inner.next_conn_id += 1;
        inner
            .connection_log
            .push(ConnectionRecord { conn_id: id, relay: relay.clone() });
        Some(id)
    }

    /// Record a sent outbound frame in the log.
    pub fn send(&self, conn_id: ConnectionId, frame: OutboundFrame) {
        self.0
            .borrow_mut()
            .sent_log
            .push(SentRecord { conn_id, frame });
    }

    /// Drain all pending inbound frames for `conn_id`.
    pub fn take_pending(&self, conn_id: ConnectionId) -> Vec<InboundFrame> {
        self.0
            .borrow_mut()
            .pending
            .remove(&conn_id)
            .map(|q| q.into_iter().collect())
            .unwrap_or_default()
    }

    // ── Observation ───────────────────────────────────────────────────────────

    pub fn sent_log(&self) -> Vec<SentRecord> {
        self.0.borrow().sent_log.clone()
    }

    pub fn connection_log(&self) -> Vec<ConnectionRecord> {
        self.0.borrow().connection_log.clone()
    }

    /// Number of successful connection openings recorded.
    pub fn connection_attempt_count(&self) -> usize {
        self.0.borrow().connection_log.len()
    }

    /// Number of `CLOSE` frames across all connections.
    pub fn close_frame_count(&self) -> usize {
        self.0
            .borrow()
            .sent_log
            .iter()
            .filter(|r| matches!(r.frame, OutboundFrame::Close { .. }))
            .count()
    }
}
