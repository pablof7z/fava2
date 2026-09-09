//! W7: Slow observer isolation — unpolled watch receiver.
//!
//! Exercises one case: an unpolled `watch::Receiver` from a retained subscription.
//! Does it block or slow down other subscriptions' accept path?
//!
//! Background:
//! - `consume_change` calls `node.signal.send_replace(revision)` for each updated
//!   subscription. `watch::Sender::send_replace` does NOT block when receivers are
//!   behind — it overwrites the last value (lossy).
//! - A HELD watch borrow (calling `borrow()` and holding the guard across an await
//!   point) DOES block writers. This test does NOT hold a borrow.
//!
//! Measurement:
//! - All 20 handles share ONE wildcard query node (same BTreeMap key = shared sender).
//! - "all_polled": after each accept(), poll ALL 20 handles until each confirms the
//!   update. Timer: accept() call start → last of 20 handles confirmed.
//! - "one_unpolled": handles[0] is NEVER polled. After each accept(), poll handles[1..20]
//!   until each confirms the update. Timer: accept() call start → last of 19 polled
//!   handles confirmed.
//! - Events are pre-built before any timing to exclude Schnorr signing cost.
//! - Deadline failures panic (not silently ignored).
//!
//! Not measured:
//! - Slow application callback isolation (no public callback path).
//! - Held-borrow writer blocking (requires borrow() held across a yield point).
//! - Backpressure from many distinct unpolled nodes (only one shared node tested).

use std::time::{Duration, Instant};

use fava_api_perf_spike::{Stats, print_table, raw_output_path, write_raw_samples};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock};
use fava_subscriptions::{Query, Subscriptions};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};

