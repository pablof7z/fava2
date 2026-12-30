//! Release-only reproducible delivery diagnostic; run the ignored test alone. Each input goes
//! through a real `FavaEvents`, so the timings include its worker and the cache.

use super::support::{self, AsInput, plain_selection};
use crate::*;
use fava_event_builder::EventBuilder;
use fava_event_model::EventWithRelays;
use fava_event_store::EventCache;
use fava_primitives::{Event, KIND_TEXT_NOTE, Tag, Timestamp};
use fava_test_support::TestAccount;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::AtomicUsize;
use std::time::Instant;

struct AllocationCounter;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);
static TOTAL_BYTES: AtomicUsize = AtomicUsize::new(0);
static TOTAL_CALLS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn allocation_stats() -> (usize, usize, usize, usize) {
    (
        LIVE_BYTES.load(Ordering::Relaxed),
        PEAK_BYTES.load(Ordering::Relaxed),
        TOTAL_BYTES.load(Ordering::Relaxed),
        TOTAL_CALLS.load(Ordering::Relaxed),
    )
}
pub(super) fn reset_peak() {
    PEAK_BYTES.store(LIVE_BYTES.load(Ordering::Relaxed), Ordering::Relaxed);
}
fn requested(bytes: usize) {
    TOTAL_BYTES.fetch_add(bytes, Ordering::Relaxed);
    TOTAL_CALLS.fetch_add(1, Ordering::Relaxed);
}

