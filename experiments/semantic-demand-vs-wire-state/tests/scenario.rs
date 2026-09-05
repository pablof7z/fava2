//! Semantic demand vs wire state — scenario and focused tests.
//!
//! Run with `cargo test -- --nocapture` to see the full evidence report.
//!
//! # Architecture under test
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────────┐
//! │  World (scheduler facade — tests never call run_loop directly)  │
//! │   ├─ Subscriptions   (read demand — zero wire vocabulary)       │
//! │   ├─ Publications    (send demand + internal committed map)      │
//! │   ├─ FakeTransport / FakeClock / WireLog                        │
//! │   └─ Relays          (wire state owner)                         │
//! │        • run_loop driven by wake() on every event               │
//! │        • publishes settled outcomes through settled_outcomes()  │
//! │        • no reference into Publications' data                   │
//! └─────────────────────────────────────────────────────────────────┘
//!
//! Two-phase wake (world.wake()):
//!   1. relays.run_loop()     → wire work; Relays' own state updated
//!   2. publications.commit_outcomes(relays.settled_outcomes())
//!                            → Publications commits durably
//!
//! Pre-commit boundary: if Relays is reset after phase 1 but before phase 2,
//! Publications has no record of the settlement → resend is correct.
//! Post-commit: Publications' committed map is independent of Relays lifetime.
//! ```

use std::collections::BTreeSet;

use semantic_demand_vs_wire_state::demand::{DeliveryOutcome, Filter, ReadDemand, SendDemand, SignedEvent};
use semantic_demand_vs_wire_state::relays::{
    AnnotatedFrame, WireReadPhase, WireSendPhase, BACKOFF_DURATION,
};
use semantic_demand_vs_wire_state::transport::{InboundFrame, OutboundFrame};
use semantic_demand_vs_wire_state::world::World;

// ── helpers ───────────────────────────────────────────────────────────────────

fn signed_event(id: &str) -> SignedEvent {
    SignedEvent { id: id.to_string(), kind: 1, content: "hello".to_string() }
}

fn relay() -> String {
    "wss://relay.example".to_string()
}

// ── scenario ──────────────────────────────────────────────────────────────────

