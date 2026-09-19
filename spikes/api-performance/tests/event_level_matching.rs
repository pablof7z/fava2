//! W4: One-event-level matching.
//!
//! Both sections keep a controlled number of retained publications in the
//! queue, publish one complete signed Event, and measure until subscriptions
//! expose that Event as an EventRecord in the one event level.
//!
//! W4a uses many handles sharing one wildcard request. W4b uses distinct kind
//! requests which all match text notes. No parallel result path participates
//! in either workload.

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use fava_accounts::Accounts;
use fava_api_perf_spike::{Stats, kind1, print_table, raw_output_path, write_raw_samples};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Events, Source};
use fava_publications::{MemoryPublicationStore, Publications, PublishOptions};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{Event, EventId, Filter, Keys, Kind};

static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

fn event_owner() -> Events {
    let path = std::env::temp_dir().join(format!(
        "fava-api-performance-event-level-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let store: SqliteEventStore = SqliteEventStore::create(path, Default::default()).unwrap();
    Events::new(store)
}

fn publish(publications: &Publications<MemoryPublicationStore>, event: Event) -> EventId {
    let id = event.id;
    publications
        .publish(event, PublishOptions::default())
        .expect("signed Event enters the publication queue");
    id
}

fn assert_event_visible(
    handle: &fava_live::Live<fava_subscriptions::Results>,
    event_id: EventId,
    context: &str,
) {
    let state = handle.snapshot();
    let record = state
        .events
        .get(&event_id)
        .unwrap_or_else(|| panic!("{context}: EventRecord {event_id} is absent"));
    assert_eq!(record.event().id, event_id, "{context}: wrong Event");
    assert!(
        record.sources().contains(&Source::Local),
        "{context}: queued EventRecord lacks Source::Local"
    );
}

#[tokio::test]
async fn event_level_matching() {
    let queue_sizes: Vec<usize> = vec![0, 10, 50, 200];
    let large_queue: Vec<usize> = if fava_api_perf_spike::large_mode() {
        vec![1_000]
    } else {
        vec![]
    };
    let sub_counts: Vec<usize> = vec![10, 50];

    println!();
    println!("# W4: One event level matching");
    println!();
    println!(
        "The executable measures one result level: EventRecord values over queued and accepted Events."
    );
    println!("Inputs are complete signed Events represented only as EventRecord values.");
    println!();
    println!("## W4a: Shared wildcard request");
    println!();
    println!("n_subs handles share one wildcard request.");
    println!("Latency: publish(Event) call start -> shared request signals handles[0].");
    println!("Every handle must advance and expose the exact EventRecord.");

    let headers = &[
        "queued_before",
        "subs",
        "queued_after",
        "event_level_records",
        "latency_p50_us",
        "latency_max_us",
        "samples",
    ];
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut raw_w4a: Vec<(Vec<String>, Vec<Duration>)> = Vec::new();

    for &queued_before in queue_sizes.iter().chain(large_queue.iter()) {
        for &n_subs in &sub_counts {
            let events = event_owner();
            let publications = Publications::new(
                MemoryPublicationStore::default(),
                Accounts::new(),
                events.clone(),
            )
            .unwrap();
            let keys = Keys::generate();
            let mut next_timestamp = 1_u64;

            for i in 0..queued_before {
                publish(
                    &publications,
                    kind1(&keys, next_timestamp, &format!("queued-{i}")),
                );
                next_timestamp += 1;
            }
            assert_eq!(
                publications.current().publications().count(),
                queued_before,
                "W4a queue setup"
            );

            let subscriptions = Subscriptions::new(events, publications.clone());
            let handles: Vec<_> = (0..n_subs)
                .map(|_| subscriptions.subscribe(Filter::new()).unwrap().live())
                .collect();

            {
                let mut changes: Vec<_> = handles.iter().map(|handle| handle.changes()).collect();
                let warmup_id = publish(&publications, kind1(&keys, next_timestamp, "warmup"));
                next_timestamp += 1;
                let deadline = Instant::now() + Duration::from_secs(2);
                for changed in &mut changes {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(remaining, changed.changed())
                        .await
                        .expect("W4a warmup: handle did not signal within 2s")
                        .unwrap();
                }
                for handle in &handles {
                    assert_event_visible(handle, warmup_id, "W4a warmup");
                }
            }

            let sample_count = 5_usize;
            let mut latencies = Vec::with_capacity(sample_count);

            for sample in 0..sample_count {
                let revisions_before: Vec<_> =
                    handles.iter().map(|handle| handle.revision()).collect();
                let mut changed = handles[0].changes();
                let event = kind1(&keys, next_timestamp, &format!("trigger-{sample}"));
                let trigger_id = event.id;
                next_timestamp += 1;

                let started = Instant::now();
                publish(&publications, event);
                tokio::time::timeout(Duration::from_secs(2), changed.changed())
                    .await
                    .expect("W4a: shared request did not signal within 2s")
                    .unwrap();
                latencies.push(started.elapsed());

                let revisions_after: Vec<_> =
                    handles.iter().map(|handle| handle.revision()).collect();
                let advanced = revisions_before
                    .iter()
                    .zip(&revisions_after)
                    .filter(|(before, after)| before != after)
                    .count();
                assert_eq!(
                    advanced, n_subs,
                    "W4a: expected all {n_subs} handles to advance (queued_before={queued_before}, sample={sample})"
                );
                for handle in &handles {
                    assert_event_visible(handle, trigger_id, "W4a trigger");
                }
            }

            let queued_after = publications.current().publications().count();
            assert_eq!(queued_after, queued_before + 1 + sample_count);
            let event_level_records = handles[0].snapshot().events.len();
            assert_eq!(event_level_records, queued_after);
            let stats = Stats::compute(latencies.clone());
            raw_w4a.push((
                vec![queued_before.to_string(), n_subs.to_string()],
                latencies,
            ));
            rows.push(vec![
                queued_before.to_string(),
                n_subs.to_string(),
                queued_after.to_string(),
                event_level_records.to_string(),
                format!("{:.0}", stats.p50_us()),
                format!("{:.0}", stats.max_us()),
                sample_count.to_string(),
            ]);
        }
    }

    print_table(headers, &rows);
    if !fava_api_perf_spike::large_mode() {
        println!("Re-run with LARGE=1 for queued_before=1000.");
    }
    write_raw_samples(
        &raw_output_path("w4a_event_level_shared.csv"),
        &["queued_before", "n_subs"],
        &raw_w4a,
    );

    println!();
    println!("## W4b: Distinct matching requests");
    println!();
    println!(
        "Each request has kinds=[TextNote, Custom(1000+i)], so keys are distinct while every request matches each queued text note."
    );
    println!("Latency: publish(Event) call start -> all distinct requests signal.");
    println!("Every result must expose the exact EventRecord from the one event level.");

    let distinct_headers = &[
        "requests",
        "queued_before",
        "queued_after",
        "latency_p50_us",
        "latency_max_us",
        "all_updated",
        "samples",
    ];
    let mut distinct_rows: Vec<Vec<String>> = Vec::new();
    let mut raw_w4b: Vec<(Vec<String>, Vec<Duration>)> = Vec::new();
    let request_counts = [5_usize, 20, 50];
    let distinct_queue_sizes = [0_usize, 10, 50, 200];
    let sample_count = 5_usize;

    for n_requests in request_counts {
        for queued_before in distinct_queue_sizes {
            let events = event_owner();
            let publications = Publications::new(
                MemoryPublicationStore::default(),
                Accounts::new(),
                events.clone(),
            )
            .unwrap();
            let keys = Keys::generate();
            let mut next_timestamp = 1_u64;

            for i in 0..queued_before {
                publish(
                    &publications,
                    kind1(&keys, next_timestamp, &format!("queued-{i}")),
                );
                next_timestamp += 1;
            }
            assert_eq!(
                publications.current().publications().count(),
                queued_before,
                "W4b queue setup"
            );

            let subscriptions = Subscriptions::new(events, publications.clone());
            let handles: Vec<_> = (0..n_requests)
                .map(|i| {
                    subscriptions
                        .subscribe(
                            Filter::new().kinds([Kind::TextNote, Kind::Custom(1_000 + i as u16)]),
                        )
                        .unwrap()
                        .live()
                })
                .collect();

            {
                let mut changes: Vec<_> = handles.iter().map(|handle| handle.changes()).collect();
                let warmup_id = publish(&publications, kind1(&keys, next_timestamp, "warmup"));
                next_timestamp += 1;
                let deadline = Instant::now() + Duration::from_secs(2);
                for changed in &mut changes {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(remaining, changed.changed())
                        .await
                        .expect("W4b warmup: request did not signal within 2s")
                        .unwrap();
                }
                for handle in &handles {
                    assert_event_visible(handle, warmup_id, "W4b warmup");
                }
            }

            let mut latencies = Vec::with_capacity(sample_count);
            let mut total_updated = 0_usize;

            for sample in 0..sample_count {
                let revisions_before: Vec<_> =
                    handles.iter().map(|handle| handle.revision()).collect();
                let mut changes: Vec<_> = handles.iter().map(|handle| handle.changes()).collect();
                let event = kind1(&keys, next_timestamp, &format!("trigger-{sample}"));
                let trigger_id = event.id;
                next_timestamp += 1;

                let started = Instant::now();
                publish(&publications, event);
                let deadline = started + Duration::from_millis(500);
                for changed in &mut changes {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    tokio::time::timeout(remaining, changed.changed())
                        .await
                        .unwrap_or_else(|_| {
                            panic!(
                                "W4b: request did not signal (requests={n_requests}, queued_before={queued_before}, sample={sample})"
                            )
                        })
                        .unwrap();
                }
                latencies.push(started.elapsed());

                let revisions_after: Vec<_> =
                    handles.iter().map(|handle| handle.revision()).collect();
                let advanced = revisions_before
                    .iter()
                    .zip(&revisions_after)
                    .filter(|(before, after)| before != after)
                    .count();
                assert_eq!(advanced, n_requests);
                total_updated += advanced;
                for handle in &handles {
                    assert_event_visible(handle, trigger_id, "W4b trigger");
                }
            }

            let queued_after = publications.current().publications().count();
            assert_eq!(queued_after, queued_before + 1 + sample_count);
            for handle in &handles {
                assert_eq!(handle.snapshot().events.len(), queued_after);
            }
            let stats = Stats::compute(latencies.clone());
            raw_w4b.push((
                vec![n_requests.to_string(), queued_before.to_string()],
                latencies,
            ));
            distinct_rows.push(vec![
                n_requests.to_string(),
                queued_before.to_string(),
                queued_after.to_string(),
                format!("{:.0}", stats.p50_us()),
                format!("{:.0}", stats.max_us()),
                format!("{total_updated}/{}", n_requests * sample_count),
                sample_count.to_string(),
            ]);
        }
    }

    print_table(distinct_headers, &distinct_rows);
    write_raw_samples(
        &raw_output_path("w4b_event_level_distinct.csv"),
        &["n_requests", "queued_before"],
        &raw_w4b,
    );
}