fn allocated(bytes: usize) {
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for AllocationCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            requested(layout.size());
            allocated(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            requested(layout.size());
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
            requested(size);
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

struct Measurement {
    start: Instant,
    live: usize,
    allocated: usize,
    calls: usize,
    samples: Vec<u64>,
}
impl Measurement {
    fn new(count: usize) -> Self {
        let samples = Vec::with_capacity(count);
        let live = LIVE_BYTES.load(Ordering::Relaxed);
        PEAK_BYTES.store(live, Ordering::Relaxed);
        Self {
            start: Instant::now(),
            live,
            allocated: TOTAL_BYTES.load(Ordering::Relaxed),
            calls: TOTAL_CALLS.load(Ordering::Relaxed),
            samples,
        }
    }
    fn record(&mut self, started: Instant) {
        self.samples.push(started.elapsed().as_nanos() as u64);
    }
    fn finish(
        mut self,
        scenario: &str,
        observers: usize,
        phase: &str,
        changes: impl FnOnce() -> u64,
    ) {
        let elapsed = self.start.elapsed();
        let retained = LIVE_BYTES.load(Ordering::Relaxed).saturating_sub(self.live);
        let peak = PEAK_BYTES.load(Ordering::Relaxed).saturating_sub(self.live);
        let allocated = TOTAL_BYTES.load(Ordering::Relaxed) - self.allocated;
        let calls = TOTAL_CALLS.load(Ordering::Relaxed) - self.calls;
        let changes = changes();
        let arrival_phases: Vec<_> = if phase == "arrivals" {
            ["new_event", "new_relay", "duplicate"]
                .into_iter()
                .enumerate()
                .map(|(slot, name)| {
                    let mut samples: Vec<_> = self.samples[640 * 3..]
                        .iter()
                        .skip(slot)
                        .step_by(3)
                        .copied()
                        .collect();
                    samples.sort_unstable();
                    (name, samples)
                })
                .collect()
        } else {
            Vec::new()
        };
        self.samples.sort_unstable();
        let p = |percent| self.samples[self.samples.len() * percent / 100] as f64 / 1000.0;
        println!(
            "{scenario},{observers},{phase},{},{changes},{:.3},{:.3},{:.3},{:.3},{retained},{peak},{allocated},{calls}",
            self.samples.len(),
            elapsed.as_secs_f64() * 1000.0,
            p(50),
            p(95),
            p(99)
        );
        for (name, samples) in arrival_phases {
            let p = |percent| samples[samples.len() * percent / 100] as f64 / 1000.0;
            println!(
                "steady,{scenario},{observers},{name},{},{:.3},{:.3},{:.3}",
                samples.len(),
                p(50),
                p(95),
                p(99)
            );
        }
    }
}

#[tokio::test]
#[ignore = "release delivery measurement; run alone with --nocapture --test-threads=1"]
async fn observation_burst() {
    if cfg!(debug_assertions) {
        panic!("run with tools/bazelw test -c opt //crates/fava-observations:tests");
    }
    // Isolate finite computation-state storage from event payloads and held membership.
    let before = LIVE_BYTES.load(Ordering::Relaxed);
    let mut memo = Routing::default();
    let empty = LIVE_BYTES.load(Ordering::Relaxed) - before;
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    memo.insert(0, Generation::default(), &[], Some(&[a, b].into()));
    let context = LIVE_BYTES.load(Ordering::Relaxed) - before - empty;
    for index in 0..16_384u64 {
        let mut id = [0; 32];
        id[..8].copy_from_slice(&index.to_le_bytes());
        memo.complete(EventId::from_byte_array(id), &[(0, 0)]);
    }
    let full = LIVE_BYTES.load(Ordering::Relaxed) - before;
    println!(
        "memo_requested_live_bytes,empty_routing,{empty},one_two_relay_context,{context},full_routing,{full}"
    );
    drop(memo);
    let keys: Vec<_> = (1..=32)
        .map(|value| TestAccount::new(&format!("k{value}")))
        .collect();
    let mut corpus: Vec<Arc<Event>> = Vec::new();
    for index in 0..1664u64 {
        let author = &keys[index as usize % keys.len()];
        let event = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content(index.to_string())
            .created_at(Timestamp::from_secs(index + 1))
            .add_tags([
                Tag::hashtag(format!("topic-{}", index % 64)),
                Tag::hashtag("shared"),
            ])
            .finalize(author.public_key())
            .unwrap();
        corpus.push(Arc::new(author.sign(event).await));
    }
    let stored: Vec<_> = corpus[..640]
        .iter()
        .enumerate()
        .map(|(index, event)| {
            let event = if index < 100 {
                Arc::new(Event {
                    sig: None,
                    ..event.as_ref().clone()
                })
            } else {
                Arc::clone(event)
            };
            EventWithRelays {
                event,
                relays: Default::default(),
            }
        })
        .collect();
    let relay_a = RelayUrl::parse("wss://a.example").unwrap();
    let relay_b = RelayUrl::parse("wss://b.example").unwrap();
    println!(
        "scenario,observers,phase,inputs,output_changes,elapsed_ms,p50_us,p95_us,p99_us,retained_delta_bytes,peak_delta_bytes,allocated_bytes,allocation_calls"
    );
    for observers in [128, 1024, 4096] {
        for scenario in ["partitioned", "overlap_broad"] {
            let before = LIVE_BYTES.load(Ordering::Relaxed);
            let cache = support::TestCache::new();
            for record in &stored {
                cache.write(&[EventChange {
                    event: Some(record.clone()),
                    ..Default::default()
                }]);
            }
            let registry = support::observations(cache.clone()).0;
            let filters: Vec<Vec<FilterSnapshot>> = (0..observers)
                .map(|index| {
                    let mut filters = vec![
                        FilterSnapshot::new()
                            .author(keys[index % 32].public_key())
                            .kind(KIND_TEXT_NOTE)
                            .limit(20),
                    ];
                    if scenario == "overlap_broad" {
                        filters.push(
                            FilterSnapshot::new()
                                .hashtag(format!("topic-{}", index % 64))
                                .limit(20),
                        );
                        if index % 16 == 0 {
                            filters.push(FilterSnapshot::new().limit(20));
                        }
                    }
                    filters
                })
                .collect();
            let outputs = Arc::new(AtomicUsize::new(0));
            let views: Vec<_> = filters
                .iter()
                .map(|filters| {
                    let outputs = Arc::clone(&outputs);
                    registry.observe(
                        filters.clone().input(),
                        None,
                        true,
                        Arc::new(move |_| {
                            outputs.fetch_add(1, Ordering::Relaxed);
                            ObservationAdmission::Accepted
                        }),
                    )
                })
                .collect();
            let registered = LIVE_BYTES.load(Ordering::Relaxed).saturating_sub(before);
            println!("registration,{scenario},{observers},{registered}");
            let seed_counts: Vec<_> = views
                .iter()
                .map(|view| view.inner.selection.lock().unwrap().memberships().count())
                .collect();
            let initial = outputs.load(Ordering::Relaxed) as u64;
            let mut measurement = Measurement::new(3072);
            for event in &corpus[640..] {
                for relay in [&relay_a, &relay_b, &relay_b] {
                    let arrival = EventWithRelays {
                        event: Arc::clone(event),
                        relays: [relay.clone()].into(),
                    };
                    let started = Instant::now();
                    registry.events.accept(arrival);
                    cache.settle(&registry.events);
                    measurement.record(started);
                }
            }
            measurement.finish(scenario, observers, "arrivals", || {
                outputs.load(Ordering::Relaxed) as u64 - initial
            });
            let grown_counts: Vec<_> = views
                .iter()
                .map(|view| view.inner.selection.lock().unwrap().memberships().count())
                .collect();
            println!(
                "membership,{scenario},{observers},seed_min,{},seed_max,{},grown_min,{},grown_max,{}",
                seed_counts.iter().min().unwrap(),
                seed_counts.iter().max().unwrap(),
                grown_counts.iter().min().unwrap(),
                grown_counts.iter().max().unwrap()
            );
            // Signature and removal stages exercise effects on already-held events.
            let unsigned_ids: BTreeSet<_> = corpus[..100].iter().map(|event| event.id).collect();
            let unsigned_held: u64 = views
                .iter()
                .map(|view| {
                    let selection = view.inner.selection.lock().unwrap();
                    selection
                        .memberships()
                        .filter(|id| unsigned_ids.contains(id))
                        .count() as u64
                })
                .sum();
            for phase in ["signatures", "removals"] {
                let initial = outputs.load(Ordering::Relaxed) as u64;
                let mut measurement = Measurement::new(100);
                for event in &corpus[..100] {
                    let started = Instant::now();
                    if phase == "signatures" {
                        registry.events.accept(EventWithRelays {
                            event: Arc::clone(event),
                            relays: Default::default(),
                        });
                    } else {
                        registry.events.stop_callback()(event.id);
                    }
                    cache.settle(&registry.events);
                    measurement.record(started);
                }
                measurement.finish(scenario, observers, phase, || {
                    outputs.load(Ordering::Relaxed) as u64 - initial
                });
                if phase == "signatures" {
                    // Each view holding a stored-unsigned event delivers its signed copy; views
                    // that did not hold it may also select it as a new arrival.
                    assert!(outputs.load(Ordering::Relaxed) as u64 - initial >= unsigned_held);
                }
            }
            // Exact membership parity against a plain workload oracle, outside measurements.
            for (view, filters) in views.iter().zip(&filters) {
                let mut expected: BTreeSet<_> =
                    plain_selection(stored.clone(), filters, None, &Default::default())
                        .iter()
                        .map(EventWithRelays::id)
                        .collect();
                expected.extend(
                    corpus[640..]
                        .iter()
                        .filter(|event| {
                            filters
                                .iter()
                                .any(|filter| fava_primitives::matches_filter(event, filter))
                        })
                        .map(|event| event.id),
                );
                for event in &corpus[..100] {
                    expected.remove(&event.id);
                }
                let selection = view.inner.selection.lock().unwrap();
                let actual: BTreeSet<_> = selection.memberships().collect();
                assert_eq!(actual, expected);
            }
        }
    }
}