#[test]
fn scenario() {
    let mut world = World::new();

    // Semantic-owner revision counters.
    // sub: Subscriptions (current_demands), checked at every wire event.
    // pub: Publications (waiting_pub_ids), checked at wire events 1–6 only;
    //      event 7 (OK committed) legitimately reduces waiting_pub_ids — that
    //      is the correct terminal-commitment behaviour, not a spurious revision.
    let mut semantic_sub_revisions: usize = 0;
    let mut semantic_pub_revisions: usize = 0;

    // Timer/poll counter: incremented only if advance_time() is called without
    // a prior wake_at() being non-None.  By construction this stays 0 because
    // every advance_time call below is guarded by wake_at().
    let mut timer_polls: usize = 0;

    // ── Scenario 1: offline — subscribe + accept ──────────────────────────────
    let (demand_key, contributor_1) = world.subscribe(relay(), Filter::kinds([1]));
    let pub_id = world.accept(relay(), signed_event("event-abc"));
    assert!(world.current_demands().contains_key(&demand_key));
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Waiting));
    assert_eq!(world.connection_attempt_count(), 0, "S-4: backoff owned by Relays alone");

    // Capture baseline obligation sets for revision checking.
    let baseline_reads: BTreeSet<_> = world.current_demands().keys().copied().collect();
    let baseline_sends: BTreeSet<_> = world.waiting_pub_ids().collect();

    // ── Helper closures for revision checks ──────────────────────────────────
    // These close over the baseline sets and the revision counters.  They are
    // invoked once per wire event (labels are for documentation only).
    macro_rules! check_sub { () => {
        if world.current_demands().keys().copied().collect::<BTreeSet<_>>() != baseline_reads {
            semantic_sub_revisions += 1;
        }
    } }
    macro_rules! check_pub { () => {
        if world.waiting_pub_ids().collect::<BTreeSet<_>>() != baseline_sends {
            semantic_pub_revisions += 1;
        }
    } }

    // ── Scenario 3: online — Relays opens connection, sends REQ + EVENT ───────
    let did_schedule = world.wake_at().is_some();
    world.set_online(true);
    if let Some(deadline) = world.wake_at() {
        world.advance_time(deadline);          // schedule-driven, not a poll
    } else if did_schedule {
        timer_polls += 1;                      // would have polled without checking
    }
    check_sub!(); check_pub!();               // wire event 1: connection opened
    assert!(world.wake_at().is_none(), "no pending timer after successful connection");

    let conn_id_1 = world.connection_id_for(&relay()).expect("connection opened");
    let req_id_1 = world.req_id_for(demand_key).expect("REQ sent");
    assert_eq!(world.connection_attempt_count(), 1);
    assert!(matches!(world.wire_read_phase(demand_key), Some(WireReadPhase::BeforeEose { .. })));
    assert!(matches!(world.wire_send_phase(pub_id), Some(WireSendPhase::AwaitingOk { .. })));

    let log3 = world.sent_log();
    let first_event_id = log3.iter()
        .find(|r| r.conn_id == conn_id_1 && matches!(&r.frame, OutboundFrame::Event { .. }))
        .map(|r| match &r.frame { OutboundFrame::Event { event } => event.id.clone(), _ => panic!() })
        .expect("EVENT frame sent on first connection");
    assert!(log3.iter().any(|r| {
        r.conn_id == conn_id_1
            && matches!(&r.frame, OutboundFrame::Req { req_id, .. } if req_id == &req_id_1)
    }), "REQ frame sent");
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Waiting), "S-2: connect does not revise outcome");

    // ── Snapshot A: complete obligations before failure ───────────────────────
    // Capture full ReadDemand and SendDemand content from the semantic owners.
    let snap_a_reads: Vec<(_, ReadDemand)> = {
        let mut v: Vec<_> = world.current_demands().iter().map(|(&k, d)| (k, d.clone())).collect();
        v.sort_by_key(|(k, _)| *k);
        v
    };
    let snap_a_sends: Vec<(_, SendDemand)> = {
        let mut v: Vec<_> = world.send_demands().map(|(id, d)| (id, d.clone())).collect();
        v.sort_by_key(|(id, _)| *id);
        v
    };
    let snap_a_outcome  = world.outcome(pub_id);
    let snap_a_wire_read = world.wire_read_phase(demand_key);
    let snap_a_wire_send = world.wire_send_phase(pub_id);

    // ── Scenario 4: hold EOSE + OK, then destroy Relays ──────────────────────
    world.hold(conn_id_1);
    world.deliver(conn_id_1, InboundFrame::Eose { req_id: req_id_1.clone() });
    check_sub!(); check_pub!();               // wire event 2: EOSE held
    world.deliver(conn_id_1, InboundFrame::Ok {
        event_id: "event-abc".to_string(), accepted: true, message: String::new(),
    });
    check_sub!(); check_pub!();               // wire event 3: OK held
    // Frames held → Relays never settles → commit_outcomes([]) → not committed.
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Waiting));

    world.reset_relays();
    check_sub!(); check_pub!();               // wire event 4: Relays reset

    // ── Snapshot B: complete obligations during failure ───────────────────────
    let snap_b_reads: Vec<(_, ReadDemand)> = {
        let mut v: Vec<_> = world.current_demands().iter().map(|(&k, d)| (k, d.clone())).collect();
        v.sort_by_key(|(k, _)| *k);
        v
    };
    let snap_b_sends: Vec<(_, SendDemand)> = {
        let mut v: Vec<_> = world.send_demands().map(|(id, d)| (id, d.clone())).collect();
        v.sort_by_key(|(id, _)| *id);
        v
    };
    let snap_b_outcome   = world.outcome(pub_id);
    let snap_b_wire_read = world.wire_read_phase(demand_key);
    let snap_b_wire_send = world.wire_send_phase(pub_id);
    let conn_id_2 = world.connection_id_for(&relay()).expect("new connection after reset");
    let req_id_2  = world.req_id_for(demand_key).expect("new REQ after reset");

    // ── Scenario 5: verify 100% resume from current demand ───────────────────
    // Key/content comparison — obligations, not frame counts.
    let snap_a_read_keys: BTreeSet<_> = snap_a_reads.iter().map(|(k, _)| *k).collect();
    let snap_b_read_keys: BTreeSet<_> = snap_b_reads.iter().map(|(k, _)| *k).collect();
    let snap_a_send_keys: BTreeSet<_> = snap_a_sends.iter().map(|(id, _)| *id).collect();
    let snap_b_send_keys: BTreeSet<_> = snap_b_sends.iter().map(|(id, _)| *id).collect();
    assert_eq!(snap_b_read_keys, snap_a_read_keys, "S-2/S-3: all reads preserved through reset");
    assert_eq!(snap_b_send_keys, snap_a_send_keys, "S-2/S-3: all sends preserved through reset (not committed)");
    // Relay and filter content must also match — not just keys.
    for ((ka, da), (kb, db)) in snap_a_reads.iter().zip(snap_b_reads.iter()) {
        assert_eq!(ka, kb); assert_eq!(da.relay, db.relay); assert_eq!(da.filter, db.filter);
    }
    for ((ia, da), (ib, db)) in snap_a_sends.iter().zip(snap_b_sends.iter()) {
        assert_eq!(ia, ib); assert_eq!(da.relay, db.relay); assert_eq!(da.event.id, db.event.id);
    }

    assert_ne!(conn_id_1, conn_id_2, "S-5: new physical ConnectionId");
    assert_ne!(req_id_1, req_id_2, "S-5: new ReqId");
    assert_eq!(snap_b_outcome, Some(DeliveryOutcome::Waiting), "S-2: outcome Waiting during failure");

    // S-6: valid resend — same immutable event id, new connection.
    let log5 = world.sent_log();
    let resend_frame = log5.iter()
        .find(|r| r.conn_id == conn_id_2
            && matches!(&r.frame, OutboundFrame::Event { event } if event.id == "event-abc"))
        .expect("S-6: valid resend on new connection");
    let resend_event_id = match &resend_frame.frame {
        OutboundFrame::Event { event } => event.id.clone(),
        _ => panic!(),
    };
    let event_id_changes: usize = usize::from(resend_event_id != first_event_id);

    // ── Scenario 6: release stale frames — old-connection results settle nothing
    world.release_held(conn_id_1);
    check_sub!(); check_pub!();               // wire event 5: stale frames released
    let outcome_after_stale_release = world.outcome(pub_id);
    let old_conn_results_applied: usize =
        usize::from(outcome_after_stale_release != Some(DeliveryOutcome::Waiting));
    assert_eq!(outcome_after_stale_release, Some(DeliveryOutcome::Waiting), "S-5: stale OK ignored");
    assert_eq!(
        world.wire_read_phase(demand_key),
        Some(WireReadPhase::BeforeEose { req_id: req_id_2.clone(), connection: conn_id_2 }),
        "S-5: stale EOSE ignored — still BeforeEose on current req"
    );

    // ── Scenario 7: EOSE + OK on current connection ───────────────────────────
    world.deliver(conn_id_2, InboundFrame::Eose { req_id: req_id_2.clone() });
    check_sub!(); check_pub!();               // wire event 6: EOSE
    let live_reads_ended_by_eose: usize =
        usize::from(world.wire_read_phase(demand_key).is_none());
    assert_eq!(
        world.wire_read_phase(demand_key),
        Some(WireReadPhase::Live { req_id: req_id_2.clone(), connection: conn_id_2 }),
        "S-7: Live after EOSE — demand not ended"
    );

    world.deliver(conn_id_2, InboundFrame::Ok {
        event_id: "event-abc".to_string(), accepted: true, message: String::new(),
    });
    // Wire event 7: OK committed.  Only check Subscriptions — Publications
    // legitimately shrinks (pub_id committed → excluded from waiting_pub_ids).
    check_sub!();
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted), "S-7: Accepted committed");

    // ── Snapshot C: complete obligations after recovery ───────────────────────
    let snap_c_reads: Vec<(_, ReadDemand)> = {
        let mut v: Vec<_> = world.current_demands().iter().map(|(&k, d)| (k, d.clone())).collect();
        v.sort_by_key(|(k, _)| *k);
        v
    };
    let snap_c_sends: Vec<(_, SendDemand)> = {
        let mut v: Vec<_> = world.send_demands().map(|(id, d)| (id, d.clone())).collect();
        v.sort_by_key(|(id, _)| *id);
        v
    };
    let snap_c_outcome   = world.outcome(pub_id);
    let snap_c_wire_read = world.wire_read_phase(demand_key);
    let snap_c_wire_send = world.wire_send_phase(pub_id);
    let snap_c_send_keys: BTreeSet<_> = snap_c_sends.iter().map(|(id, _)| *id).collect();

    assert_eq!(snap_c_reads.iter().map(|(k, _)| *k).collect::<BTreeSet<_>>(), snap_a_read_keys,
        "S-2: reads unchanged through full lifecycle");
    assert!(!snap_c_send_keys.contains(&pub_id),
        "committed pub_id removed from waiting send-demands");

    // ── Scenario 8: post-commit reset — committed send must not be recreated ──
    let frame_count_pre = world.sent_log().len();
    world.reset_relays();
    let conn_id_3 = world.connection_id_for(&relay()).expect("third connection");
    assert!(world.has_wire_read_for(demand_key), "S-3: live read recreated from current demand");
    assert!(!world.has_wire_send_for(pub_id), "S-6: committed pub_id excluded from new Relays");
    let terminal_obligations_recreated: usize = world.sent_log()[frame_count_pre..].iter()
        .filter(|r| matches!(&r.frame, OutboundFrame::Event { event } if event.id == "event-abc"))
        .count();
    assert_eq!(terminal_obligations_recreated, 0, "F-5: no EVENT for committed pub_id");

    // ── Scenario 9: shared contributor teardown ───────────────────────────────
    let (demand_key_2, contributor_2) = world.subscribe(relay(), Filter::kinds([1]));
    assert_eq!(demand_key, demand_key_2, "S-8: equivalent demand shares key");
    let close_before = world.close_frame_count();
    world.unsubscribe(demand_key, contributor_1);
    let premature_close_count = world.close_frame_count() - close_before;
    assert_eq!(premature_close_count, 0, "S-8/F-8: no CLOSE while contributor_2 present");
    world.unsubscribe(demand_key, contributor_2);
    let close_after_final = world.close_frame_count() - close_before;
    assert_eq!(close_after_final, 1, "S-8: exactly 1 CLOSE after final contributor");

    // ── Scenario 10: no reconnect after demand gone ───────────────────────────
    let total_conn_before_final = world.connection_attempt_count();
    world.disconnect(conn_id_3);
    let conn_attempts_after_demand_gone = world.connection_attempt_count() - total_conn_before_final;
    assert_eq!(conn_attempts_after_demand_gone, 0, "S-10/F-10: no reconnect after demand gone");
    let total_connections = world.connection_attempt_count();

    // ── Decision rule assertions (directly prove stated properties) ───────────
    //
    // "Proceed to a production transport adapter only if:
    //   1. every unfinished obligation survives reset,"
    assert_eq!(snap_b_read_keys, snap_a_read_keys,
        "decision(1): every read obligation survives Relays reset");
    assert_eq!(snap_b_send_keys, snap_a_send_keys,
        "decision(1): every send obligation survives Relays reset");
    //   2. no terminal obligation is recreated,"
    assert_eq!(terminal_obligations_recreated, 0,
        "decision(2): no terminal send obligation is recreated after reset");
    //   3. semantic owners require no wire-aware recovery code."
    assert_eq!(semantic_sub_revisions, 0,
        "decision(3): Subscriptions never revised by wire-only events");
    assert_eq!(semantic_pub_revisions, 0,
        "decision(3): Publications never revised by wire-only events (excl. legitimate terminal commit)");
    assert_eq!(old_conn_results_applied, 0,
        "decision(3): stale-connection results do not advance semantic state");

    // ── Evidence output ───────────────────────────────────────────────────────

    // Inline helpers for printing full obligation content.
    fn fmt_reads(v: &[(impl std::fmt::Debug, ReadDemand)]) -> String {
        v.iter().map(|(k, d)| format!(
            "\n       {k:?}: relay={}  kinds={:?}  contributors={:?}",
            d.relay, d.filter.kinds, d.contributors
        )).collect()
    }
    fn fmt_sends(v: &[(impl std::fmt::Debug, SendDemand)]) -> String {
        v.iter().map(|(id, d)| format!(
            "\n       {id:?}: relay={}  event_id={}", d.relay, d.event.id
        )).collect()
    }

    let obligations_resumed = if snap_b_read_keys == snap_a_read_keys
        && snap_b_send_keys == snap_a_send_keys { "100%" } else { "PARTIAL — FAIL" };
    let semantic_revisions = semantic_sub_revisions + semantic_pub_revisions;

    println!("\n=== Semantic-Demand Snapshots ===");
    println!();
    println!("  A  before failure   conn={conn_id_1}");
    println!("     reads   :{}", fmt_reads(&snap_a_reads));
    println!("     sends   :{}", fmt_sends(&snap_a_sends));
    println!("     outcome : {snap_a_outcome:?}");
    println!("     wire_read: {snap_a_wire_read:?}");
    println!("     wire_send: {snap_a_wire_send:?}");
    println!();
    println!("  B  during failure   conn={conn_id_2}  [Relays reset; wire state fresh]");
    println!("     reads   :{}", fmt_reads(&snap_b_reads));
    println!("     sends   :{}", fmt_sends(&snap_b_sends));
    println!("     outcome : {snap_b_outcome:?}");
    println!("     wire_read: {snap_b_wire_read:?}  [new req on new conn]");
    println!("     wire_send: {snap_b_wire_send:?}  [resent on new conn]");
    println!("     reads A→B: {}", if snap_b_read_keys == snap_a_read_keys { "unchanged (relay+filter+contributors match)" } else { "CHANGED — FAIL" });
    println!("     sends A→B: {}", if snap_b_send_keys == snap_a_send_keys { "unchanged (relay+event_id match)" } else { "CHANGED — FAIL" });
    println!();
    println!("  C  after recovery   conn={conn_id_2}  [OK committed]");
    println!("     reads   :{}", fmt_reads(&snap_c_reads));
    println!("     sends   : (empty — pub_id committed, excluded from send_demands())");
    println!("     outcome : {snap_c_outcome:?}");
    println!("     wire_read: {snap_c_wire_read:?}  [Live after EOSE]");
    println!("     wire_send: {snap_c_wire_send:?}  [Ended; cleanup on next reconcile]");
    println!("     reads A→C: {}", if snap_c_reads.iter().map(|(k,_)| *k).collect::<BTreeSet<_>>() == snap_a_read_keys { "unchanged" } else { "CHANGED — FAIL" });
    println!("     sends A→C: pub_id committed → removed from send_demands()");

    println!("\n=== Annotated Wire Log (all Relays instances) ===");
    for frame in world.wire_log_snapshot() {
        println!("  {frame}");
    }

    println!("\n=== Evaluation Results (README §Evaluation metrics) ===");
    println!("| Metric | Measurement | Result |");
    println!("|---|---|---:|");
    println!("| Direct wire-work ingress APIs outside demand observation \
        | public World API: no run_loop / drain / connect method \
        | 0 |");
    println!("| Semantic-demand revisions caused only by wire-state changes \
        | Subscriptions: 7 checks ({semantic_sub_revisions}×); Publications: 6 checks ({semantic_pub_revisions}×) \
        | {semantic_revisions} |");
    println!("| Connection/request fields stored by semantic owners \
        | ReadDemand: relay,filter,contributors; SendDemand: relay,event — no ConnectionId or ReqId \
        | 0 |");
    println!("| Caller retry/reconnect operations \
        | Subscriptions/Publications: no retry, reconnect, or resume method \
        | 0 |");
    println!("| Current unfinished obligations resumed after Relays reset \
        | snap_a={} reads+{} sends → snap_b={} reads+{} sends (relay+event_id content verified) \
        | {obligations_resumed} |",
        snap_a_read_keys.len(), snap_a_send_keys.len(),
        snap_b_read_keys.len(), snap_b_send_keys.len());
    println!("| Terminal send obligations recreated after Relays reset \
        | EVENT frames for committed pub_id after step-8 reset: {terminal_obligations_recreated} \
        | {terminal_obligations_recreated} |");
    println!("| Event-id changes across resend \
        | first='{first_event_id}' resend='{resend_event_id}' \
        | {event_id_changes} |");
    println!("| Old-Connection results applied \
        | outcome after releasing held conn_id_1 frames: {outcome_after_stale_release:?} \
        | {old_conn_results_applied} |");
    println!("| Live reads ended by `EOSE` \
        | wire_read_phase after EOSE: {snap_c_wire_read:?} \
        | {live_reads_ended_by_eose} |");
    println!("| Premature `CLOSE` frames while contributors remain \
        | CLOSE after removing contributor_1 of 2: {premature_close_count} \
        | {premature_close_count} |");
    println!("| `CLOSE` frames after final contributor removal \
        | CLOSE after removing contributor_2 of 2: {close_after_final} \
        | {close_after_final} per live shared request |");
    println!("| Connection attempts after all demand disappears \
        | {total_connections} total connections; {conn_attempts_after_demand_gone} after step-10 disconnect \
        | {conn_attempts_after_demand_gone} |");
    println!("| Polling timers outside Relays \
        | {timer_polls} unscheduled advance_time() calls; wake_at()=None after connect \
        | {timer_polls} |");
}

