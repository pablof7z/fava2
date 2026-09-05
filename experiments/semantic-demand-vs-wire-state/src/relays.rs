//! Wire-state owner.
//!
//! `Relays` is the sole owner of `ConnectionId`, `ReqId`, wire phases, backoff
//! state, and transport errors. It derives every connection, `REQ`, `CLOSE`,
//! and `EVENT` attempt from the current `Subscriptions` and `Publications`
//! demand levels.
//!
//! # Relays-owned scheduling loop
//!
//! [`Relays::run_loop`] drives all pending work to completion in one sweep:
//!
//! 1. **Disconnect detection** — drains `transport.take_disconnected()` and
//!    resets in-flight wire work. No caller action required.
//! 2. **Demand reconciliation** — removes gone demands, adds new ones, opens
//!    connections (respecting Relays-owned clock-based backoff), advances
//!    waiting reads and sends.
//! 3. **Inbound drain** — processes pending frames from open connections and
//!    updates wire send phases. Settled outcomes are NOT written to any
//!    Publications data structure here; they are published through Relays' own
//!    public state via [`settled_outcomes`][Relays::settled_outcomes].
//!
//! # Outcome signal — no write into Publications
//!
//! Relays does **not** hold a reference into Publications' data. When a wire OK
//! is received, Relays updates its own wire send phase to `Ended`. The settled
//! outcomes are then readable via [`settled_outcomes`], which World passes to
//! [`Publications::commit_outcomes`][crate::demand::Publications::commit_outcomes].
//! Publications owns the decision of when to commit; Relays only signals.
//!
//! # Relays-owned backoff
//!
//! Backoff deadlines are measured in [`FakeClock`] ticks — real time units,
//! not call-count units. Calling `run_loop` repeatedly without advancing the
//! clock cannot skip a backoff.
//!
//! # Annotated wire log
//!
//! [`WireLog`] is shared across Relays instances via `Rc`. Passing the same
//! `WireLog` to successive `Relays::new` calls accumulates the complete trace
//! across all resets.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use crate::demand::{
    ContributorId, DeliveryOutcome, DemandKey, EventId, Filter, PublicationId,
    Publications, RelayUrl, SignedEvent, Subscriptions,
};
use crate::transport::{ConnectionId, FakeClock, FakeTransport, InboundFrame, OutboundFrame, ReqId};

/// Backoff duration in [`FakeClock`] ticks after a failed connect attempt.
pub const BACKOFF_DURATION: u64 = 3;

// ── Wire phases ───────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireReadPhase {
    WaitingForConnection,
    BeforeEose { req_id: ReqId, connection: ConnectionId },
    Live { req_id: ReqId, connection: ConnectionId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireSendPhase {
    WaitingForConnection,
    AwaitingOk { connection: ConnectionId },
    Ended(WireSendEnd),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireSendEnd {
    Accepted,
    Refused(String),
}

// ── Annotated frame log ───────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub enum AnnotatedFrame {
    Req {
        conn_id: ConnectionId,
        req_id: ReqId,
        demand_key: DemandKey,
        contributors: BTreeSet<ContributorId>,
    },
    Event { conn_id: ConnectionId, event_id: String, pub_ids: Vec<PublicationId> },
    Close { conn_id: ConnectionId, req_id: ReqId, demand_key: DemandKey },
}

impl std::fmt::Display for AnnotatedFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnnotatedFrame::Req { conn_id, req_id, demand_key, contributors } => write!(
                f,
                "{conn_id} → REQ {req_id}  demand={demand_key:?}  contributors={contributors:?}"
            ),
            AnnotatedFrame::Event { conn_id, event_id, pub_ids } => {
                write!(f, "{conn_id} → EVENT {event_id}  pub_ids={pub_ids:?}")
            }
            AnnotatedFrame::Close { conn_id, req_id, demand_key } => {
                write!(f, "{conn_id} → CLOSE {req_id}  demand={demand_key:?}")
            }
        }
    }
}

// ── WireLog ───────────────────────────────────────────────────────────────────

/// Shared annotated wire log. All clones share the same buffer.
///
/// Passing the same `WireLog` to successive `Relays::new` calls accumulates
/// the complete trace across resets — no history is lost on drop.
#[derive(Clone)]
pub struct WireLog(Rc<RefCell<Vec<AnnotatedFrame>>>);

