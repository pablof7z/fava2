//! Scheduler facade — `World` owns all shared state and coordinates modules.
//!
//! # Owned scheduler
//!
//! Every external event method (subscribe, accept, deliver, set_online, …)
//! calls [`World::wake`] internally after updating state. Tests never call
//! `run_loop` or `commit_outcomes` directly; they push events into World.
//!
//! # Two-phase wake
//!
//! [`wake`][World::wake] performs two distinct steps in sequence:
//!
//! 1. **`Relays::run_loop`** — drives all wire work to quiescence, updating
//!    Relays' own wire state (connection, REQ, EVENT, CLOSE, inbound drain).
//!    Relays publishes settled outcomes through [`settled_outcomes`][crate::relays::Relays::settled_outcomes]
//!    — its own public state. No write into Publications occurs here.
//!
//! 2. **`Publications::commit_outcomes`** — Publications independently observes
//!    Relays' settled state and durably commits the outcomes into its own
//!    `committed` map. Publications owns this decision.
//!
//! This two-phase structure creates a meaningful boundary:
//!
//! - **Pre-commit**: Relays has settled a wire outcome (OK received, phase =
//!   `Ended`) but `commit_outcomes` has not yet been called. If Relays is
//!   reset at this moment, Publications has no record of the settlement and
//!   will re-issue the send obligation on the next `wake`. This resend is
//!   **correct** — the delivery was not durably acknowledged.
//!
//! - **Post-commit**: `commit_outcomes` has been called and Publications'
//!   `committed` map records the terminal outcome. Resetting Relays at this
//!   point cannot restore the obligation — `send_demand` permanently excludes
//!   the committed id.
//!
//! In normal `wake` operation, both phases run atomically (from the test's
//! perspective). The pre-commit scenario is observable when `reset_relays` is
//! called while the wire outcome is still in transit (held frame / awaiting OK).
//!
//! # Reset safety
//!
//! [`reset_relays`][World::reset_relays] drops the current Relays and creates a
//! fresh one. It does **not** commit before dropping — any un-committed settled
//! outcomes in the dropped Relays are intentionally lost. Publications' `committed`
//! map is internal to Publications and is unaffected by the reset.
//!
//! # Dependency graph
//!
//! ```text
//! World
//!  ├─ Subscriptions   (read demand — zero wire vocabulary)
//!  ├─ Publications    (send demand + internal committed map)
//!  ├─ FakeTransport   (shared clone into Relays)
//!  ├─ FakeClock       (shared clone into Relays)
//!  ├─ WireLog         (shared clone into Relays)
//!  └─ Relays          (wire state; publishes settled_outcomes())
//!                      ↑ no reference back into Publications
//! ```

use std::collections::HashMap;

use crate::demand::{
    ContributorId, DeliveryOutcome, DemandKey, Filter, PublicationId, ReadDemand, Publications,
    RelayUrl, SendDemand, SignedEvent, Subscriptions,
};
use crate::relays::{AnnotatedFrame, Relays, WireLog, WireReadPhase, WireSendPhase};
use crate::transport::{ConnectionId, FakeClock, FakeTransport, InboundFrame, ReqId, SentRecord};