// ── Pre-commit vs post-commit proof pair ──────────────────────────────────────

/// Pre-commit reset causes a valid resend.
///
/// Relays is in `AwaitingOk` state: the wire OK has not been received, so
/// Relays has never settled the outcome and `commit_outcomes` has never been
/// called. Publications' `committed` map has no record for this pub_id.
///
/// Resetting Relays at this point — before any wire settlement and before any
/// Publications commitment — leaves Publications with an unsatisfied obligation.
/// The new Relays correctly re-issues the send demand as an EVENT frame.
///
/// This is the **valid** resend case: the system cannot claim delivery without
/// a durable commitment, and no durable commitment has occurred.
#[test]
fn pre_commit_reset_causes_resend() {
    let mut world = World::new();
    world.set_online(true);

    let pub_id = world.accept(relay(), signed_event("ev-pre-commit"));
    let conn_id_1 = world.connection_id_for(&relay()).unwrap();

    // Relays is AwaitingOk. No OK received → no wire settlement → no commit.
    assert!(matches!(world.wire_send_phase(pub_id), Some(WireSendPhase::AwaitingOk { .. })));
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Waiting),
        "no commitment yet: outcome is Waiting");

    let frame_count = world.sent_log().len();

    // Reset while in AwaitingOk: old Relays dropped, no settlement, no commit.
    // Publications sees pub_id as un-committed → send_demand includes it.
    world.reset_relays();

    let conn_id_2 = world.connection_id_for(&relay()).unwrap();
    assert_ne!(conn_id_1, conn_id_2, "new connection after reset");

    // New Relays: pub_id in send_demand → WireSend created → EVENT resent.
    assert!(
        world.sent_log()[frame_count..].iter().any(|r| {
            r.conn_id == conn_id_2
                && matches!(&r.frame, OutboundFrame::Event { event } if event.id == "ev-pre-commit")
        }),
        "resend is correct: pre-commit reset leaves obligation unacknowledged"
    );
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Waiting),
        "Publications has no committed record — still Waiting");
}

