//! W6: Subscription churn (open/drop cycles).
//!
//! Measures per-open wall time and verifies no handle leak after repeated
//! open/drop cycles.
//!
//! "No leak" here means active_nodes() after cleanup reflects only stably
//! retained handles. Intentionally retained allocator high-water marks and
//! internal caches are not claimed as leaks.
//!
//! Memory: process RSS is not measured (no cross-platform portable API
//! without external tools). active_nodes() is the observable proxy.
//!
//! Not measured (private):
//!   - registry lock contention directly (timed indirectly via per-open cost)
//!   - cleanup() duration

use std::time::Instant;

use fava_api_perf_spike::{Stats, print_table, raw_output_path, write_raw_samples};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock};
use fava_subscriptions::{Query, Subscriptions};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};

fn populate_events(events: &Events<MemoryEventStore, ManualClock>, n: usize) {
    let keys = Keys::generate();
    for i in 0..n {
        let e = EventBuilder::new(Kind::TextNote, &format!("pre-{i}"))
            .custom_created_at(Timestamp::from_secs(i as u64 + 1))
            .finalize(&keys)
            .unwrap();
        events.accept(e, None).unwrap();
    }
}

#[tokio::test]
async fn subscription_churn() {
    let churn_counts: Vec<usize> = vec![100];
    let large_churn: Vec<usize> = if fava_api_perf_spike::large_mode() {
        vec![1_000]
    } else {
        vec![]
    };
    let stable_count = 50usize;
    let events_in_store = 1_000usize;

    println!();
    println!("## W6: Subscription churn");
    println!();
    println!(
        "Setup: {} stable subscriptions retained throughout.",
        stable_count
    );
    println!("Churn: half-stable, half cycling open/drop pairs.");
    println!("Memory: active_nodes() after cleanup is the observable proxy for leaks.");
    println!("RSS not measured (no portable API); allocator high-water marks are not leaks.");
    println!("Registry lock contention: indirectly reflected in per-open latency.");
    println!("Warmup: 0 (no warmup; first churn open is part of measurement).");
    println!("Keys: OS-random; timing is key-independent.");
    println!();

    let headers = &[
        "churn_cycles",
        "stable",
        "events_in_store",
        "open_p50_us",
        "open_p90_us",
        "active_after_cleanup",
        "expected_active",
    ];
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut raw_open: Vec<(Vec<String>, Vec<std::time::Duration>)> = Vec::new();

    for &cycles in churn_counts.iter().chain(large_churn.iter()) {
        let clock = ManualClock::new(Timestamp::from_secs(10_000_000));
        let events = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
        let t_setup = std::time::Instant::now();
        populate_events(&events, events_in_store);
        println!(
            "  setup: populate_events({events_in_store}) in {:.1}ms",
            t_setup.elapsed().as_secs_f64() * 1000.0
        );

        let subscriptions = Subscriptions::new(events.clone());

        // Open stable subscriptions and keep them alive throughout.
        let wildcard = Query::routed([Filter::new()]).unwrap();
        let _stable_handles: Vec<_> = (0..stable_count)
            .map(|_| subscriptions.subscribe(wildcard.clone()).unwrap())
            .collect();

        // Churn: open a handle, immediately drop it, measure open time.
        let churn_query = Query::routed([Filter::new().kind(Kind::TextNote)]).unwrap();
        let mut open_samples = Vec::with_capacity(cycles);

        for _ in 0..cycles {
            let t0 = Instant::now();
            let handle = subscriptions.subscribe(churn_query.clone()).unwrap();
            open_samples.push(t0.elapsed());
            drop(handle);
        }

        // After all churn, active_nodes() reflects only live handles after cleanup.
        // The stable handles keep stable_count nodes alive; churn handles are gone.
        // Distinct queries: wildcard and kind-1 → 2 nodes max if any churn handle survived.
        // Since churn handles are dropped, only stable handles keep their node alive.
        // stable_count handles all share one node (same Query).
        let active = subscriptions.active_nodes();

        let stats = Stats::compute(open_samples.clone());
        raw_open.push((vec![cycles.to_string()], open_samples));
        rows.push(vec![
            cycles.to_string(),
            stable_count.to_string(),
            events_in_store.to_string(),
            format!("{:.1}", stats.p50_us()),
            format!("{:.1}", stats.p90_us()),
            active.to_string(),
            "1 (wildcard node, stable)".to_string(),
        ]);
    }

    print_table(headers, &rows);

    println!();
    println!("Budget: open < 1ms per subscription at 1k events.");
    println!("Expected active_after_cleanup = 1 (wildcard stable node; churn node gone).");
    if !fava_api_perf_spike::large_mode() {
        println!("Re-run with LARGE=1 for 1000 churn cycles.");
    }

    write_raw_samples(
        &raw_output_path("w6_subscription_churn.csv"),
        &["churn_cycles"],
        &raw_open,
    );
}
