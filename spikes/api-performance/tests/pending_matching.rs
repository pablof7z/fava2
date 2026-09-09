//! W4: Pending-item matching.
//!
//! Two sections:
//!
//! W4a — shared-node (original):
//!   n_subs handles all sharing ONE wildcard query node. Measures latency from
//!   publish_as() call start to the shared node signaling handles[0].changed().
//!   Asserts all n_subs handles advance (same watch sender). No yield settling.
//!
//! W4b — distinct nodes (5 / 20 / 50 × 0 / 10 / 50 / 200 initial pending):
//!   N subscriptions each with Filter::kinds([Kind::TextNote, Kind::Custom(1000+i)]).
//!   Each distinct kinds set is a distinct BTreeMap key → N distinct nodes.
//!   All filters include Kind::TextNote → match unsigned pending kind-1 publications
//!   (pending_matches_filter checks kinds; no finalized timestamp required).
//!   Trigger: publish_as() unsigned kind-1 EventBuilder, Some(author), no signer
//!   in Accounts → WaitingForSigner, pending_projection() == true.
//!   Asserts: active_nodes() == N; all N handles advance; trigger publication
//!   appears in every handle's pending() by publication_id.
//!   Timer: publish_as() call start → all N handles confirmed via changed().
//!
//! Pending setup (both sections):
//!   publish_as(input, Some(pubkey)) with no signer in Accounts → publications
//!   stay in WaitingForSigner indefinitely (unsigned pending projections).
//!
//! No yield-based settling. All deadline failures panic.

use std::time::{Duration, Instant};

use fava_accounts::Accounts;
use fava_api_perf_spike::{Stats, print_table, raw_output_path, write_raw_samples};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock};
use fava_publications::{MemoryPublicationStore, PublicationInput, Publications, WriteRelays};
use fava_subscriptions::{Query, Subscriptions};
use nostr::prelude::{EventBuilder, Filter, Keys, Kind, Timestamp};