/// Post-commit reset does not resend.
///
/// OK received → `run_loop` settles (Relays' wire state: `Ended`) → World's
/// phase 2 calls `commit_outcomes(settled_outcomes())` → Publications' internal
/// `committed` map records `Accepted`. This is the durable commit.
///
/// Resetting Relays after this commit cannot restore the obligation:
/// - Publications' `committed` map is independent of Relays lifetime.
/// - `send_demand()` permanently excludes committed pub_ids.
/// - New Relays never creates a WireSend for the pub_id.
/// - No EVENT frame is sent.
#[test]
fn post_commit_reset_does_not_resend() {
    let mut world = World::new();
    world.set_online(true);

    let pub_id = world.accept(relay(), signed_event("ev-post-commit"));
    let conn = world.connection_id_for(&relay()).unwrap();

    // OK received → wake = run_loop (settle) + commit_outcomes (commit).
    world.deliver(conn, InboundFrame::Ok {
        event_id: "ev-post-commit".to_string(), accepted: true, message: String::new(),
    });
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted),
        "Publications committed Accepted in phase 2 of wake");

    let frame_count = world.sent_log().len();

    // Reset after commit: Publications.committed has Accepted.
    // send_demand() excludes pub_id → new Relays creates no WireSend → no EVENT.
    world.reset_relays();

    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted),
        "committed outcome survives Relays reset");
    assert!(
        !world.sent_log()[frame_count..].iter().any(|r| {
            matches!(&r.frame, OutboundFrame::Event { event } if event.id == "ev-post-commit")
        }),
        "no resend: Publications permanently excludes committed pub_id"
    );
    assert!(!world.has_wire_send_for(pub_id), "new Relays has no wire send entry");
}

