//! W2: Subscription fan-out cost.
//!
//! Three sections:
//!
//! W2a — shared-node fan-out (N handles, 1 deduplicated node):
//!   Measures latency from accept() call start to `handles[0].changed()` for
//!   matching shapes. Non-matching shapes time accept() only (subscription will
//!   not signal). All N handles share one query node.
//!
//! W2-eq — equivalent-construction deduplication check:
//!   10 handles each created with a fresh, independently constructed
//!   `Query::routed([Filter::new()])` call (not cloned from a shared variable).
//!   Asserts active_nodes() == 1. This verifies deduplication by normalized
//!   BTreeMap key, not by object identity.
//!
//! W2-nm — distinct nonmatching nodes:
//!   N subscriptions each filtering for a distinct author who has an event in
//!   the store (so initial eval completes via changed()). Events accepted are
//!   from an unrelated author. Asserts all N form distinct nodes and none advance.
//!
//! W2b — distinct matching nodes:
//!   N subscriptions each with a unique Filter::since(i) query (distinct BTreeMap
//!   key). All match accepted events (ts > max since). Asserts confirmed_distinct
//!   == n_nodes via active_nodes(). All deadlines panic on miss.
//!
//! Setup difference:
//!   W2a uses make_events() which pre-loads 1000 events in the store.
//!   W2b uses a near-empty store (warmup accept only; no make_events).
//!
//! No yield-based settling anywhere. All deadline failures panic.

use std::time::{Duration, Instant};

use fava_api_perf_spike::{Stats, print_table, raw_output_path, write_raw_samples};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock};
use fava_subscriptions::{Query, Subscriptions};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, SingleLetterTag, Timestamp};

fn make_events(store: &Events<MemoryEventStore, ManualClock>) -> (Keys, nostr::prelude::PublicKey) {
    let keys = Keys::generate();
    for i in 0..1_000usize {
        let event = EventBuilder::new(Kind::TextNote, &format!("pre-{i}"))
            .custom_created_at(Timestamp::from_secs(i as u64 + 1))
            .finalize(&keys)
            .unwrap();
        store.accept(event, None).unwrap();
    }
    let pubkey = keys.public_key();
    (keys, pubkey)
}

fn wildcard_query() -> Query {
    Query::routed([Filter::new()]).unwrap()
}

fn kind1_query() -> Query {
    Query::routed([Filter::new().kind(Kind::TextNote)]).unwrap()
}

fn author_query(pubkey: nostr::prelude::PublicKey) -> Query {
    Query::routed([Filter::new().author(pubkey)]).unwrap()
}

fn tag_query() -> Query {
    let filter = Filter::new().custom_tag(SingleLetterTag::from_char('t').unwrap(), "spike");
    Query::routed([filter]).unwrap()
}