impl WireLog {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(Vec::new())))
    }

    pub fn snapshot(&self) -> Vec<AnnotatedFrame> {
        self.0.borrow().clone()
    }

    fn push(&self, frame: AnnotatedFrame) {
        self.0.borrow_mut().push(frame);
    }
}

impl Default for WireLog {
    fn default() -> Self {
        Self::new()
    }
}

// ── Internal records ──────────────────────────────────────────────────────────

struct WireRead {
    relay: RelayUrl,
    filter: Filter,
    phase: WireReadPhase,
}

type WireSendKey = (RelayUrl, EventId);

struct WireSend {
    relay: RelayUrl,
    event: SignedEvent,
    pub_ids: Vec<PublicationId>,
    phase: WireSendPhase,
}

enum ConnectionPhase {
    Open,
    #[allow(dead_code)]
    Ended { reason: String },
}

struct ConnectionRecord {
    id: ConnectionId,
    phase: ConnectionPhase,
}

// ── Relays ────────────────────────────────────────────────────────────────────

pub struct Relays {
    transport: FakeTransport,
    clock: FakeClock,
    wire_log: WireLog,
    next_req_id: u64,
    /// Per-relay backoff deadline in clock ticks. Cleared on successful connect.
    relay_backoff: HashMap<RelayUrl, u64>,
    connections: HashMap<RelayUrl, ConnectionRecord>,
    wire_reads: HashMap<DemandKey, WireRead>,
    wire_sends: HashMap<WireSendKey, WireSend>,
}

impl Relays {
    /// Create a fresh wire-state owner.
    ///
    /// Relays holds **no** reference into Publications' data. Settled outcomes
    /// are published through [`settled_outcomes`][Self::settled_outcomes].
    ///
    /// - `wire_log`: pass the same instance across resets to accumulate the
    ///   complete annotated trace.
    /// - `clock`: pass the same instance across resets so backoff deadlines
    ///   remain comparable.
    pub fn new(transport: FakeTransport, clock: FakeClock, wire_log: WireLog) -> Self {
        Self {
            transport,
            clock,
            wire_log,
            next_req_id: 0,
            relay_backoff: HashMap::new(),
            connections: HashMap::new(),
            wire_reads: HashMap::new(),
            wire_sends: HashMap::new(),
        }
    }

    /// Relays-owned scheduling loop.
    ///
    /// Drives all pending work to completion in one sweep:
    ///
    /// 1. Disconnect detection — autonomous; no caller action needed.
    /// 2. Demand reconciliation — clock-based backoff prevents premature retry.
    /// 3. Inbound drain — processes frames; updates wire send phases to `Ended`.
    ///    Settled outcomes are NOT written to Publications here; they are
    ///    published through [`settled_outcomes`][Self::settled_outcomes] instead.
    ///
    /// After this call, read [`settled_outcomes`][Self::settled_outcomes] and pass
    /// the result to [`Publications::commit_outcomes`][crate::demand::Publications::commit_outcomes]
    /// to durably commit them. Publications owns that decision.
    pub fn run_loop(&mut self, subscriptions: &Subscriptions, publications: &Publications) {
        // 1. Disconnect detection — Relays-owned; caller never drives recovery.
        for conn_id in self.transport.take_disconnected() {
            self.handle_disconnected_conn(conn_id);
        }

        // 2. Demand reconciliation — backoff checked against clock, not call-count.
        //    Uses Publications' committed outcomes (via send_demand) to exclude
        //    already-committed pub_ids from active send demand.
        self.reconcile(subscriptions, publications);

        // 3. Inbound drain — updates Relays' own wire state.
        //    Settled outcomes are published via settled_outcomes(), not written here.
        self.drain_inbound();
    }

    // ── Internal: disconnect ──────────────────────────────────────────────────