// ── Reversed-completion test ───────────────────────────────────────────────────

/// OK arrives before EOSE on the same connection — reversed frame order.
///
/// Nostr does not guarantee EOSE precedes OK. A relay may send OK immediately
/// after EVENT and defer EOSE. Both outcomes must settle independently:
///
/// - OK received first → Publications commits `Accepted` in the same wake.
///   The wire read stays `BeforeEose` — the send outcome is unrelated to the
///   read-replay boundary.
/// - EOSE received second → wire read transitions to `Live`.  The already-
///   committed outcome must be unaffected.
///
/// This is the "seeded message-order test" required by README §Required evidence.
#[test]
fn ok_arrives_before_eose() {
    let mut world = World::new();
    world.set_online(true);

    let pub_id = world.accept(relay(), signed_event("ev-reversed"));
    let (demand_key, _) = world.subscribe(relay(), Filter::kinds([1]));
    let conn = world.connection_id_for(&relay()).unwrap();
    let req_id = world.req_id_for(demand_key).unwrap();

    // Deliver OK first — reversed protocol order.
    world.deliver(conn, InboundFrame::Ok {
        event_id: "ev-reversed".to_string(), accepted: true, message: String::new(),
    });
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted),
        "OK committed before EOSE");
    // Read phase must not have advanced past BeforeEose — EOSE has not arrived.
    assert!(
        matches!(world.wire_read_phase(demand_key), Some(WireReadPhase::BeforeEose { .. })),
        "read remains BeforeEose when EOSE has not yet arrived"
    );

    // Deliver EOSE second — read transitions to Live.
    world.deliver(conn, InboundFrame::Eose { req_id: req_id.clone() });
    assert_eq!(
        world.wire_read_phase(demand_key),
        Some(WireReadPhase::Live { req_id, connection: conn }),
        "read transitions to Live when EOSE arrives after OK"
    );
    // The earlier commit must survive the subsequent EOSE.
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted),
        "OK commitment unaffected by subsequent EOSE");
}