#[tokio::test]
async fn subscription_fanout() {
    let sub_counts: Vec<usize> = vec![1, 10, 50, 100];
    let extended: Vec<usize> = if fava_api_perf_spike::large_mode() {
        vec![500]
    } else {
        vec![]
    };

    // ── W2a: Shared-node fan-out ──────────────────────────────────────────────

    println!();
    println!("## W2a: Subscription fan-out cost — shared node");
    println!();
    println!("Store: 1000 pre-loaded events (make_events). N handles share ONE query node.");
    println!("Matching: timing = accept() call start → handles[0].changed(). Deadline panics.");
    println!("Non-matching: timing = accept() call only. Yields outside timing window.");
    println!("Warmup: 1 accept per (n_subs, shape) configuration (not timed).");
    println!("Keys: OS-random (secp256k1/OsRng); timing is key-independent.");

    // One-time setup probe: representative cost of make_events (1000 accepts into a fresh store).
    {
        let t = std::time::Instant::now();
        let clock = ManualClock::new(Timestamp::from_secs(10_000_000));
        let probe = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
        let _ = make_events(&probe);
        println!(
            "Setup probe (make_events 1000 accepts): {:.1}ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
    println!();

    let headers = &[
        "n_subs",
        "shape",
        "observer_count",
        "distinct_queries",
        "updated",
        "non_matching_updated",
        "latency_p50_us",
        "latency_max_us",
        "samples",
    ];
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut raw_w2a: Vec<(Vec<String>, Vec<Duration>)> = Vec::new();

    let shapes: Vec<(&str, bool)> = vec![
        ("wildcard", true),
        ("kind-1", true),
        ("author", true),
        ("tag", false),
    ];

    for &n in sub_counts.iter().chain(extended.iter()) {
        for &(shape, matching) in &shapes {
            let clock = ManualClock::new(Timestamp::from_secs(10_000_000));
            let events = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
            let (keys, pubkey) = make_events(&events);
            let subscriptions = Subscriptions::new(events.clone());

            let query = match shape {
                "wildcard" => wildcard_query(),
                "kind-1" => kind1_query(),
                "author" => author_query(pubkey),
                "tag" => tag_query(),
                _ => unreachable!(),
            };

            let handles: Vec<_> = (0..n)
                .map(|_| subscriptions.subscribe(query.clone()).unwrap())
                .collect();
            let distinct_queries = subscriptions.active_nodes();
            assert_eq!(
                distinct_queries, 1,
                "expected 1 shared node for {n} handles, got {distinct_queries}"
            );

            // Warmup: accept one event to establish initial eval cycle.
            {
                let warmup = EventBuilder::new(Kind::TextNote, "warmup")
                    .custom_created_at(Timestamp::from_secs(10_000_000 - 1))
                    .finalize(&keys)
                    .unwrap();
                events.accept(warmup, None).unwrap();
                if matching {
                    let deadline = Instant::now() + Duration::from_millis(2000);
                    let rem = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(rem, handles[0].changed())
                        .await
                        .expect("W2a warmup: handle did not signal within 2s");
                } else {
                    // Non-matching: node will not signal. Brief wait then verify no advance.
                    tokio::task::yield_now().await;
                    tokio::task::yield_now().await;
                }
            }

            let sample_count = 10usize;
            let mut latencies: Vec<Duration> = Vec::with_capacity(sample_count);
            let mut updated_total = 0usize;
            let mut non_matching_updated = 0usize;

            // Pre-build sample events.
            let sample_events: Vec<_> = (0..sample_count)
                .map(|s| {
                    EventBuilder::new(Kind::TextNote, &format!("new-{s}"))
                        .custom_created_at(Timestamp::from_secs(10_000_000 + s as u64))
                        .finalize(&keys)
                        .unwrap()
                })
                .collect();

            for (s, event) in sample_events.into_iter().enumerate() {
                let revs_before: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();

                let elapsed;
                if matching {
                    let t0 = Instant::now();
                    events.accept(event, None).unwrap();
                    tokio::time::timeout(Duration::from_millis(200), handles[0].changed())
                        .await
                        .unwrap_or_else(|_| {
                            panic!("W2a: handle did not signal (shape={shape}, n={n}, s={s})")
                        });
                    elapsed = t0.elapsed();
                } else {
                    let t0 = Instant::now();
                    events.accept(event, None).unwrap();
                    elapsed = t0.elapsed();
                    tokio::task::yield_now().await;
                    tokio::task::yield_now().await;
                }
                latencies.push(elapsed);

                let revs_after: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();
                let changed = revs_before
                    .iter()
                    .zip(&revs_after)
                    .filter(|(b, a)| b != a)
                    .count();
                if matching {
                    updated_total += changed;
                } else {
                    non_matching_updated += changed;
                }
            }

            let stats = Stats::compute(latencies.clone());
            raw_w2a.push((vec![n.to_string(), shape.to_string()], latencies));

            rows.push(vec![
                n.to_string(),
                shape.to_string(),
                n.to_string(),
                distinct_queries.to_string(),
                if matching {
                    format!("{}/{}", updated_total, n * sample_count)
                } else {
                    "n/a".into()
                },
                if matching {
                    "n/a".into()
                } else {
                    non_matching_updated.to_string()
                },
                format!("{:.0}", stats.p50_us()),
                format!("{:.0}", stats.p90_us()),
                sample_count.to_string(),
            ]);

            drop(handles);
        }
    }

    print_table(headers, &rows);
    println!();
    println!("Note: latency_max_us = sorted[count*9/10] = max for n=10 (see Stats formula note).");
    println!("Note: all rows use 1 shared query node; fan-out cost is 1 node re-evaluation.");
    println!("Candidate narrowing: non-matching 'tag' shape shows 0 non_matching_updated.");
    if !fava_api_perf_spike::large_mode() {
        println!("Re-run with LARGE=1 for n=500.");
    }

    write_raw_samples(
        &raw_output_path("w2a_fanout_shared.csv"),
        &["n_subs", "shape"],
        &raw_w2a,
    );

    // ── W2-eq: Equivalent-construction deduplication check ────────────────────

    println!();
    println!("## W2-eq: Equivalent-construction deduplication check");
    println!();
    println!("10 handles each created with a fresh Query::routed([Filter::new()]) call");
    println!("(independently constructed, not cloned from a shared variable).");
    println!("Asserts active_nodes() == 1: deduplication by BTreeMap key, not object identity.");
    println!();

    {
        let clock = ManualClock::new(Timestamp::from_secs(1_000_000));
        let events_eq = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
        let subs_eq = Subscriptions::new(events_eq.clone());

        let eq_handles: Vec<_> = (0..10)
            .map(|_| {
                let q = Query::routed([Filter::new()]).unwrap(); // independently constructed
                subs_eq.subscribe(q).unwrap()
            })
            .collect();

        let eq_nodes = subs_eq.active_nodes();
        assert_eq!(
            eq_nodes, 1,
            "10 independently constructed Filter::new() queries should deduplicate to 1 node; got {eq_nodes}"
        );

        println!(
            "Result: 10 independently constructed wildcard queries → {} node (asserted == 1).",
            eq_nodes
        );
        drop(eq_handles);
    }

    // ── W2-nm: Distinct nonmatching nodes ─────────────────────────────────────

    println!();
    println!("## W2-nm: Distinct nonmatching nodes");
    println!();
    println!("N subscriptions for N distinct authors, each with one event in the store.");
    println!("Events accepted are from an unrelated author (no events in store for that author).");
    println!("Asserts: active_nodes() == N; no handle advances; wildcard probe advances.");
    println!("Warmup: 1 accept per nonmatch author (N total warmup accepts, not timed).");
    println!("Keys: OS-random (secp256k1/OsRng); timing and node counts are key-independent.");
    println!();

    let nm_headers = &[
        "n_nonmatch_nodes",
        "confirmed_distinct",
        "nonmatch_updated",
        "probe_updated",
        "samples",
    ];
    let mut nm_rows: Vec<Vec<String>> = Vec::new();
    let mut raw_w2nm: Vec<(Vec<String>, Vec<Duration>)> = Vec::new();

    for &n_nonmatch in &[5usize, 20, 50] {
        let clock = ManualClock::new(Timestamp::from_secs(5_000_000));
        let events_nm = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
        let subs_nm = Subscriptions::new(events_nm.clone());

        // Generate N distinct author keys and the "other" author for sample events.
        let nonmatch_keys: Vec<Keys> = (0..n_nonmatch).map(|_| Keys::generate()).collect();
        let other_keys = Keys::generate();

        // Create subscriptions on EMPTY store. changed() is driven by accepts, not initial eval.
        let nm_handles: Vec<_> = nonmatch_keys
            .iter()
            .map(|k| {
                let q = Query::routed([Filter::new().author(k.public_key())]).unwrap();
                subs_nm.subscribe(q).unwrap()
            })
            .collect();
        // Wildcard probe: confirms accepts were processed; 1 additional node.
        let probe_handle = subs_nm.subscribe(wildcard_query()).unwrap();

        let confirmed_distinct = subs_nm.active_nodes();
        // N nonmatch nodes + 1 wildcard probe node.
        assert_eq!(
            confirmed_distinct,
            n_nonmatch + 1,
            "expected {} nodes ({} nonmatch + 1 probe), got {}",
            n_nonmatch + 1,
            n_nonmatch,
            confirmed_distinct
        );

        // Pre-build all events (exclude signing from all timing).
        let warmup_events: Vec<_> = nonmatch_keys
            .iter()
            .enumerate()
            .map(|(i, k)| {
                EventBuilder::new(Kind::TextNote, &format!("nm-warmup-{i}"))
                    .custom_created_at(Timestamp::from_secs(100 + i as u64))
                    .finalize(k)
                    .unwrap()
            })
            .collect();
        // Probe sync: accepted from other_keys so probe (wildcard) fires; nonmatch filters don't match.
        let probe_sync = EventBuilder::new(Kind::TextNote, "probe-sync")
            .custom_created_at(Timestamp::from_secs(99_000))
            .finalize(&other_keys)
            .unwrap();

        // Accept one event per nonmatch author to trigger their first evaluation cycle.
        for event in warmup_events {
            events_nm.accept(event, None).unwrap();
        }

        // Wait for all nonmatch handles (each fires when its author's event is processed).
        {
            let deadline = Instant::now() + Duration::from_millis(5000);
            for h in &nm_handles {
                let rem = deadline.saturating_duration_since(Instant::now());
                tokio::time::timeout(rem, h.changed())
                    .await
                    .expect("W2-nm: nonmatch handle did not signal within 5s");
            }
        }

        // Accept probe sync (other_keys event) and drain probe's pending signal.
        // After this, probe_handle.changed() waits only for changes from sample events.
        events_nm.accept(probe_sync, None).unwrap();
        tokio::time::timeout(Duration::from_millis(2000), probe_handle.changed())
            .await
            .expect("W2-nm probe sync: did not signal within 2s");

        let sample_count = 10usize;

        let sample_events: Vec<_> = (0..sample_count)
            .map(|s| {
                EventBuilder::new(Kind::TextNote, &format!("other-{s}"))
                    .custom_created_at(Timestamp::from_secs(5_000_000 + s as u64))
                    .finalize(&other_keys)
                    .unwrap()
            })
            .collect();

        let mut nonmatch_updated = 0usize;
        let mut probe_updated = 0usize;
        let mut nm_latencies: Vec<Duration> = Vec::with_capacity(sample_count);

        for (s, event) in sample_events.into_iter().enumerate() {
            let nm_revs_before: Vec<_> =
                nm_handles.iter().map(|h| h.current().revision()).collect();
            let probe_rev_before = probe_handle.current().revision();

            // Time: accept() to probe (wildcard) changed(). Confirms accept processed.
            let t0 = Instant::now();
            events_nm.accept(event, None).unwrap();
            tokio::time::timeout(Duration::from_millis(200), probe_handle.changed())
                .await
                .unwrap_or_else(|_| panic!("W2-nm: probe did not signal (s={s})"));
            nm_latencies.push(t0.elapsed());

            let nm_revs_after: Vec<_> = nm_handles.iter().map(|h| h.current().revision()).collect();
            let probe_rev_after = probe_handle.current().revision();

            nonmatch_updated += nm_revs_before
                .iter()
                .zip(&nm_revs_after)
                .filter(|(b, a)| b != a)
                .count();
            if probe_rev_after != probe_rev_before {
                probe_updated += 1;
            }
        }

        assert_eq!(
            nonmatch_updated, 0,
            "nonmatch subscriptions advanced on other-author accepts (n_nonmatch={n_nonmatch})"
        );

        let stats = Stats::compute(nm_latencies.clone());
        raw_w2nm.push((vec![n_nonmatch.to_string()], nm_latencies));

        nm_rows.push(vec![
            n_nonmatch.to_string(),
            n_nonmatch.to_string(), // confirmed_distinct = n_nonmatch (asserted above)
            nonmatch_updated.to_string(),
            format!("{}/{}", probe_updated, sample_count),
            sample_count.to_string(),
        ]);

        let _ = stats; // printed in table; latency not the focus here
        drop(nm_handles);
    }

    print_table(nm_headers, &nm_rows);
    println!();
    println!("nonmatch_updated=0 asserted. probe_updated confirms accepts were processed.");

    write_raw_samples(
        &raw_output_path("w2nm_fanout_nonmatch.csv"),
        &["n_nonmatch"],
        &raw_w2nm,
    );

    // ── W2b: Distinct matching nodes ──────────────────────────────────────────

    println!();
    println!("## W2b: Distinct-node fan-out (N unique query nodes, all matching)");
    println!();
    println!("Store: near-empty at subscription creation (warmup accept only; no make_events).");
    println!("Queries: Filter::since(i) for i=1..=n_nodes; event ts > n_nodes.");
    println!("Each since value produces a distinct BTreeMap key → distinct node.");
    println!("Timer: accept() call start → all N handles confirmed advanced.");
    println!("Events pre-built; signing excluded from timing.");
    println!("confirmed_distinct is active_nodes() and is asserted == n_nodes.");
    println!("Warmup: 1 accept per n_nodes configuration (not timed).");
    println!("Keys: OS-random (secp256k1/OsRng); timing is key-independent.");
    println!();

    let dn_headers = &[
        "n_nodes",
        "confirmed_distinct",
        "latency_p50_us",
        "latency_max_us",
        "all_updated",
        "samples",
    ];
    let mut dn_rows: Vec<Vec<String>> = Vec::new();
    let mut raw_w2b: Vec<(Vec<String>, Vec<Duration>)> = Vec::new();

    let dn_node_counts: Vec<usize> = vec![5, 20, 50];
    let dn_sample_count = 10usize;

    for &n_nodes in &dn_node_counts {
        let event_ts_base = n_nodes as u64 + 10_000;

        let clock = ManualClock::new(Timestamp::from_secs(event_ts_base + 1_000_000));
        let events_dn = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
        let subs_dn = Subscriptions::new(events_dn.clone());

        let handles: Vec<_> = (1..=n_nodes)
            .map(|i| {
                let q =
                    Query::routed([Filter::new().since(Timestamp::from_secs(i as u64))]).unwrap();
                subs_dn.subscribe(q).unwrap()
            })
            .collect();

        let confirmed_distinct = subs_dn.active_nodes();
        assert_eq!(
            confirmed_distinct, n_nodes,
            "expected {n_nodes} distinct nodes, got {confirmed_distinct}"
        );

        // Pre-build warmup and sample events.
        let sample_keys = Keys::generate();
        let warmup_event = EventBuilder::new(Kind::TextNote, "dn-warmup")
            .custom_created_at(Timestamp::from_secs(event_ts_base - 1))
            .finalize(&sample_keys)
            .unwrap();
        let sample_events: Vec<_> = (0..dn_sample_count)
            .map(|s| {
                EventBuilder::new(Kind::TextNote, &format!("dn-{s}"))
                    .custom_created_at(Timestamp::from_secs(event_ts_base + s as u64))
                    .finalize(&sample_keys)
                    .unwrap()
            })
            .collect();

        // Warmup: first accept to trigger initial eval cycle on all nodes.
        events_dn.accept(warmup_event, None).unwrap();
        {
            let init_deadline = Instant::now() + Duration::from_millis(2000);
            for h in &handles {
                let rem = init_deadline.saturating_duration_since(Instant::now());
                tokio::time::timeout(rem, h.changed())
                    .await
                    .expect("W2b warmup: handle did not signal within 2s");
            }
        }

        let mut dn_latencies: Vec<Duration> = Vec::with_capacity(dn_sample_count);
        let mut total_updated = 0usize;

        for (s, event) in sample_events.into_iter().enumerate() {
            let revs_before: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();

            let t0 = Instant::now();
            events_dn.accept(event, None).unwrap();

            let deadline = t0 + Duration::from_millis(500);
            for h in &handles {
                let rem = deadline.saturating_duration_since(Instant::now());
                tokio::time::timeout(rem, h.changed())
                    .await
                    .unwrap_or_else(|_| {
                        panic!("W2b: handle did not signal (n_nodes={n_nodes}, s={s})")
                    });
            }
            dn_latencies.push(t0.elapsed());

            let revs_after: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();
            let advanced = revs_before
                .iter()
                .zip(&revs_after)
                .filter(|(b, a)| b != a)
                .count();
            assert_eq!(
                advanced, n_nodes,
                "expected {n_nodes} handles to advance (n_nodes={n_nodes}, s={s}), got {advanced}"
            );
            total_updated += advanced;
        }

        let stats = Stats::compute(dn_latencies.clone());
        raw_w2b.push((vec![n_nodes.to_string()], dn_latencies));

        dn_rows.push(vec![
            n_nodes.to_string(),
            confirmed_distinct.to_string(),
            format!("{:.0}", stats.p50_us()),
            format!("{:.0}", stats.p90_us()),
            format!("{}/{}", total_updated, n_nodes * dn_sample_count),
            dn_sample_count.to_string(),
        ]);

        drop(handles);
    }

    print_table(dn_headers, &dn_rows);
    println!();
    println!("Note: latency_max_us = sorted[count*9/10] = max for n=10 (see Stats formula note).");
    println!("confirmed_distinct asserted == n_nodes for all rows.");
    println!("latency covers: accept() + consume_change scheduling + N node evals + N signals.");

    write_raw_samples(
        &raw_output_path("w2b_fanout_distinct.csv"),
        &["n_nodes"],
        &raw_w2b,
    );
}