/// Scheduler facade.
///
/// Owns all shared state. Each event method updates one piece of state then
/// calls `wake()`. Tests interact only with World's event and inspection methods.
pub struct World {
    subscriptions: Subscriptions,
    publications: Publications,
    transport: FakeTransport,
    clock: FakeClock,
    wire_log: WireLog,
    relays: Relays,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        let subscriptions = Subscriptions::new();
        let publications = Publications::new();
        let transport = FakeTransport::new();
        let clock = FakeClock::new();
        let wire_log = WireLog::new();
        let relays = Relays::new(transport.clone(), clock.clone(), wire_log.clone());
        Self { subscriptions, publications, transport, clock, wire_log, relays }
    }

    /// Drive both phases of the scheduling loop to quiescence.
    ///
    /// **Phase 1**: `Relays::run_loop` drives all wire work. Settled outcomes
    /// are recorded in Relays' own wire state (`WireSendPhase::Ended`).
    ///
    /// **Phase 2**: `Publications::commit_outcomes` observes `settled_outcomes()`
    /// and durably commits them into Publications' `committed` map.
    ///
    /// Both phases run before any event method returns. Tests never call either
    /// phase directly.
    fn wake(&mut self) {
        self.relays.run_loop(&self.subscriptions, &self.publications);
        // Phase 2: Publications independently observes and commits Relays' signal.
        let settled = self.relays.settled_outcomes();
        self.publications.commit_outcomes(settled);
    }

    /// Drop the current Relays instance and install a fresh one.
    ///
    /// The replacement shares the same [`WireLog`] and [`FakeClock`].
    /// Publications' `committed` map is **not** affected — committed outcomes
    /// survive the reset regardless.
    ///
    /// Un-committed settled outcomes in the dropped Relays are intentionally
    /// lost. If Relays had settled a wire outcome (OK received → `Ended`)
    /// but `commit_outcomes` had not yet been called before this reset, that
    /// settlement is gone. Publications has no record of it, so the send
    /// obligation re-appears in `send_demand` and a resend is issued — the
    /// correct behavior when durability has not been confirmed.
    pub fn reset_relays(&mut self) {
        self.relays = Relays::new(
            self.transport.clone(),
            self.clock.clone(),
            self.wire_log.clone(),
        );
        self.wake();
    }

    // ── Demand events ──────────────────────────────────────────────────────────

    pub fn subscribe(&mut self, relay: RelayUrl, filter: Filter) -> (DemandKey, ContributorId) {
        let result = self.subscriptions.subscribe(relay, filter);
        self.wake();
        result
    }

    pub fn unsubscribe(&mut self, key: DemandKey, cid: ContributorId) {
        self.subscriptions.unsubscribe(key, cid);
        self.wake();
    }

    pub fn accept(&mut self, relay: RelayUrl, event: SignedEvent) -> PublicationId {
        let id = self.publications.accept(relay, event);
        self.wake();
        id
    }

    // ── Transport events ───────────────────────────────────────────────────────

    pub fn set_online(&mut self, online: bool) {
        self.transport.set_online(online);
        self.wake();
    }

    pub fn disconnect(&mut self, conn_id: ConnectionId) {
        self.transport.disconnect(conn_id);
        self.wake();
    }

    /// Begin holding inbound frames for `conn_id`.
    ///
    /// Does not call `wake` — holding does not change what Relays can do.
    /// Frames delivered while holding are buffered until `release_held`.
    pub fn hold(&mut self, conn_id: ConnectionId) {
        self.transport.hold(conn_id);
    }

    pub fn release_held(&mut self, conn_id: ConnectionId) {
        self.transport.release_held(conn_id);
        self.wake();
    }

    pub fn deliver(&mut self, conn_id: ConnectionId, frame: InboundFrame) {
        self.transport.deliver(conn_id, frame);
        self.wake();
    }

    // ── Clock events ───────────────────────────────────────────────────────────

    /// Advance the clock by `by` ticks and call `wake`.
    ///
    /// Any clock advancement may reach a backoff deadline, so `wake` is always
    /// called — Relays checks `clock.now() >= deadline` internally.
    pub fn advance_time(&mut self, by: u64) {
        self.clock.advance(by);
        self.wake();
    }

    // ── Inspection ─────────────────────────────────────────────────────────────

    pub fn outcome(&self, id: PublicationId) -> Option<DeliveryOutcome> {
        self.publications.outcome(id)
    }

    pub fn wire_read_phase(&self, key: DemandKey) -> Option<WireReadPhase> {
        self.relays.wire_read_phase(key)
    }

    pub fn wire_send_phase(&self, id: PublicationId) -> Option<WireSendPhase> {
        self.relays.wire_send_phase(id)
    }

    pub fn connection_id_for(&self, relay: &RelayUrl) -> Option<ConnectionId> {
        self.relays.connection_id_for(relay)
    }

    pub fn req_id_for(&self, key: DemandKey) -> Option<ReqId> {
        self.relays.req_id_for(key)
    }

    pub fn has_wire_read_for(&self, key: DemandKey) -> bool {
        self.relays.has_wire_read_for(key)
    }

    pub fn has_wire_send_for(&self, id: PublicationId) -> bool {
        self.relays.has_wire_send_for(id)
    }

    pub fn wake_at(&self) -> Option<u64> {
        self.relays.wake_at()
    }

    pub fn current_demands(&self) -> &HashMap<DemandKey, ReadDemand> {
        self.subscriptions.current_demands()
    }

    pub fn waiting_pub_ids(&self) -> impl Iterator<Item = PublicationId> + '_ {
        self.publications.waiting_pub_ids()
    }

    /// Full send-demand content (relay + event) for every uncommitted publication.
    ///
    /// Used by tests to snapshot complete semantic obligation state — not just ids.
    pub fn send_demands(&self) -> impl Iterator<Item = (PublicationId, &SendDemand)> {
        self.publications.send_demand()
    }

    pub fn sent_log(&self) -> Vec<SentRecord> {
        self.transport.sent_log()
    }

    pub fn connection_attempt_count(&self) -> usize {
        self.transport.connection_attempt_count()
    }

    pub fn close_frame_count(&self) -> usize {
        self.transport.close_frame_count()
    }

    pub fn wire_log_snapshot(&self) -> Vec<AnnotatedFrame> {
        self.wire_log.snapshot()
    }
}