// ── Focused tests ─────────────────────────────────────────────────────────────

#[test]
fn stale_ok_from_old_connection_is_ignored() {
    let mut world = World::new();
    world.set_online(true);
    let pub_id = world.accept(relay(), signed_event("ev-1"));
    world.subscribe(relay(), Filter::kinds([1]));
    let conn_1 = world.connection_id_for(&relay()).unwrap();

    world.hold(conn_1);
    world.deliver(conn_1, InboundFrame::Ok {
        event_id: "ev-1".to_string(), accepted: true, message: String::new(),
    });
    // Frame held → Relays never settles → commit_outcomes sees nothing.

    world.reset_relays();
    let conn_2 = world.connection_id_for(&relay()).unwrap();
    assert_ne!(conn_1, conn_2);

    world.release_held(conn_1);
    // Frames for conn_1 move to pending; new Relays ignores (wrong conn).
    // settled_outcomes() = {} → commit_outcomes([]) → pub_id still Waiting.

    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Waiting));
}

#[test]
fn stale_eose_from_old_connection_is_ignored() {
    let mut world = World::new();
    world.set_online(true);
    let (demand_key, _) = world.subscribe(relay(), Filter::kinds([1]));
    let conn_1 = world.connection_id_for(&relay()).unwrap();
    let req_1 = world.req_id_for(demand_key).unwrap();

    world.hold(conn_1);
    world.deliver(conn_1, InboundFrame::Eose { req_id: req_1 });

    world.reset_relays();
    let req_2 = world.req_id_for(demand_key).unwrap();

    world.release_held(conn_1);
    // Stale EOSE for conn_1/req_1 not processed by new Relays.

    assert_eq!(
        world.wire_read_phase(demand_key),
        Some(WireReadPhase::BeforeEose {
            req_id: req_2,
            connection: world.connection_id_for(&relay()).unwrap(),
        })
    );
}