#[tokio::test]
async fn slow_consumer() {
    let n_subs = 20usize;
    let n_accepts = 50usize;
    let warmup = 5usize;

    println!();
    println!("## W7: Slow observer isolation");
    println!();
    println!(
        "Setup: {} subs on ONE shared wildcard node; events pre-built before timing.",
        n_subs
    );
    println!(
        "Warmup: {} accepts per config (not timed; excluded from measurement).",
        warmup
    );
    println!("Keys: OS-random (secp256k1/OsRng); event IDs/signatures differ per run.");
    println!("all_polled: all 20 handles polled after each accept.");
    println!("one_unpolled: handles[0] never polled; handles[1..20] polled after each accept.");
    println!("Timer: accept() call start → last polled handle confirmed advanced.");
    println!("Deadline failures panic (not silently ignored).");
    println!();
    println!("Not measured: slow-callback isolation (no public callback path).");
    println!("Not measured: held-borrow writer blocking (requires borrow() held across await).");
    println!();

    let accept_keys = Keys::generate();

    // Pre-build ALL events before entering any timing loop to exclude signing cost.
    // Setup: sign 2*(warmup + n_accepts) events upfront; timed here, excluded from measurement.
    let t_setup = Instant::now();
    let warmup_a_events: Vec<_> = (0..warmup)
        .map(|w| {
            EventBuilder::new(Kind::TextNote, &format!("warmup-a-{w}"))
                .custom_created_at(Timestamp::from_secs(500_000 + w as u64))
                .finalize(&accept_keys)
                .unwrap()
        })
        .collect();
    let base_events: Vec<_> = (0..n_accepts)
        .map(|i| {
            EventBuilder::new(Kind::TextNote, &format!("base-{i}"))
                .custom_created_at(Timestamp::from_secs(2_000_000 + i as u64))
                .finalize(&accept_keys)
                .unwrap()
        })
        .collect();
    let warmup_b_events: Vec<_> = (0..warmup)
        .map(|w| {
            EventBuilder::new(Kind::TextNote, &format!("warmup-b-{w}"))
                .custom_created_at(Timestamp::from_secs(500_000 + w as u64))
                .finalize(&accept_keys)
                .unwrap()
        })
        .collect();
    let slow_events: Vec<_> = (0..n_accepts)
        .map(|i| {
            EventBuilder::new(Kind::TextNote, &format!("slow-{i}"))
                .custom_created_at(Timestamp::from_secs(3_000_000 + i as u64))
                .finalize(&accept_keys)
                .unwrap()
        })
        .collect();

    println!(
        "  setup: pre-built {} events (2×warmup + 2×n_accepts) in {:.1}ms",
        2 * (warmup + n_accepts),
        t_setup.elapsed().as_secs_f64() * 1000.0
    );

    let make_setup = || {
        let clock = ManualClock::new(Timestamp::from_secs(1_000_000));
        let events = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
        let subs = Subscriptions::new(events.clone());
        let q = Query::routed([Filter::new()]).unwrap();
        let handles: Vec<_> = (0..n_subs)
            .map(|_| subs.subscribe(q.clone()).unwrap())
            .collect();
        (events, subs, handles)
    };

    // --- all_polled: every handle is polled after each accept ---
    let (events_base, _subs_base, handles_base) = make_setup();

    for event in warmup_a_events {
        events_base.accept(event, None).unwrap();
        let deadline = Instant::now() + Duration::from_millis(500);
        for h in &handles_base {
            let rem = deadline.saturating_duration_since(Instant::now());
            tokio::time::timeout(rem, h.changed())
                .await
                .expect("all_polled warmup: handle did not signal within 500ms");
        }
    }

    let mut baseline_latencies = Vec::with_capacity(n_accepts);
    for (i, event) in base_events.into_iter().enumerate() {
        let t0 = Instant::now();
        events_base.accept(event, None).unwrap();
        let deadline = t0 + Duration::from_millis(500);
        for h in &handles_base {
            let rem = deadline.saturating_duration_since(Instant::now());
            tokio::time::timeout(rem, h.changed())
                .await
                .unwrap_or_else(|_| panic!("all_polled: handle did not signal (i={i})"));
        }
        baseline_latencies.push(t0.elapsed());
    }
    drop(handles_base);

    // --- one_unpolled: handles[0] is NEVER polled; handles[1..n_subs] are polled ---
    let (events_slow, _subs_slow, handles_slow) = make_setup();

    for event in warmup_b_events {
        events_slow.accept(event, None).unwrap();
        let deadline = Instant::now() + Duration::from_millis(500);
        for h in &handles_slow[1..] {
            let rem = deadline.saturating_duration_since(Instant::now());
            tokio::time::timeout(rem, h.changed())
                .await
                .expect("one_unpolled warmup: polled handle did not signal within 500ms");
        }
        // handles_slow[0] is never polled — it accumulates unread notifications.
    }

    let mut slow_latencies = Vec::with_capacity(n_accepts);
    for (i, event) in slow_events.into_iter().enumerate() {
        let t0 = Instant::now();
        events_slow.accept(event, None).unwrap();
        let deadline = t0 + Duration::from_millis(500);
        for h in &handles_slow[1..] {
            let rem = deadline.saturating_duration_since(Instant::now());
            tokio::time::timeout(rem, h.changed())
                .await
                .unwrap_or_else(|_| panic!("one_unpolled: polled handle did not signal (i={i})"));
        }
        // handles_slow[0] is never polled throughout the entire measurement.
        slow_latencies.push(t0.elapsed());
    }
    drop(handles_slow);

    let base_stats = Stats::compute(baseline_latencies.clone());
    let slow_stats = Stats::compute(slow_latencies.clone());

    let headers = &[
        "config",
        "handles_polled",
        "accept_p50_us",
        "accept_p90_us",
        "accept_mean_us",
        "samples",
    ];
    let rows: Vec<Vec<String>> = vec![
        vec![
            "all_polled".into(),
            n_subs.to_string(),
            format!("{:.1}", base_stats.p50_us()),
            format!("{:.1}", base_stats.p90_us()),
            format!("{:.1}", base_stats.mean_us()),
            base_stats.count.to_string(),
        ],
        vec![
            "one_unpolled".into(),
            (n_subs - 1).to_string(),
            format!("{:.1}", slow_stats.p50_us()),
            format!("{:.1}", slow_stats.p90_us()),
            format!("{:.1}", slow_stats.mean_us()),
            slow_stats.count.to_string(),
        ],
    ];

    print_table(headers, &rows);

    println!();
    println!("Expectation: latency distributions comparable between configs.");
    println!("watch::send_replace does not block when receivers are behind.");
    println!("A held borrow across an await would block a writer — not exercised here.");
    println!(
        "Note: all handles share ONE node; polling 20 vs 19 differs by one cheap channel poll."
    );

    write_raw_samples(
        &raw_output_path("w7_slow_consumer.csv"),
        &["config"],
        &[
            (vec!["all_polled".into()], baseline_latencies),
            (vec!["one_unpolled".into()], slow_latencies),
        ],
    );
}
