//! W5: Kind-10002 subscription revision count under kind-1 accepts.
//!
//! Setup: 10 kind-1 subscriptions and 10 kind-10002 subscriptions. 100 kind-1
//! events accepted. Revision changes counted on both sets.
//!
//! Observable proxy: revision change count on each subscription group.
//! Limitation: cannot distinguish "evaluate was skipped by candidate narrowing"
//! from "evaluate was called and returned the same result." Both produce zero
//! revision changes. Direct access to `Registry::candidates()` and per-node
//! evaluate call counts is unavailable (private).
//!
//! Settling: no yield-based settling. Initial evaluation is established by
//! accepting one warmup event per subscription type and waiting for
//! `changed()` on each handle. All deadlines panic on miss.
//!
//! Not measured: network-level EOSE suppression (requires relay transport).

use std::time::{Duration, Instant};

use fava_api_perf_spike::{Stats, kind10002, print_table, raw_output_path, write_raw_samples};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock};
use fava_subscriptions::{Query, Subscriptions};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};

#[tokio::test]
async fn kind10002_negative() {
    let n_accepts = 100usize;
    let n_subs_per_kind = 10usize;

    let clock = ManualClock::new(Timestamp::from_secs(1_000_000));
    let events = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
    let subscriptions = Subscriptions::new(events.clone());

    // 10 authors with kind-10002 events in store.
    // Setup: 10 kind10002 accepts (timed below); not part of warmup or measurement.
    let authors: Vec<Keys> = (0..20).map(|_| Keys::generate()).collect();
    let t_setup = Instant::now();
    for (i, keys) in authors.iter().enumerate().take(10) {
        let e = kind10002(keys, 10 + i as u64);
        events.accept(e, None).unwrap();
    }
    println!(
        "Setup: 10 kind10002 accepts in {:.2}ms",
        t_setup.elapsed().as_secs_f64() * 1000.0
    );

    let kind1_query = Query::routed([Filter::new().kind(Kind::TextNote)]).unwrap();
    let kind10002_query = Query::routed([Filter::new().kind(Kind::Custom(10002))]).unwrap();

    let kind1_handles: Vec<_> = (0..n_subs_per_kind)
        .map(|_| subscriptions.subscribe(kind1_query.clone()).unwrap())
        .collect();
    let kind10002_handles: Vec<_> = (0..n_subs_per_kind)
        .map(|_| subscriptions.subscribe(kind10002_query.clone()).unwrap())
        .collect();

    let accept_keys = Keys::generate();

    // --- Warmup: establish first evaluation cycle on all handles ---
    // changed() fires on new accepts after subscription creation, not from initial eval.
    // Accept one kind-10002 event (from authors[10], not yet in store) to trigger
    // the kind10002 shared node; all 10 handles see this via the shared watch sender.
    {
        let kind10002_warmup = kind10002(&authors[10], 1_400_000);
        events.accept(kind10002_warmup, None).unwrap();
        let deadline = Instant::now() + Duration::from_millis(2000);
        for h in &kind10002_handles {
            let rem = deadline.saturating_duration_since(Instant::now());
            tokio::time::timeout(rem, h.changed())
                .await
                .expect("kind10002 warmup: handle did not signal within 2s");
        }
    }

    // kind1 subscriptions start with empty store for kind-1 → accept one warmup kind-1 event.
    let warmup_event = EventBuilder::new(Kind::TextNote, "warmup")
        .custom_created_at(Timestamp::from_secs(1_500_000))
        .finalize(&accept_keys)
        .unwrap();
    events.accept(warmup_event, None).unwrap();
    {
        let deadline = Instant::now() + Duration::from_millis(2000);
        for h in &kind1_handles {
            let rem = deadline.saturating_duration_since(Instant::now());
            tokio::time::timeout(rem, h.changed())
                .await
                .expect("kind1 warmup: handle did not signal within 2s");
        }
    }

    // Pre-build all sample events to exclude signing from timing.
    let sample_events: Vec<_> = (0..n_accepts)
        .map(|i| {
            EventBuilder::new(Kind::TextNote, &format!("kind1-{i}"))
                .custom_created_at(Timestamp::from_secs(2_000_000 + i as u64))
                .finalize(&accept_keys)
                .unwrap()
        })
        .collect();

    // --- Measurement ---
    let mut kind1_updates = 0usize;
    let mut kind10002_updates = 0usize;
    let mut accept_latencies: Vec<Duration> = Vec::with_capacity(n_accepts);

    for (i, event) in sample_events.into_iter().enumerate() {
        let k1_revs_before: Vec<_> = kind1_handles
            .iter()
            .map(|h| h.current().revision())
            .collect();
        let k10002_revs_before: Vec<_> = kind10002_handles
            .iter()
            .map(|h| h.current().revision())
            .collect();

        // Time: accept() call start → kind1 shared node signals.
        let t0 = Instant::now();
        events.accept(event, None).unwrap();
        tokio::time::timeout(Duration::from_millis(200), kind1_handles[0].changed())
            .await
            .unwrap_or_else(|_| panic!("kind1 handle did not signal (i={i})"));
        accept_latencies.push(t0.elapsed());

        let k1_after: Vec<_> = kind1_handles
            .iter()
            .map(|h| h.current().revision())
            .collect();
        let k10002_after: Vec<_> = kind10002_handles
            .iter()
            .map(|h| h.current().revision())
            .collect();

        kind1_updates += k1_revs_before
            .iter()
            .zip(&k1_after)
            .filter(|(b, a)| b != a)
            .count();
        kind10002_updates += k10002_revs_before
            .iter()
            .zip(&k10002_after)
            .filter(|(b, a)| b != a)
            .count();
    }

    let accept_stats = Stats::compute(accept_latencies.clone());

    println!();
    println!("## W5: Kind-10002 subscription revision count under kind-1 accepts");
    println!();
    println!(
        "Setup: {} kind-1 subs (1 shared node), {} kind-10002 subs (1 shared node); {} kind-1 accepts.",
        n_subs_per_kind, n_subs_per_kind, n_accepts
    );
    println!(
        "Warmup: 1 kind-10002 accept (triggers kind10002 handles via changed()); 1 kind-1 accept."
    );
    println!(
        "Keys: OS-random (secp256k1/OsRng); revision counts and latencies are key-independent."
    );
    println!("Timing: accept() call start → kind1_handles[0].changed(); deadline panics on miss.");
    println!();

    let headers = &["metric", "value", "expected"];
    let rows: Vec<Vec<String>> = vec![
        vec![
            "kind1_subscription_updates".into(),
            kind1_updates.to_string(),
            format!("~{}", n_accepts),
        ],
        vec![
            "kind10002_subscription_updates".into(),
            kind10002_updates.to_string(),
            "0".into(),
        ],
        vec![
            "accept_p50_us".into(),
            format!("{:.1}", accept_stats.p50_us()),
            "—".into(),
        ],
        vec![
            "accept_mean_us".into(),
            format!("{:.1}", accept_stats.mean_us()),
            "—".into(),
        ],
        vec!["accepts_measured".into(), n_accepts.to_string(), "—".into()],
    ];
    print_table(headers, &rows);

    println!();
    println!("Interpretation: kind10002_subscription_updates=0 is consistent with candidate");
    println!("narrowing by kind. Cannot distinguish 'evaluate skipped' from 'evaluate called,");
    println!("same empty result'. Network-level EOSE suppression not tested (no relay transport).");

    // Write raw accept latencies.
    write_raw_samples(
        &raw_output_path("w5_kind10002_negative.csv"),
        &["workload"],
        &[(vec!["W5".into()], accept_latencies)],
    );

    assert_eq!(
        kind10002_updates, 0,
        "kind-10002 subscriptions advanced on kind-1 accepts"
    );
}