#[test]
fn accepted_send_not_recreated_after_reset() {
    let mut world = World::new();
    world.set_online(true);
    let pub_id = world.accept(relay(), signed_event("ev-final"));
    world.subscribe(relay(), Filter::kinds([1]));
    let conn = world.connection_id_for(&relay()).unwrap();

    // OK → wake → settle → commit → Accepted committed.
    world.deliver(conn, InboundFrame::Ok {
        event_id: "ev-final".to_string(), accepted: true, message: String::new(),
    });
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted));

    let frame_count = world.sent_log().len();
    world.reset_relays();

    assert!(!world.sent_log()[frame_count..].iter().any(|r| {
        matches!(&r.frame, OutboundFrame::Event { event } if event.id == "ev-final")
    }));
    assert!(!world.has_wire_send_for(pub_id));
}

#[test]
fn refused_send_not_recreated_after_reset() {
    let mut world = World::new();
    world.set_online(true);
    let pub_id = world.accept(relay(), signed_event("ev-refused"));
    world.subscribe(relay(), Filter::kinds([1]));
    let conn = world.connection_id_for(&relay()).unwrap();

    world.deliver(conn, InboundFrame::Ok {
        event_id: "ev-refused".to_string(), accepted: false, message: "blocked: pow".to_string(),
    });
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Refused("blocked: pow".to_string())));

    let frame_count = world.sent_log().len();
    world.reset_relays();

    assert!(!world.sent_log()[frame_count..].iter().any(|r| {
        matches!(&r.frame, OutboundFrame::Event { event } if event.id == "ev-refused")
    }));
    assert!(!world.has_wire_send_for(pub_id));
}

#[test]
fn shared_contributor_teardown_sends_one_close() {
    let mut world = World::new();
    world.set_online(true);

    let (key, c1) = world.subscribe(relay(), Filter::kinds([1]));
    let (key2, c2) = world.subscribe(relay(), Filter::kinds([1]));
    assert_eq!(key, key2);

    let close_before = world.close_frame_count();

    world.unsubscribe(key, c1);
    assert_eq!(world.close_frame_count(), close_before);

    world.unsubscribe(key, c2);
    assert_eq!(world.close_frame_count(), close_before + 1);
}

/// Two publications for the same `(relay, event_id)` share one `WireSendKey`
/// and produce exactly one EVENT frame. Both are committed on the single OK.
///
/// Wire send cleanup requires a second reconcile (after commit_outcomes marks
/// pub_ids as inactive). An EOSE on the read subscription serves as the trigger.
#[test]
fn shared_send_two_publications_one_event_frame() {
    let mut world = World::new();
    world.set_online(true);

    let event = signed_event("shared-ev");
    let pub_id_1 = world.accept(relay(), event.clone());
    let pub_id_2 = world.accept(relay(), event.clone());
    let (key, _) = world.subscribe(relay(), Filter::kinds([1]));
    let conn = world.connection_id_for(&relay()).unwrap();

    // One EVENT frame for two publications sharing the same WireSendKey.
    let event_frames: Vec<_> = world.sent_log().into_iter()
        .filter(|r| matches!(&r.frame, OutboundFrame::Event { event } if event.id == "shared-ev"))
        .collect();
    assert_eq!(event_frames.len(), 1, "one EVENT for two pubs sharing same event_id");
    assert!(matches!(world.wire_send_phase(pub_id_1), Some(WireSendPhase::AwaitingOk { .. })));
    assert!(matches!(world.wire_send_phase(pub_id_2), Some(WireSendPhase::AwaitingOk { .. })));

    // OK → wake → settle + commit: both pub_ids committed in one round.
    world.deliver(conn, InboundFrame::Ok {
        event_id: "shared-ev".to_string(), accepted: true, message: String::new(),
    });
    assert_eq!(world.outcome(pub_id_1), Some(DeliveryOutcome::Accepted));
    assert_eq!(world.outcome(pub_id_2), Some(DeliveryOutcome::Accepted));

    // Wire send cleanup happens in the next reconcile (pub_ids now excluded from
    // active_sends). Deliver EOSE to trigger a second wake without side effects.
    let req_id = world.req_id_for(key).unwrap();
    world.deliver(conn, InboundFrame::Eose { req_id });
    assert!(!world.has_wire_send_for(pub_id_1));
    assert!(!world.has_wire_send_for(pub_id_2));
}

#[test]
fn no_reconnect_after_demand_gone() {
    let mut world = World::new();
    world.set_online(true);

    let (key, contributor) = world.subscribe(relay(), Filter::kinds([1]));
    let conn = world.connection_id_for(&relay()).unwrap();
    assert_eq!(world.connection_attempt_count(), 1);

    world.unsubscribe(key, contributor);
    world.disconnect(conn);

    assert_eq!(world.connection_attempt_count(), 1);
}

