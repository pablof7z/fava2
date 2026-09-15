#![allow(dead_code)]

#[path = "support/workload.rs"]
mod workload;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use fava_event_model::{Delivery, Source};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use nostr::prelude::*;
use rand::SeedableRng;
use rand::rngs::Xoshiro256PlusPlus;

const MAX_BATCH: usize = 30;
static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

fn load(limit: usize) -> Vec<Event> {
    let mut seen = BTreeSet::new();
    if let Ok(file) = File::open(workload::events_path()) {
        let events: Vec<_> = BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| Event::from_json(line).ok())
            .filter(|event| {
                event.kind != Kind::EventDeletion
                    && !event.kind.is_replaceable()
                    && !event.kind.is_addressable()
                    && event.tags.expiration().is_none()
                    && seen.insert(event.id)
            })
            .take(limit)
            .collect();
        if events.len() == limit {
            return events;
        }
    }
    workload::fallback_events(20_260_915, limit.saturating_mul(2))
        .into_iter()
        .filter(|event| seen.insert(event.id))
        .take(limit)
        .collect()
}

fn percentile(samples: &mut [f64], p: f64) -> f64 {
    samples.sort_by(|a, b| a.total_cmp(b));
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

#[test]
#[ignore]
fn ingest_bench() {
    let maximum = 5_000;
    let events = load(maximum);
    assert_eq!(events.len(), maximum);
    let corpus = workload::Corpus::from_events(&events);
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(20_260_915);
    let watches = corpus.draw_sweep(10_000, &mut rng);

    for burst in [500usize, 5_000] {
        let path = std::env::temp_dir().join(format!(
            "fava-ingest-bench-{}-{}.db",
            std::process::id(),
            NEXT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        let owner: Events<SqliteEventStore> =
            Events::new(SqliteEventStore::create(path, Default::default()).unwrap());
        let _watches: Vec<_> = watches
            .iter()
            .map(|watch| owner.watch(vec![watch.filter.clone()]).unwrap().0)
            .collect();
        let mut samples = Vec::new();
        let total = Instant::now();
        for chunk in events[..burst].chunks(MAX_BATCH) {
            let deliveries: Vec<_> = chunk
                .iter()
                .cloned()
                .map(|event| Delivery {
                    event: Arc::new(event),
                    source: Source::Local,
                    searches: Default::default(),
                })
                .collect();
            let started = Instant::now();
            let results = owner.accept(&deliveries);
            samples.push(started.elapsed().as_secs_f64() * 1_000.0);
            assert!(results.into_iter().all(|result| result.is_ok()));
        }
        let mut p50 = samples.clone();
        let mut p99 = samples.clone();
        let p50 = percentile(&mut p50, 0.50);
        let p99 = percentile(&mut p99, 0.99);
        println!(
            "ingest SQLite W=10000 D={burst} MAX_BATCH={MAX_BATCH}: batches={} total={:?} batch_p50={p50:.3}ms batch_p99={p99:.3}ms max={:.3}ms",
            samples.len(),
            total.elapsed(),
            samples.iter().copied().fold(0.0_f64, f64::max)
        );
    }
}