    fn handle_disconnected_conn(&mut self, conn_id: ConnectionId) {
        let mut found = false;
        for rec in self.connections.values_mut() {
            if rec.id == conn_id && matches!(rec.phase, ConnectionPhase::Open) {
                rec.phase = ConnectionPhase::Ended { reason: "socket disconnected".to_string() };
                found = true;
                break;
            }
        }
        if !found {
            return;
        }
        for wr in self.wire_reads.values_mut() {
            match &wr.phase {
                WireReadPhase::BeforeEose { connection, .. }
                | WireReadPhase::Live { connection, .. }
                    if *connection == conn_id =>
                {
                    wr.phase = WireReadPhase::WaitingForConnection;
                }
                _ => {}
            }
        }
        for ws in self.wire_sends.values_mut() {
            if matches!(&ws.phase, WireSendPhase::AwaitingOk { connection: c } if *c == conn_id) {
                ws.phase = WireSendPhase::WaitingForConnection;
            }
        }
    }

    // ── Internal: demand reconciliation ──────────────────────────────────────

    fn reconcile(&mut self, subscriptions: &Subscriptions, publications: &Publications) {
        let active_reads: BTreeSet<DemandKey> =
            subscriptions.current_demands().keys().copied().collect();
        // Publications.send_demand() excludes pub_ids that are already committed.
        let active_sends: BTreeSet<PublicationId> =
            publications.send_demand().map(|(id, _)| id).collect();

        // 2a. Close gone read demands.
        let gone_reads: Vec<DemandKey> =
            self.wire_reads.keys().filter(|k| !active_reads.contains(*k)).copied().collect();
        let mut close_reqs: Vec<(DemandKey, ConnectionId, ReqId)> = Vec::new();
        for k in gone_reads {
            let wr = self.wire_reads.remove(&k).unwrap();
            match wr.phase {
                WireReadPhase::BeforeEose { req_id, connection }
                | WireReadPhase::Live { req_id, connection } => {
                    close_reqs.push((k, connection, req_id));
                }
                WireReadPhase::WaitingForConnection => {}
            }
        }
        for (demand_key, conn, req_id) in close_reqs {
            self.transport.send(conn, OutboundFrame::Close { req_id: req_id.clone() });
            self.wire_log.push(AnnotatedFrame::Close { conn_id: conn, req_id, demand_key });
        }

        // 2b. Trim gone pub_ids from wire sends.
        let gone_send_keys: Vec<WireSendKey> = self
            .wire_sends
            .iter_mut()
            .filter_map(|(k, ws)| {
                ws.pub_ids.retain(|id| active_sends.contains(id));
                if ws.pub_ids.is_empty() { Some(k.clone()) } else { None }
            })
            .collect();
        for k in gone_send_keys {
            self.wire_sends.remove(&k);
        }

        // 2c. Add wire reads for new demands.
        for (&key, demand) in subscriptions.current_demands() {
            self.wire_reads.entry(key).or_insert_with(|| WireRead {
                relay: demand.relay.clone(),
                filter: demand.filter.clone(),
                phase: WireReadPhase::WaitingForConnection,
            });
        }

        // 2d. Add wire sends for new unfinished demands (shared by event_id).
        for (pub_id, demand) in publications.send_demand() {
            let key: WireSendKey = (demand.relay.clone(), demand.event.id.clone());
            let ws = self.wire_sends.entry(key).or_insert_with(|| WireSend {
                relay: demand.relay.clone(),
                event: demand.event.clone(),
                pub_ids: Vec::new(),
                phase: WireSendPhase::WaitingForConnection,
            });
            if !ws.pub_ids.contains(&pub_id) {
                ws.pub_ids.push(pub_id);
            }
        }

        // 2e. Open connections — backoff measured in clock ticks, not call-count.
        //     Calling run_loop rapidly cannot skip the backoff.
        let now = self.clock.now();
        let relays_needing: BTreeSet<RelayUrl> = self
            .wire_reads
            .values()
            .filter(|r| matches!(r.phase, WireReadPhase::WaitingForConnection))
            .map(|r| r.relay.clone())
            .chain(
                self.wire_sends
                    .values()
                    .filter(|s| matches!(s.phase, WireSendPhase::WaitingForConnection))
                    .map(|s| s.relay.clone()),
            )
            .collect();
        for relay in &relays_needing {
            if !self.has_open_connection(relay) {
                let deadline = self.relay_backoff.get(relay).copied().unwrap_or(0);
                if now < deadline {
                    continue; // awaiting clock to reach deadline
                }
                if let Some(conn_id) = self.transport.connect(relay) {
                    self.connections.insert(
                        relay.clone(),
                        ConnectionRecord { id: conn_id, phase: ConnectionPhase::Open },
                    );
                    self.relay_backoff.remove(relay);
                } else {
                    self.relay_backoff.insert(relay.clone(), now + BACKOFF_DURATION);
                }
            }
        }

        let open_conns: HashMap<RelayUrl, ConnectionId> = self.open_connection_map();

        // 2f. Advance waiting reads onto open connections.
        let waiting_reads: Vec<(DemandKey, RelayUrl, Filter)> = self
            .wire_reads
            .iter()
            .filter(|(_, r)| matches!(r.phase, WireReadPhase::WaitingForConnection))
            .map(|(&k, r)| (k, r.relay.clone(), r.filter.clone()))
            .collect();
        let mut send_reqs: Vec<(DemandKey, ConnectionId, ReqId, Filter, BTreeSet<ContributorId>)> =
            Vec::new();
        for (k, relay, filter) in waiting_reads {
            if let Some(&conn_id) = open_conns.get(&relay) {
                let req_id = ReqId(format!("sub-{conn_id}-{}", self.next_req_id));
                self.next_req_id += 1;
                let contributors = subscriptions
                    .current_demands()
                    .get(&k)
                    .map(|d| d.contributors.iter().copied().collect())
                    .unwrap_or_default();
                send_reqs.push((k, conn_id, req_id, filter, contributors));
            }
        }
        for (k, conn_id, req_id, filter, contributors) in send_reqs {
            self.transport.send(conn_id, OutboundFrame::Req { req_id: req_id.clone(), filter });
            self.wire_log.push(AnnotatedFrame::Req {
                conn_id,
                req_id: req_id.clone(),
                demand_key: k,
                contributors,
            });
            self.wire_reads.get_mut(&k).unwrap().phase =
                WireReadPhase::BeforeEose { req_id, connection: conn_id };
        }

        // 2g. Advance waiting sends onto open connections.
        let waiting_sends: Vec<(WireSendKey, RelayUrl, SignedEvent, Vec<PublicationId>)> = self
            .wire_sends
            .iter()
            .filter(|(_, s)| matches!(s.phase, WireSendPhase::WaitingForConnection))
            .map(|(k, s)| (k.clone(), s.relay.clone(), s.event.clone(), s.pub_ids.clone()))
            .collect();
        let mut send_events: Vec<(WireSendKey, ConnectionId, SignedEvent, Vec<PublicationId>)> =
            Vec::new();
        for (k, relay, event, pub_ids) in waiting_sends {
            if let Some(&conn_id) = open_conns.get(&relay) {
                send_events.push((k, conn_id, event, pub_ids));
            }
        }
        for (k, conn_id, event, pub_ids) in send_events {
            self.transport.send(conn_id, OutboundFrame::Event { event: event.clone() });
            self.wire_log.push(AnnotatedFrame::Event {
                conn_id,
                event_id: event.id.clone(),
                pub_ids: pub_ids.clone(),
            });
            self.wire_sends.get_mut(&k).unwrap().phase =
                WireSendPhase::AwaitingOk { connection: conn_id };
        }
    }