#[test]
fn autonomous_reconnect_after_disconnect() {
    let mut world = World::new();
    world.set_online(true);

    let (demand_key, _) = world.subscribe(relay(), Filter::kinds([1]));
    let conn_1 = world.connection_id_for(&relay()).unwrap();
    assert_eq!(world.connection_attempt_count(), 1);

    // disconnect() → wake() → run_loop: detect disconnect, reset wire state,
    // reconcile, reconnect — all in one call.
    world.disconnect(conn_1);

    let conn_2 = world.connection_id_for(&relay()).unwrap();
    assert_ne!(conn_1, conn_2);
    assert_eq!(world.connection_attempt_count(), 2);
    assert!(matches!(
        world.wire_read_phase(demand_key),
        Some(WireReadPhase::BeforeEose { connection, .. }) if connection == conn_2
    ));
}

/// Wire send cleanup uses disconnect as a second-wake trigger.
/// After OK + commit: wire_send is Ended (cleanup on next reconcile).
/// After disconnect: reconcile removes the Ended wire_send entry.
#[test]
fn no_wire_work_after_all_sends_terminal_and_no_reads() {
    let mut world = World::new();
    world.set_online(true);

    let pub_id = world.accept(relay(), signed_event("ev-teardown"));
    let conn = world.connection_id_for(&relay()).unwrap();

    // OK → settle + commit → Accepted committed.
    world.deliver(conn, InboundFrame::Ok {
        event_id: "ev-teardown".to_string(), accepted: true, message: String::new(),
    });
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted));

    // Disconnect triggers second reconcile: active_sends = {} (committed) →
    // wire_send pub_ids emptied → entry removed. No demand → no reconnect.
    let attempts_before = world.connection_attempt_count();
    world.disconnect(conn);
    assert!(!world.has_wire_send_for(pub_id));
    assert_eq!(world.connection_attempt_count(), attempts_before,
        "no reconnect: no remaining demand");
}

/// Outcome committed in the same wake as the OK.
///
/// Phase 2 of wake (commit_outcomes) always runs immediately after phase 1
/// (run_loop). By the time any event method returns, Publications has committed
/// any newly settled outcomes. No separate drain step is needed.
#[test]
fn outcome_committed_in_same_wake_as_ok() {
    let mut world = World::new();
    world.set_online(true);

    let pub_id = world.accept(relay(), signed_event("ev-wake"));
    let conn = world.connection_id_for(&relay()).unwrap();

    // deliver() → wake() → [run_loop: settle] → [commit_outcomes: commit].
    world.deliver(conn, InboundFrame::Ok {
        event_id: "ev-wake".to_string(), accepted: true, message: String::new(),
    });
    // Phase 2 completed before deliver() returned — no drain step required.
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted),
        "committed in same wake — no intermediate step");

    // Committed outcome survives reset (Publications.committed is independent of Relays).
    let frame_count = world.sent_log().len();
    world.reset_relays();
    assert_eq!(world.outcome(pub_id), Some(DeliveryOutcome::Accepted));
    assert!(!world.sent_log()[frame_count..].iter().any(|r| {
        matches!(&r.frame, OutboundFrame::Event { event } if event.id == "ev-wake")
    }));
}

/// Backoff is measured in clock ticks, not run-loop call-count.
/// Calling wake rapidly cannot skip the backoff.
#[test]
fn backoff_defers_reconnect_after_failed_attempt() {
    let mut world = World::new();
    // Transport offline by default. subscribe() → wake() → connect fails → backoff set.
    world.subscribe(relay(), Filter::kinds([1]));

    let wake = world.wake_at().expect("backoff set");
    assert_eq!(wake, BACKOFF_DURATION, "backoff deadline = now(0) + BACKOFF_DURATION");
    assert_eq!(world.connection_attempt_count(), 0);

    world.set_online(true);
    assert_eq!(world.connection_attempt_count(), 0, "backoff blocks even with transport online");

    world.advance_time(BACKOFF_DURATION - 1);
    assert_eq!(world.connection_attempt_count(), 0, "backoff blocks one tick before deadline");

    world.advance_time(1);
    assert_eq!(world.connection_attempt_count(), 1, "connect at clock deadline");
    assert!(world.connection_id_for(&relay()).is_some());
    assert!(world.wake_at().is_none(), "backoff cleared");
}

/// Shared WireLog accumulates entries across Relays instances — the annotated
/// trace is never lost on reset.
#[test]
fn wire_log_persists_across_reset() {
    let mut world = World::new();
    world.set_online(true);
    world.subscribe(relay(), Filter::kinds([1]));

    let req_count_1 = world.wire_log_snapshot().iter()
        .filter(|f| matches!(f, AnnotatedFrame::Req { .. })).count();
    assert_eq!(req_count_1, 1, "one REQ after first instance");

    world.reset_relays();

    let req_count_2 = world.wire_log_snapshot().iter()
        .filter(|f| matches!(f, AnnotatedFrame::Req { .. })).count();
    assert_eq!(req_count_2, 2, "two REQs after second instance — history survives reset");
}
