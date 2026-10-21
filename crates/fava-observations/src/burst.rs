//! Release-only reproducible dispatch diagnostic; run the ignored test alone.

use super::*;
use fava_event_model::Event;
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

#[test]
#[ignore = "release dispatch measurement; run alone with --nocapture --test-threads=1"]
fn observation_burst() {
    assert!(!cfg!(debug_assertions), "run with cargo test --release");
    let keys: Vec<_> = (1..=32)
        .map(|value| Keys::parse(&format!("{value:064x}")).unwrap())
        .collect();
    let events: Vec<Event> = (0..1024)
        .map(|index| {
            EventBuilder::new(Kind::TextNote, index.to_string())
                .custom_created_at(Timestamp::from_secs(index + 1))
                .tags([
                    Tag::hashtag(format!("topic-{}", index % 64)),
                    Tag::hashtag("shared"),
                ])
                .finalize(&keys[index as usize % keys.len()])
                .unwrap()
                .into()
        })
        .collect();
    let relay_a = RelayUrl::parse("wss://a.example").unwrap();
    let relay_b = RelayUrl::parse("wss://b.example").unwrap();
    let seed: Seed = Arc::new(|_| CacheRead::default());
    println!(
        "scenario,observers,arrivals,candidates,predicates,held_checks,view_updates,elapsed_ms,p50_us,p95_us,p99_us,observer_bytes,peak_burst_bytes"
    );
    for observers in [128, 1024, 4096] {
        for scenario in ["partitioned", "overlap_broad"] {
            let before = LIVE_BYTES.load(Ordering::Relaxed);
            let registry = FavaObservations::new();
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
                    registry.observe(filters, seed.clone(), None)
                })
                .collect();
            let registered = LIVE_BYTES.load(Ordering::Relaxed);
            let mut latencies = Vec::with_capacity(events.len() * 3);
            WORK.with(|slot| slot.set(Work::default()));
            let burst_base = LIVE_BYTES.load(Ordering::Relaxed);
            PEAK_BYTES.store(burst_base, Ordering::Relaxed);
            let start = Instant::now();
            for event in &events {
                let body = Arc::new(event.clone());
                for relay in [&relay_a, &relay_b, &relay_b] {
                    let record = EventRecord::new(
                        Arc::clone(&body),
                        [(relay.clone(), Some(Timestamp::from_secs(2000)))].into(),
                    );
                    let at = Instant::now();
                    registry.update(EventChange {
                        event: Some(record),
                        ..Default::default()
                    });
                    latencies.push(at.elapsed().as_nanos() as u64);
                }
            }
            let elapsed = start.elapsed();
            let peak = PEAK_BYTES
                .load(Ordering::Relaxed)
                .saturating_sub(burst_base);
            // Derive phase details after timing and peak capture so measurement work is unchanged.
            let steady = latencies[640 * 3..].to_vec();
            latencies.sort_unstable();
            let percentile =
                |percent: usize| latencies[latencies.len() * percent / 100] as f64 / 1000.0;
            let work = WORK.with(Cell::get);
            println!(
                "{scenario},{observers},{},{},{},{},{},{:.3},{:.3},{:.3},{:.3},{},{}",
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
                peak
            );
            for (phase, name) in ["new_event", "new_relay", "unchanged_duplicate"]
                .into_iter()
                .enumerate()
            {
                let mut samples: Vec<_> = steady.iter().skip(phase).step_by(3).copied().collect();
                samples.sort_unstable();
                let percentile =
                    |percent: usize| samples[samples.len() * percent / 100] as f64 / 1000.0;
                println!(
                    "steady,{scenario},{observers},{name},{},{:.3},{:.3},{:.3}",
                    samples.len(),
                    percentile(50),
                    percentile(95),
                    percentile(99)
                );
            }
            assert!(
                views
                    .iter()
                    .all(|view| view.records().snapshot().len() <= 60)
            );
        }
    }
}