#[tokio::test]
async fn pending_matching() {
    // ── W4a: Shared-node ─────────────────────────────────────────────────────

    let pending_counts: Vec<usize> = vec![0, 10, 50, 200];
    let large_pending: Vec<usize> = if fava_api_perf_spike::large_mode() {
        vec![1_000]
    } else {
        vec![]
    };
    let sub_counts: Vec<usize> = vec![10, 50];

    println!();
    println!("## W4a: Pending-item matching — shared node");
    println!();
    println!("n_subs handles share ONE shared wildcard query node.");
    println!("Fan-out: 1 node re-evaluation, not n_subs independent scans.");
    println!("Latency: publish_as() call start → shared wildcard node signals handles[0].");
    println!("Asserts: all n_subs handles advance per sample (same watch sender).");
    println!("No yield settling; deadline panics on miss.");
    println!();

    let headers = &[
        "pending",
        "subs",
        "total_queued",
        "unsigned_pending",
        "latency_p50_us",
        "latency_max_us",
        "samples",
    ];
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut raw_w4a: Vec<(Vec<String>, Vec<Duration>)> = Vec::new();

    for &n_pending in pending_counts.iter().chain(large_pending.iter()) {
        for &n_subs in &sub_counts {
            let clock = ManualClock::new(Timestamp::from_secs(1_000_000));
            let events = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
            let pub_store = MemoryPublicationStore::default();
            let accounts = Accounts::new();
            let publications =
                Publications::with_clock(pub_store, accounts.clone(), events.clone()).unwrap();

            let author_keys = Keys::generate();
            let author = author_keys.public_key();

            for i in 0..n_pending {
                publications
                    .publish_as(
                        PublicationInput::builder(
                            EventBuilder::new(Kind::TextNote, &format!("pending-{i}")),
                            WriteRelays::Routed,
                        ),
                        Some(author),
                    )
                    .unwrap();
            }

            let subscriptions = Subscriptions::with_accounts_and_publications(
                events.clone(),
                accounts,
                publications.clone(),
            );

            let wildcard = Query::routed([Filter::new()]).unwrap();
            let handles: Vec<_> = (0..n_subs)
                .map(|_| subscriptions.subscribe(wildcard.clone()).unwrap())
                .collect();

            let shared_nodes = subscriptions.active_nodes();
            assert_eq!(
                shared_nodes, 1,
                "expected 1 shared wildcard node, got {shared_nodes}"
            );

            // Warmup: publish one item and wait for all handles to signal.
            {
                publications
                    .publish_as(
                        PublicationInput::builder(
                            EventBuilder::new(Kind::TextNote, "warmup"),
                            WriteRelays::Routed,
                        ),
                        Some(author),
                    )
                    .unwrap();
                let deadline = Instant::now() + Duration::from_millis(2000);
                for h in &handles {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(rem, h.changed())
                        .await
                        .expect("W4a warmup: handle did not signal within 2s");
                }
            }

            let sample_count = 5usize;
            let mut latencies: Vec<Duration> = Vec::with_capacity(sample_count);

            for s in 0..sample_count {
                let revs_before: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();

                let t0 = Instant::now();
                publications
                    .publish_as(
                        PublicationInput::builder(
                            EventBuilder::new(Kind::TextNote, &format!("trigger-{s}")),
                            WriteRelays::Routed,
                        ),
                        Some(author),
                    )
                    .unwrap();

                tokio::time::timeout(Duration::from_secs(2), handles[0].changed())
                    .await
                    .expect("W4a: subscription node did not signal within 2s");
                let elapsed = t0.elapsed();
                latencies.push(elapsed);

                let revs_after: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();
                let advanced = revs_before
                    .iter()
                    .zip(&revs_after)
                    .filter(|(b, a)| b != a)
                    .count();
                assert_eq!(
                    advanced, n_subs,
                    "expected all {n_subs} handles to advance (n_pending={n_pending}, s={s}), got {advanced}"
                );
            }

            let snap = publications.current();
            let total_queued = snap.publications().count();
            let unsigned_pending = snap
                .publications()
                .filter(|p| p.pending_projection())
                .count();

            let stats = Stats::compute(latencies.clone());
            raw_w4a.push((vec![n_pending.to_string(), n_subs.to_string()], latencies));

            rows.push(vec![
                n_pending.to_string(),
                n_subs.to_string(),
                total_queued.to_string(),
                unsigned_pending.to_string(),
                format!("{:.0}", stats.p50_us()),
                format!("{:.0}", stats.max_us()),
                sample_count.to_string(),
            ]);

            drop(handles);
        }
    }

    print_table(headers, &rows);
    println!();
    println!("Note: n_subs has negligible effect → confirms 1 shared node, not n_subs scans.");
    if !fava_api_perf_spike::large_mode() {
        println!("Re-run with LARGE=1 for n_pending=1000.");
    }

    write_raw_samples(
        &raw_output_path("w4a_pending_shared.csv"),
        &["n_pending", "n_subs"],
        &raw_w4a,
    );

    // ── W4b: Distinct nodes ──────────────────────────────────────────────────

    println!();
    println!(
        "## W4b: Distinct nodes — unsigned pending fan-out (5/20/50 nodes × 0/10/50/200 pending)"
    );
    println!();
    println!("N subscriptions each with Filter::kinds([Kind::TextNote, Kind::Custom(1000+i)]).");
    println!("Each distinct kinds set is a distinct BTreeMap key → N distinct nodes.");
    println!("All filters include Kind::TextNote → match unsigned pending kind-1 publications.");
    println!("Trigger: publish_as() unsigned kind-1 EventBuilder, Some(author), no signer");
    println!("         in Accounts → WaitingForSigner, pending_projection() == true.");
    println!("Asserts: active_nodes() == N; all N handles advance; trigger in all pending().");
    println!("Timer: publish_as() call start → all N handles confirmed via changed().");
    println!("No yield settling; deadline panics on miss.");
    println!();

    let dn_headers = &[
        "n_nodes",
        "n_pending",
        "confirmed_distinct",
        "latency_p50_us",
        "latency_max_us",
        "all_updated",
        "samples",
    ];
    let mut dn_rows: Vec<Vec<String>> = Vec::new();
    let mut raw_w4b: Vec<(Vec<String>, Vec<Duration>)> = Vec::new();

    let dn_node_counts: Vec<usize> = vec![5, 20, 50];
    let dn_pending_counts: Vec<usize> = vec![0, 10, 50, 200];
    let dn_sample_count = 5usize;

    for &n_nodes in &dn_node_counts {
        for &n_pending in &dn_pending_counts {
            let events_dn = Events::new(MemoryEventStore::new()).unwrap();
            let pub_store_dn = MemoryPublicationStore::default();
            let accounts_dn = Accounts::new();
            let publications_dn =
                Publications::new(pub_store_dn, accounts_dn.clone(), events_dn.clone()).unwrap();

            let author_keys = Keys::generate();
            let author = author_keys.public_key();

            // Populate initial pending backlog: unsigned kind-1, WaitingForSigner.
            for i in 0..n_pending {
                publications_dn
                    .publish_as(
                        PublicationInput::builder(
                            EventBuilder::new(Kind::TextNote, &format!("bg-{i}")),
                            WriteRelays::Routed,
                        ),
                        Some(author),
                    )
                    .unwrap();
            }

            let subs_dn = Subscriptions::with_accounts_and_publications(
                events_dn.clone(),
                accounts_dn,
                publications_dn.clone(),
            );

            // N distinct subscriptions: kinds=[TextNote, Custom(1000+i)] each a distinct BTreeMap key.
            let handles: Vec<_> = (0..n_nodes)
                .map(|i| {
                    let q = Query::routed([
                        Filter::new().kinds([Kind::TextNote, Kind::Custom(1000 + i as u16)])
                    ])
                    .unwrap();
                    subs_dn.subscribe(q).unwrap()
                })
                .collect();

            let confirmed_distinct = subs_dn.active_nodes();
            assert_eq!(
                confirmed_distinct, n_nodes,
                "W4b: expected {n_nodes} distinct nodes, got {confirmed_distinct}"
            );

            // Warmup: one unsigned pub → wait for all N handles, verify pending inclusion.
            {
                let warmup_pub = publications_dn
                    .publish_as(
                        PublicationInput::builder(
                            EventBuilder::new(Kind::TextNote, "warmup"),
                            WriteRelays::Routed,
                        ),
                        Some(author),
                    )
                    .unwrap();
                assert!(
                    warmup_pub.current().unwrap().pending_projection(),
                    "W4b warmup: expected pending_projection true \
                     (n_nodes={n_nodes}, n_pending={n_pending})"
                );
                let warmup_id = warmup_pub.id();
                let deadline = Instant::now() + Duration::from_millis(2000);
                for h in &handles {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(rem, h.changed())
                        .await
                        .expect("W4b warmup: handle did not signal within 2s");
                }
                for (i, h) in handles.iter().enumerate() {
                    let state = h.current();
                    assert!(
                        state
                            .pending()
                            .iter()
                            .any(|p| p.publication_id() == warmup_id),
                        "W4b warmup: handle {i} missing warmup pub in pending \
                         (n_nodes={n_nodes}, n_pending={n_pending})"
                    );
                }
            }

            let mut latencies: Vec<Duration> = Vec::with_capacity(dn_sample_count);
            let mut total_updated = 0usize;

            for s in 0..dn_sample_count {
                let revs_before: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();

                let t0 = Instant::now();
                let trigger_pub = publications_dn
                    .publish_as(
                        PublicationInput::builder(
                            EventBuilder::new(Kind::TextNote, &format!("trigger-{s}")),
                            WriteRelays::Routed,
                        ),
                        Some(author),
                    )
                    .unwrap();

                let deadline = t0 + Duration::from_millis(500);
                for h in &handles {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(rem, h.changed())
                        .await
                        .unwrap_or_else(|_| {
                            panic!(
                                "W4b: handle did not signal \
                             (n_nodes={n_nodes}, n_pending={n_pending}, s={s})"
                            )
                        });
                }
                latencies.push(t0.elapsed());

                // Verify trigger is an unsigned pending projection.
                assert!(
                    trigger_pub.current().unwrap().pending_projection(),
                    "W4b: trigger is not pending_projection \
                     (n_nodes={n_nodes}, n_pending={n_pending}, s={s})"
                );
                let trigger_id = trigger_pub.id();

                let revs_after: Vec<_> = handles.iter().map(|h| h.current().revision()).collect();
                let advanced = revs_before
                    .iter()
                    .zip(&revs_after)
                    .filter(|(b, a)| b != a)
                    .count();
                assert_eq!(
                    advanced, n_nodes,
                    "W4b: expected {n_nodes} handles to advance \
                     (n_nodes={n_nodes}, n_pending={n_pending}, s={s}), got {advanced}"
                );
                total_updated += advanced;

                // Verify trigger publication appears in every handle's pending snapshot.
                for (i, h) in handles.iter().enumerate() {
                    let state = h.current();
                    assert!(
                        state
                            .pending()
                            .iter()
                            .any(|p| p.publication_id() == trigger_id),
                        "W4b: handle {i} missing trigger in pending \
                         (n_nodes={n_nodes}, n_pending={n_pending}, s={s})"
                    );
                }
            }

            let stats = Stats::compute(latencies.clone());
            raw_w4b.push((vec![n_nodes.to_string(), n_pending.to_string()], latencies));

            dn_rows.push(vec![
                n_nodes.to_string(),
                n_pending.to_string(),
                confirmed_distinct.to_string(),
                format!("{:.0}", stats.p50_us()),
                format!("{:.0}", stats.max_us()),
                format!("{}/{}", total_updated, n_nodes * dn_sample_count),
                dn_sample_count.to_string(),
            ]);

            drop(handles);
        }
    }

    print_table(dn_headers, &dn_rows);
    println!();
    println!("confirmed_distinct asserted == n_nodes for all rows.");
    println!("Note: distinct kind sets (TextNote + Custom(1000+i)) form unique BTreeMap keys.");
    println!("Note: all filters match unsigned pending kind-1 publications via kinds check.");
    println!(
        "Note: at sample s, total pending in snapshot = n_pending + 1 (warmup) + s (prior triggers)."
    );

    write_raw_samples(
        &raw_output_path("w4b_pending_distinct.csv"),
        &["n_nodes", "n_pending"],
        &raw_w4b,
    );
}
