//! W4: Pending-item matching.
//!
//! Two sections:
//!
//! W4a — shared-node (original):
//!   n_subs handles all sharing ONE wildcard query node. Measures latency from
//!   publish() call start to the shared node signaling handles[0].changed().
//!   Asserts all n_subs handles advance (same watch sender). No yield settling.
//!
//! W4b — distinct nodes (5 / 20 / 50 × 0 / 10 / 50 / 200 initial pending):
//!   N subscriptions each with Filter::kinds([Kind::TextNote, Kind::Custom(1000+i)]).
//!   Each distinct kinds set is a distinct BTreeMap key → N distinct nodes.
//!   All filters include Kind::TextNote → every result view matches the unsigned
//!   pending kind-1 projections.
//!   Trigger: publish() an unsigned kind-1 EventBuilder with routed options and
//!   the author account → Signing, pending_projection() == true.
//!   Asserts all N result views advance and contain the trigger's exact unsigned
//!   event ID.
//!   Timer: publish() call start → all N handles confirmed via changed().
//!
//! Pending setup (both sections):
//!   publish(builder, PublishOptions { routing: true, account: Some(pubkey), .. })
//!   without advancing signing → unsigned pending projections.
//!
//! No yield-based settling. All deadline failures panic.

use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use fava_accounts::Accounts;
use fava_api_perf_spike::{Stats, print_table, raw_output_path, write_raw_samples};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{MemoryPublicationStore, Publications, PublishOptions};
use fava_signer_local::LocalSigner;
use fava_subscriptions::{Match, Subscriptions};
use nostr::prelude::{EventBuilder, EventId, Filter, Keys, Kind, PublicKey};

static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

