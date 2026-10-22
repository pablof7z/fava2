//! Release-only reproducible dispatch diagnostic; run the ignored test alone.

use super::*;
use fava_event_model::Event;
use fava_event_model::EventRecord;
use fava_event_store::{CacheWrite, EventCache};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

struct AllocationCounter;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);

fn allocated(bytes: usize) {
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for AllocationCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            allocated(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            allocated(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, old: Layout, size: usize) -> *mut u8 {
        let next = unsafe { System.realloc(pointer, old, size) };
        if !next.is_null() {
            if size >= old.size() {
                allocated(size - old.size());
            } else {
                LIVE_BYTES.fetch_sub(old.size() - size, Ordering::Relaxed);
            }
        }
        next
    }
}

#[global_allocator]
static ALLOCATOR: AllocationCounter = AllocationCounter;

#[derive(Clone, Copy, Default)]
pub(super) struct Work {
    pub candidates: u64,
    pub predicates: u64,
    pub held_checks: u64,
    pub updates: u64,
}

thread_local! {
    static WORK: Cell<Work> = Cell::new(Work::default());
}

pub(super) fn work(update: impl FnOnce(&mut Work)) {
    WORK.with(|slot| {
        let mut work = slot.get();
        update(&mut work);
        slot.set(work);
    });
}

// Diagnostic baseline: identical selection/publication semantics, full filter scan.
// This workload has ordinary events and no interpreted relationship effects.
fn scan_update(registry: &FavaObservations, change: EventChange) {
    assert!(change.replaced.is_empty() && change.removed.is_empty() && change.deletions.is_empty());
    let event = change.event.as_ref().unwrap().event();
    let prepared = PreparedEvent::new(event);
    let views: Vec<_> = registry
        .inner
        .lock()
        .unwrap()
        .views
        .values()
        .filter_map(Weak::upgrade)
        .collect();
    for view in views {
        work(|work| work.candidates += 1);
        let (slots, generation, held) = {
            let selection = view.selection.lock().unwrap();
            (
                selection.matching(&prepared),
                selection.generation(),
                selection.contains(&event.id),
            )
        };
        if !slots.is_empty() || held {
            work(|work| work.updates += 1);
            view.apply(&change, &slots, generation, Some(&prepared));
        }
    }
}

#[test]
#[ignore = "release dispatch measurement; run alone with --nocapture --test-threads=1"]
fn observation_burst() {
    assert!(!cfg!(debug_assertions), "run with cargo test --release");
    let keys: Vec<_> = (1..=32)
        .map(|value| Keys::parse(&format!("{value:064x}")).unwrap())
        .collect();
    let corpus: Vec<Arc<Event>> = (0..1664)
        .map(|index| {
            Arc::new(
                EventBuilder::new(Kind::TextNote, index.to_string())
                    .custom_created_at(Timestamp::from_secs(index + 1))
                    .tags([
                        Tag::hashtag(format!("topic-{}", index % 64)),
                        Tag::hashtag("shared"),
                    ])
                    .finalize(&keys[index as usize % keys.len()])
                    .unwrap()
                    .into(),
            )
        })
        .collect();
    let stored: Vec<_> = corpus[..640]
        .iter()
        .map(|event| EventRecord::new(Arc::clone(event), Default::default()))
        .collect();
    let events = &corpus[640..];
    let relay_a = RelayUrl::parse("wss://a.example").unwrap();
    let relay_b = RelayUrl::parse("wss://b.example").unwrap();
    println!(
        "implementation,scenario,observers,arrivals,candidates,predicates,held_checks,view_updates,elapsed_ms,p50_us,p95_us,p99_us,observer_bytes,peak_burst_bytes,selected_events,published_changes"
    );
    for observers in [128, 1024, 4096] {
        for scenario in ["partitioned", "overlap_broad"] {
            let mut expected = None;
            for implementation in ["scan", "indexed"] {
                let before = LIVE_BYTES.load(Ordering::Relaxed);
                let cache = support::TestCache::new();
                cache.write(CacheWrite {
                    records: stored.clone(),
                    ..Default::default()
                });
                let registry = support::observations(cache);
                let views: Vec<_> = (0..observers)
                    .map(|index| {
                        let mut filters = vec![
                            Filter::new()
                                .author(keys[index % keys.len()].public_key())
                                .kind(Kind::TextNote)
                                .limit(20),
                        ];
                        if scenario == "overlap_broad" {
                            filters.push(
                                Filter::new()
                                    .hashtag(format!("topic-{}", index % 64))
                                    .limit(20),
                            );
                            if index % 16 == 0 {
                                filters.push(Filter::new().limit(20));
                            }
                        }
                        registry.observe(filters, None)
                    })
                    .collect();
                if implementation == "scan" {
                    registry.inner.lock().unwrap().routing = Routing::default();
                }
                let registered = LIVE_BYTES.load(Ordering::Relaxed);
                let initial_revisions: Vec<_> =
                    views.iter().map(|view| view.events().revision()).collect();
                let mut latencies = Vec::with_capacity(events.len() * 3);
                WORK.with(|slot| slot.set(Work::default()));
                let burst_base = LIVE_BYTES.load(Ordering::Relaxed);
                PEAK_BYTES.store(burst_base, Ordering::Relaxed);
                let start = Instant::now();
                for event in events {
                    for relay in [&relay_a, &relay_b, &relay_b] {
                        let change = EventChange {
                            event: Some(EventRecord::new(
                                Arc::clone(event),
                                [(relay.clone(), Some(Timestamp::from_secs(2000)))].into(),
                            )),
                            ..Default::default()
                        };
                        let at = Instant::now();
                        if implementation == "scan" {
                            scan_update(&registry, change);
                        } else {
                            registry.update(change);
                        }
                        latencies.push(at.elapsed().as_nanos() as u64);
                    }
                }
                let elapsed = start.elapsed();
                let peak = PEAK_BYTES
                    .load(Ordering::Relaxed)
                    .saturating_sub(burst_base);
                let steady = latencies[640 * 3..].to_vec();
                latencies.sort_unstable();
                let percentile =
                    |percent: usize| latencies[latencies.len() * percent / 100] as f64 / 1000.0;
                let work = WORK.with(Cell::get);
                // Capture correctness evidence after timing and allocation peak capture.
                let selected: Vec<_> = views
                    .iter()
                    .map(|view| {
                        let snapshot = view.events().snapshot();
                        assert!(
                            snapshot.len() > 20,
                            "live results must exceed the backfill limit"
                        );
                        if scenario == "partitioned" {
                            assert_eq!(snapshot.len(), 52);
                        }
                        snapshot.iter().map(|event| event.id).collect::<Vec<_>>()
                    })
                    .collect();
                if let Some(expected) = &expected {
                    assert_eq!(&selected, expected);
                } else {
                    expected = Some(selected.clone());
                }
                let selected_events: usize = selected.iter().map(Vec::len).sum();
                let published_changes: u64 = views
                    .iter()
                    .zip(&initial_revisions)
                    .map(|(view, initial)| view.events().revision() - initial)
                    .sum();
                assert_eq!(
                    published_changes,
                    work.updates / 3,
                    "relay-only phases must not publish changed lists"
                );
                println!(
                    "{implementation},{scenario},{observers},{},{},{},{},{},{:.3},{:.3},{:.3},{:.3},{},{},{},{}",
                    latencies.len(),
                    work.candidates,
                    work.predicates,
                    work.held_checks,
                    work.updates,
                    elapsed.as_secs_f64() * 1000.0,
                    percentile(50),
                    percentile(95),
                    percentile(99),
                    registered.saturating_sub(before),
                    peak,
                    selected_events,
                    published_changes
                );
                for (phase, name) in ["new_event", "new_relay", "unchanged_duplicate"]
                    .into_iter()
                    .enumerate()
                {
                    let mut samples: Vec<_> =
                        steady.iter().skip(phase).step_by(3).copied().collect();
                    samples.sort_unstable();
                    let percentile =
                        |percent: usize| samples[samples.len() * percent / 100] as f64 / 1000.0;
                    println!(
                        "steady,{implementation},{scenario},{observers},{name},{},{:.3},{:.3},{:.3}",
                        samples.len(),
                        percentile(50),
                        percentile(95),
                        percentile(99)
                    );
                }
            }
        }
    }
}