    // ── Internal: inbound ─────────────────────────────────────────────────────

    fn drain_inbound(&mut self) {
        let open_conn_ids: Vec<ConnectionId> = self
            .connections
            .values()
            .filter_map(|rec| {
                if matches!(rec.phase, ConnectionPhase::Open) { Some(rec.id) } else { None }
            })
            .collect();
        for conn_id in open_conn_ids {
            let frames = self.transport.take_pending(conn_id);
            for frame in frames {
                self.process_frame(conn_id, frame);
            }
        }
    }

    fn process_frame(&mut self, conn_id: ConnectionId, frame: InboundFrame) {
        match frame {
            InboundFrame::Eose { req_id } => {
                for wr in self.wire_reads.values_mut() {
                    if matches!(
                        &wr.phase,
                        WireReadPhase::BeforeEose { req_id: r, connection: c }
                        if r == &req_id && *c == conn_id
                    ) {
                        wr.phase = WireReadPhase::Live { req_id, connection: conn_id };
                        break;
                    }
                }
            }
            InboundFrame::Ok { event_id, accepted, message } => {
                let wire_end = if accepted {
                    WireSendEnd::Accepted
                } else {
                    WireSendEnd::Refused(message)
                };
                // Update Relays' own wire state only. Settled outcomes are published
                // through settled_outcomes() — not written to Publications here.
                if let Some(ws) = self.wire_sends.values_mut().find(|ws| {
                    ws.event.id == event_id
                        && matches!(
                            &ws.phase,
                            WireSendPhase::AwaitingOk { connection: c } if *c == conn_id
                        )
                }) {
                    ws.phase = WireSendPhase::Ended(wire_end);
                }
            }
        }
    }