fn event_owner() -> Events {
    let path = std::env::temp_dir().join(format!(
        "fava-api-performance-pending-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let store: SqliteEventStore = SqliteEventStore::create(path, Default::default()).unwrap();
    Events::new(store)
}

fn routed_as(account: PublicKey) -> PublishOptions {
    PublishOptions {
        routing: true,
        account: Some(account),
        ..PublishOptions::default()
    }
}

fn unsigned_ids(publications: &Publications<MemoryPublicationStore>) -> BTreeSet<EventId> {
    publications.unsigned().snapshot().keys().copied().collect()
}

fn new_unsigned_id(
    before: &BTreeSet<EventId>,
    publications: &Publications<MemoryPublicationStore>,
) -> EventId {
    let after = unsigned_ids(publications);
    let mut added = after.difference(before).copied();
    let id = added.next().expect("publication added one unsigned event");
    assert!(
        added.next().is_none(),
        "publication added only one unsigned event"
    );
    id
}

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
    println!("Latency: publish() call start → shared wildcard node signals handles[0].");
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
            let events = event_owner();
            let pub_store = MemoryPublicationStore::default();
            let accounts = Accounts::new();
            let author_keys = Keys::generate();
            let author = author_keys.public_key();
            accounts
                .add_signer(Arc::new(LocalSigner::new(author_keys)))
                .unwrap();
            let publications =
                Publications::new(pub_store, accounts.clone(), events.clone()).unwrap();

            for i in 0..n_pending {
                publications
                    .publish(
                        EventBuilder::new(Kind::TextNote, &format!("pending-{i}")),
                        routed_as(author),
                    )
                    .unwrap();
            }

            let subscriptions =
                Subscriptions::new(events.clone()).with_unsigned(publications.unsigned());

            let handles: Vec<_> = (0..n_subs)
                .map(|_| subscriptions.subscribe(Filter::new()).unwrap().live())
                .collect();

            // Warmup: publish one item and wait for all handles to signal.
            {
                let mut changes: Vec<_> = handles.iter().map(|handle| handle.changes()).collect();
                publications
                    .publish(
                        EventBuilder::new(Kind::TextNote, "warmup"),
                        routed_as(author),
                    )
                    .unwrap();
                let deadline = Instant::now() + Duration::from_millis(2000);
                for changed in &mut changes {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(rem, changed.changed())
                        .await
                        .expect("W4a warmup: handle did not signal within 2s")
                        .unwrap();
                }
            }

            let sample_count = 5usize;
            let mut latencies: Vec<Duration> = Vec::with_capacity(sample_count);

            for s in 0..sample_count {
                let revs_before: Vec<_> = handles.iter().map(|handle| handle.revision()).collect();
                let mut changed = handles[0].changes();

                let t0 = Instant::now();
                publications
                    .publish(
                        EventBuilder::new(Kind::TextNote, &format!("trigger-{s}")),
                        routed_as(author),
                    )
                    .unwrap();

                tokio::time::timeout(Duration::from_secs(2), changed.changed())
                    .await
                    .expect("W4a: subscription node did not signal within 2s")
                    .unwrap();
                let elapsed = t0.elapsed();
                latencies.push(elapsed);

                let revs_after: Vec<_> = handles.iter().map(|handle| handle.revision()).collect();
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
    println!("Trigger: publish() unsigned kind-1 EventBuilder with routed author options");
    println!("         and no signing advance → Signing, pending_projection() == true.");
    println!("Asserts: all N result views advance; trigger ID is unsigned in every view.");
    println!("Timer: publish() call start → all N handles confirmed via changed().");
    println!("No yield settling; deadline panics on miss.");
    println!();

    let dn_headers = &[
        "n_nodes",
        "n_pending",
        "distinct_requests",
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
            let events_dn = event_owner();
            let pub_store_dn = MemoryPublicationStore::default();
            let accounts_dn = Accounts::new();
            let author_keys = Keys::generate();
            let author = author_keys.public_key();
            accounts_dn
                .add_signer(Arc::new(LocalSigner::new(author_keys)))
                .unwrap();
            let publications_dn =
                Publications::new(pub_store_dn, accounts_dn.clone(), events_dn.clone()).unwrap();

            // Populate an unsigned kind-1 backlog that remains in Signing.
            for i in 0..n_pending {
                publications_dn
                    .publish(
                        EventBuilder::new(Kind::TextNote, &format!("bg-{i}")),
                        routed_as(author),
                    )
                    .unwrap();
            }

            let subs_dn =
                Subscriptions::new(events_dn.clone()).with_unsigned(publications_dn.unsigned());

            // N distinct subscriptions: kinds=[TextNote, Custom(1000+i)] each a distinct BTreeMap key.
            let handles: Vec<_> = (0..n_nodes)
                .map(|i| {
                    subs_dn
                        .subscribe(
                            Filter::new().kinds([Kind::TextNote, Kind::Custom(1000 + i as u16)]),
                        )
                        .unwrap()
                        .live()
                })
                .collect();

            // Warmup: one unsigned pub → wait for all N handles, verify pending inclusion.
            {
                let before = unsigned_ids(&publications_dn);
                let mut changes: Vec<_> = handles.iter().map(|handle| handle.changes()).collect();
                let warmup_pub = publications_dn
                    .publish(
                        EventBuilder::new(Kind::TextNote, "warmup"),
                        routed_as(author),
                    )
                    .unwrap();
                assert!(
                    warmup_pub.current().unwrap().pending_projection(),
                    "W4b warmup: expected pending_projection true \
                     (n_nodes={n_nodes}, n_pending={n_pending})"
                );
                let warmup_id = new_unsigned_id(&before, &publications_dn);
                let deadline = Instant::now() + Duration::from_millis(2000);
                for changed in &mut changes {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(rem, changed.changed())
                        .await
                        .expect("W4b warmup: handle did not signal within 2s")
                        .unwrap();
                }
                for (i, h) in handles.iter().enumerate() {
                    let state = h.snapshot();
                    assert!(
                        matches!(state.events.get(&warmup_id), Some(Match::Unsigned(_, _))),
                        "W4b warmup: handle {i} missing warmup unsigned event \
                         (n_nodes={n_nodes}, n_pending={n_pending})"
                    );
                }
            }

            let mut latencies: Vec<Duration> = Vec::with_capacity(dn_sample_count);
            let mut total_updated = 0usize;

            for s in 0..dn_sample_count {
                let revs_before: Vec<_> = handles.iter().map(|handle| handle.revision()).collect();
                let before = unsigned_ids(&publications_dn);
                let mut changes: Vec<_> = handles.iter().map(|handle| handle.changes()).collect();

                let t0 = Instant::now();
                let trigger_pub = publications_dn
                    .publish(
                        EventBuilder::new(Kind::TextNote, &format!("trigger-{s}")),
                        routed_as(author),
                    )
                    .unwrap();

                let deadline = t0 + Duration::from_millis(500);
                for changed in &mut changes {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(rem, changed.changed())
                        .await
                        .unwrap_or_else(|_| {
                            panic!(
                                "W4b: handle did not signal \
                             (n_nodes={n_nodes}, n_pending={n_pending}, s={s})"
                            )
                        })
                        .unwrap();
                }
                latencies.push(t0.elapsed());

                // Verify trigger is an unsigned pending projection.
                assert!(
                    trigger_pub.current().unwrap().pending_projection(),
                    "W4b: trigger is not pending_projection \
                     (n_nodes={n_nodes}, n_pending={n_pending}, s={s})"
                );
                let trigger_id = new_unsigned_id(&before, &publications_dn);

                let revs_after: Vec<_> = handles.iter().map(|handle| handle.revision()).collect();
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

                // Verify the trigger's exact unsigned event appears in every result view.
                for (i, h) in handles.iter().enumerate() {
                    let state = h.snapshot();
                    assert!(
                        matches!(state.events.get(&trigger_id), Some(Match::Unsigned(_, _))),
                        "W4b: handle {i} missing trigger unsigned event \
                         (n_nodes={n_nodes}, n_pending={n_pending}, s={s})"
                    );
                }
            }

            let stats = Stats::compute(latencies.clone());
            raw_w4b.push((vec![n_nodes.to_string(), n_pending.to_string()], latencies));

            dn_rows.push(vec![
                n_nodes.to_string(),
                n_pending.to_string(),
                n_nodes.to_string(),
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
    println!("distinct_requests equals the number of unique kind-filter sets in each row.");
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