    // ── Public signal ─────────────────────────────────────────────────────────

    /// All wire sends that have reached a terminal wire phase (`Ended`).
    ///
    /// This is Relays' own public signal — no reference into Publications'
    /// data. World reads this after each `run_loop` call and passes the result
    /// to [`Publications::commit_outcomes`][crate::demand::Publications::commit_outcomes],
    /// which durably records them.
    ///
    /// Returns all currently-ended sends (cumulative, not delta). Because
    /// `commit_outcomes` is idempotent, calling this repeatedly is safe.
    ///
    /// Outcomes in this list disappear when Relays is dropped or reset;
    /// only what has been passed to `commit_outcomes` survives a reset.
    pub fn settled_outcomes(&self) -> Vec<(PublicationId, DeliveryOutcome)> {
        let mut out = Vec::new();
        for ws in self.wire_sends.values() {
            let outcome = match &ws.phase {
                WireSendPhase::Ended(WireSendEnd::Accepted) => DeliveryOutcome::Accepted,
                WireSendPhase::Ended(WireSendEnd::Refused(m)) => {
                    DeliveryOutcome::Refused(m.clone())
                }
                _ => continue,
            };
            for &id in &ws.pub_ids {
                out.push((id, outcome.clone()));
            }
        }
        out
    }

    // ── Inspection ────────────────────────────────────────────────────────────

    /// Earliest clock instant at which Relays will retry a relay in backoff.
    ///
    /// When `Some(deadline)`, the loop is awaiting `clock.now() >= deadline`.
    /// Advance the clock to `deadline` then call `run_loop` again.
    /// `None` means no relay is in backoff — loop is fully quiescent.
    pub fn wake_at(&self) -> Option<u64> {
        self.relay_backoff.values().copied().min()
    }

    pub fn wire_read_phase(&self, key: DemandKey) -> Option<WireReadPhase> {
        self.wire_reads.get(&key).map(|r| r.phase.clone())
    }

    pub fn wire_send_phase(&self, id: PublicationId) -> Option<WireSendPhase> {
        self.wire_sends
            .values()
            .find(|ws| ws.pub_ids.contains(&id))
            .map(|ws| ws.phase.clone())
    }

    pub fn connection_id_for(&self, relay: &RelayUrl) -> Option<ConnectionId> {
        self.connections.get(relay).and_then(|rec| {
            if matches!(rec.phase, ConnectionPhase::Open) { Some(rec.id) } else { None }
        })
    }

    pub fn req_id_for(&self, key: DemandKey) -> Option<ReqId> {
        self.wire_reads.get(&key).and_then(|r| match &r.phase {
            WireReadPhase::BeforeEose { req_id, .. } | WireReadPhase::Live { req_id, .. } => {
                Some(req_id.clone())
            }
            _ => None,
        })
    }

    pub fn has_wire_read_for(&self, key: DemandKey) -> bool {
        self.wire_reads.contains_key(&key)
    }

    pub fn has_wire_send_for(&self, id: PublicationId) -> bool {
        self.wire_sends.values().any(|ws| ws.pub_ids.contains(&id))
    }

    fn has_open_connection(&self, relay: &RelayUrl) -> bool {
        self.connections
            .get(relay)
            .map(|r| matches!(r.phase, ConnectionPhase::Open))
            .unwrap_or(false)
    }

    fn open_connection_map(&self) -> HashMap<RelayUrl, ConnectionId> {
        self.connections
            .iter()
            .filter_map(|(relay, rec)| {
                if matches!(rec.phase, ConnectionPhase::Open) {
                    Some((relay.clone(), rec.id))
                } else {
                    None
                }
            })
            .collect()
    }
}
