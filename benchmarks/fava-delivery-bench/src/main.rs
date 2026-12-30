//! Delivery benchmark: time from an event entering `FavaEvents::input()` to every interested
//! `fava-observations` observer receiving it, through the real `fava-events` worker, the real
//! observation registry and a real SQLite (or memory) store.
//! usage: fava-delivery-bench <sqlite|memory> <scenario|every|a,b,...> <N,N,...> [paced] [burst]
use fava_event_builder::EventBuilder;
use fava_event_model::{DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{CacheError, EventCache, EventStore, StoreBackend};
use fava_event_store_memory::MemoryStoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_events::FavaEvents;
use fava_live::Live;
use fava_observations::{FavaObservations, ObservationAdmission};
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag,
    Timestamp, matches_filter,
};
use fava_test_support::TestAccount;
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            LIVE.fetch_add(l.size(), Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        unsafe { System.dealloc(p, l) };
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, n) };
        if !q.is_null() {
            if n >= l.size() {
                LIVE.fetch_add(n - l.size(), Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(l.size() - n, Ordering::Relaxed);
            }
        }
        q
    }
}
#[global_allocator]
static A: Counting = Counting;

/// Wraps the real cache and times the calls the `fava-events` worker makes.
struct Timed {
    inner: Arc<dyn EventCache>,
    write_ns: AtomicU64,
    deleted_ns: AtomicU64,
    latest_ns: AtomicU64,
    query_ns: AtomicU64,
}
impl EventCache for Timed {
    fn query(
        &self,
        f: &[FilterSnapshot],
        a: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        let t = Instant::now();
        let r = self.inner.query(f, a);
        self.query_ns
            .fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        r
    }
    fn latest(&self, c: &Coordinate) -> Result<fava_event_model::CoordinateState, CacheError> {
        let t = Instant::now();
        let r = self.inner.latest(c);
        self.latest_ns
            .fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        r
    }
    fn is_deleted(&self, id: &EventId, a: &PublicKey) -> Result<bool, CacheError> {
        let t = Instant::now();
        let r = self.inner.is_deleted(id, a);
        self.deleted_ns
            .fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        r
    }
    fn count(&self) -> Result<u64, CacheError> {
        self.inner.count()
    }
    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.inner.set_intended_relays(id, relays);
    }
    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
        self.inner.intended_relays(id)
    }
    fn write(&self, c: &[EventChange]) {
        let t = Instant::now();
        self.inner.write(c);
        self.write_ns
            .fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.inner.stop(stopped, unmark)
    }
    fn flush(&self) {
        self.inner.flush();
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const AUTHORS: usize = 500;
const USERS: usize = 200;
const TOPICS: usize = 100;
const FAR: u64 = 4_000_000_000;

struct World {
    authors: Vec<TestAccount>,
}
impl World {
    fn pk(&self, i: usize) -> PublicKey {
        self.authors[i % AUTHORS].public_key()
    }
}

/// Filters for observer `i` of `n` in `scenario`.
fn filters(scn: &str, i: usize, w: &World) -> Vec<FilterSnapshot> {
    let mut r = Rng(i as u64 * 7919 + 13);
    match scn {
        // every observer wants every kind-1 event
        "all" => vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        // observer 0 wants author 0; others want other authors (indexed away)
        "one_indexed" => vec![
            FilterSnapshot::new()
                .author(w.pk(if i == 0 { 0 } else { 1 + i % (AUTHORS - 1) }))
                .kind(KIND_TEXT_NOTE),
        ],
        // all share author 0 (every observer is an index candidate); only observer 0 passes the kind check
        "one_candidate" => vec![FilterSnapshot::new().author(w.pk(0)).kind(if i == 0 {
            KIND_TEXT_NOTE
        } else {
            10_000 + i as u16
        })],
        // no anchor at all (Broad); only observer 0 passes the full match
        "one_broad" => {
            if i == 0 {
                vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]
            } else {
                vec![FilterSnapshot::new().since(Timestamp::from_secs(FAR))]
            }
        }
        "mix" => match i % 50 {
            0..=24 => vec![
                FilterSnapshot::new()
                    .authors((0..20).map(|_| w.pk(r.below(AUTHORS))))
                    .kinds([1, 6, 7]),
            ],
            25..=39 => vec![
                FilterSnapshot::new()
                    .author(w.pk(r.below(AUTHORS)))
                    .kinds([0, 1]),
            ],
            40..=44 => vec![
                FilterSnapshot::new()
                    .pubkey(w.pk(r.below(USERS)))
                    .kinds([1, 7]),
            ],
            45..=48 => vec![
                FilterSnapshot::new()
                    .hashtag(format!("topic{}", r.below(TOPICS)))
                    .kind(KIND_TEXT_NOTE),
            ],
            _ => vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        },
        _ => panic!("scenario"),
    }
}

async fn corpus(scn: &str, count: usize, w: &World) -> Vec<Arc<Event>> {
    let mut r = Rng(99);
    let mut out = Vec::new();
    for e in 0..count {
        let (author, kind, tags): (usize, u16, Vec<Tag>) = if scn == "mix" {
            let kind = match r.below(10) {
                0..=6 => 1,
                7..=8 => 7,
                _ => 6,
            };
            let mut tags = vec![Tag::public_key(w.pk(r.below(USERS)))];
            if r.below(2) == 0 {
                tags.push(Tag::hashtag(format!("topic{}", r.below(TOPICS))));
            }
            (r.below(AUTHORS), kind, tags)
        } else {
            (0, KIND_TEXT_NOTE, vec![])
        };
        let account = &w.authors[author];
        let event = EventBuilder::new()
            .kind(kind)
            .set_content(format!("event {e} of {scn}"))
            .add_tags(tags)
            .created_at(Timestamp::from_secs(1_700_000_000 + e as u64))
            .finalize(account.public_key())
            .unwrap();
        out.push(Arc::new(account.sign(event).await));
    }
    out
}

/// RELAY=1: arrivals come from a relay, so `fava-events` verifies each new event's signature.
fn relays_of() -> BTreeSet<RelayUrl> {
    if std::env::var("RELAY").is_ok() {
        BTreeSet::from([RelayUrl::parse("wss://r.example").unwrap()])
    } else {
        BTreeSet::new()
    }
}

/// PACE_SLEEP_US: idle gap before each paced event, so the worker has gone back to sleep.
fn pace_sleep() -> Option<u64> {
    std::env::var("PACE_SLEEP_US")
        .ok()
        .map(|v| v.parse().unwrap())
}

fn pct(sorted: &[u64], p: f64) -> f64 {
    sorted[((sorted.len() as f64 * p) as usize).min(sorted.len() - 1)] as f64 / 1000.0
}

struct Setup {
    cache: Arc<Timed>,
    contains_stored: Box<dyn Fn(&EventId) -> bool>,
    dir: Option<std::path::PathBuf>,
}
fn setup(backend: &str, tag: &str) -> Setup {
    match backend {
        "sqlite" => {
            let dir =
                std::env::temp_dir().join(format!("delivery-bench-{}-{tag}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let b = SqliteStoreBackend::open(dir.join("db.sqlite")).unwrap();
            let reader = b.clone();
            Setup {
                cache: Arc::new(Timed::new(Arc::new(EventStore::new(b)))),
                contains_stored: Box::new(move |id| {
                    !reader
                        .read(&[FilterSnapshot::new().id(*id)])
                        .unwrap()
                        .is_empty()
                }),
                dir: Some(dir),
            }
        }
        _ => {
            let b = MemoryStoreBackend::new(std::num::NonZeroUsize::new(1_000_000).unwrap());
            let reader = b.clone();
            Setup {
                cache: Arc::new(Timed::new(Arc::new(EventStore::new(b)))),
                contains_stored: Box::new(move |id| {
                    !reader
                        .read(&[FilterSnapshot::new().id(*id)])
                        .unwrap()
                        .is_empty()
                }),
                dir: None,
            }
        }
    }
}
impl Timed {
    fn new(inner: Arc<dyn EventCache>) -> Self {
        Self {
            inner,
            write_ns: 0.into(),
            deleted_ns: 0.into(),
            latest_ns: 0.into(),
            query_ns: 0.into(),
        }
    }
}

fn run(
    backend: &str,
    scn: &str,
    n: usize,
    paced: usize,
    burst: usize,
    w: &World,
    all: &[Arc<Event>],
) {
    const WARM: usize = 50;
    let s = setup(backend, &format!("{scn}-{n}"));
    let events = FavaEvents::new(s.cache.clone());
    let obs = FavaObservations::new(events.clone());
    let total_cb = Arc::new(AtomicU64::new(0));

    // registration
    let live0 = LIVE.load(Ordering::Relaxed);
    let t = Instant::now();
    let mut all_filters = Vec::with_capacity(n);
    let mut handles = Vec::with_capacity(n);
    for i in 0..n {
        let f = filters(scn, i, w);
        all_filters.push(f.clone());
        let c = Arc::clone(&total_cb);
        handles.push(obs.observe(
            Live::fixed(f),
            None,
            true,
            Arc::new(move |_| {
                c.fetch_add(1, Ordering::Relaxed);
                ObservationAdmission::Accepted
            }),
        ));
    }
    let reg = t.elapsed();
    let live1 = LIVE.load(Ordering::Relaxed);
    let reg_per = (live1.saturating_sub(live0)) as f64 / n as f64;

    let corpus = &all[..WARM + paced + burst];
    // expected matches per event (oracle over the filters; kind-1 events carry no limit effects)
    let expected: Vec<usize> = corpus
        .iter()
        .map(|e| {
            all_filters
                .iter()
                .filter(|fs| fs.iter().any(|f| matches_filter(e, f)))
                .count()
        })
        .collect();

    let settled = Arc::new(AtomicBool::new(false));
    let input = events.input();
    let mut target = 0u64;
    let mut lat = Vec::with_capacity(paced);
    let mut zero_lat = Vec::new();
    let mut matches_sum = 0usize;
    for (k, e) in corpus[..WARM + paced].iter().enumerate() {
        let exp = expected[k];
        if let Some(us) = pace_sleep() {
            std::thread::sleep(Duration::from_micros(us));
        }
        let rec = EventWithRelays {
            event: Arc::clone(e),
            relays: relays_of(),
        };
        settled.store(false, Ordering::Relaxed);
        let t = Instant::now();
        (input.record)(rec, None);
        if exp > 0 {
            target += exp as u64;
            while total_cb.load(Ordering::Acquire) < target {
                std::hint::spin_loop();
            }
        } else {
            let f = Arc::clone(&settled);
            (input.settled)(Box::new(move || f.store(true, Ordering::Release)));
            while !settled.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
        }
        let d = t.elapsed().as_nanos() as u64;
        if k >= WARM {
            matches_sum += exp;
            if exp > 0 {
                lat.push(d)
            } else {
                zero_lat.push(d)
            }
        }
    }
    // let the trailing worker work of the last paced event finish
    {
        let f = Arc::new(AtomicBool::new(false));
        let g = Arc::clone(&f);
        (input.settled)(Box::new(move || g.store(true, Ordering::Release)));
        while !f.load(Ordering::Acquire) {
            std::hint::spin_loop();
        }
    }
    let live2 = LIVE.load(Ordering::Relaxed);
    lat.sort_unstable();
    zero_lat.sort_unstable();

    // burst
    let burst_events = &corpus[WARM + paced..];
    let burst_matches: usize = expected[WARM + paced..].iter().sum();
    let (w0, d0, l0, q0) = (
        s.cache.write_ns.load(Ordering::Relaxed),
        s.cache.deleted_ns.load(Ordering::Relaxed),
        s.cache.latest_ns.load(Ordering::Relaxed),
        s.cache.query_ns.load(Ordering::Relaxed),
    );
    let cb0 = total_cb.load(Ordering::Relaxed);
    let t0 = Instant::now();
    for e in burst_events {
        (input.record)(
            EventWithRelays {
                event: Arc::clone(e),
                relays: relays_of(),
            },
            None,
        );
    }
    let sent = t0.elapsed();
    let f = Arc::new(AtomicBool::new(false));
    let g = Arc::clone(&f);
    (input.settled)(Box::new(move || g.store(true, Ordering::Release)));
    while !f.load(Ordering::Acquire) {
        std::hint::spin_loop();
    }
    let worker_done = t0.elapsed();
    let cbs = total_cb.load(Ordering::Relaxed) - cb0;
    s.cache.flush();
    let flushed = t0.elapsed();
    let last = burst_events.last().unwrap().id;
    assert!(
        (s.contains_stored)(&last),
        "the last burst event {last} is missing from the {backend} backend after flush"
    );
    let (w1, d1, l1, q1) = (
        s.cache.write_ns.load(Ordering::Relaxed),
        s.cache.deleted_ns.load(Ordering::Relaxed),
        s.cache.latest_ns.load(Ordering::Relaxed),
        s.cache.query_ns.load(Ordering::Relaxed),
    );
    let live3 = LIVE.load(Ordering::Relaxed);
    let b = burst_events.len() as f64;
    let per = |d: Duration| d.as_secs_f64() * 1e6 / b;
    let held = (live2.saturating_sub(live1)) as f64;
    let held_per = if matches_sum + WARM > 0 {
        held / (matches_sum as f64 + expected[..WARM].iter().sum::<usize>() as f64).max(1.0)
    } else {
        0.0
    };
    let zl = if zero_lat.is_empty() {
        (0.0, 0.0)
    } else {
        (pct(&zero_lat, 0.5), pct(&zero_lat, 0.99))
    };
    println!(
        "{backend},{scn},{n},match_avg={:.2},paced_n={},lat_p50_us={:.1},lat_p99_us={:.1},lat_max_us={:.1},zero_match_p50_us={:.1},zero_n={},\
burst_n={},burst_worker_us_per_ev={:.2},burst_ev_per_s={:.0},send_only_us_per_ev={:.3},flushed_us_per_ev={:.2},flushed_ev_per_s={:.0},\
cb_per_s={:.0},cache_write_us={:.2},cache_deleted_us={:.2},cache_latest_us={:.2},cache_query_us={:.2},\
reg_ms_total={:.1},reg_bytes_per_obs={:.0},held_bytes_per_delivery={:.0},mb_after_burst={:.1},burst_cbs={},burst_expected={}",
        matches_sum as f64 / paced as f64,
        lat.len() + zero_lat.len(),
        if lat.is_empty() { 0.0 } else { pct(&lat, 0.5) },
        if lat.is_empty() { 0.0 } else { pct(&lat, 0.99) },
        lat.last().copied().unwrap_or(0) as f64 / 1000.0,
        zl.0,
        zero_lat.len(),
        burst_events.len(),
        per(worker_done),
        b / worker_done.as_secs_f64(),
        per(sent),
        per(flushed),
        b / flushed.as_secs_f64(),
        cbs as f64 / worker_done.as_secs_f64(),
        (w1 - w0) as f64 / 1000.0 / b,
        (d1 - d0) as f64 / 1000.0 / b,
        (l1 - l0) as f64 / 1000.0 / b,
        (q1 - q0) as f64 / 1000.0 / b,
        reg.as_secs_f64() * 1000.0,
        reg_per,
        held_per,
        live3.saturating_sub(live0) as f64 / 1e6,
        cbs,
        burst_matches
    );
    let _ = zl;
    drop(handles);
    drop(obs);
    drop(events);
    if let Some(dir) = s.dir {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let backend = args[1].clone();
    let scenarios: Vec<String> = if args[2] == "every" {
        ["all", "one_indexed", "one_candidate", "one_broad", "mix"]
            .map(String::from)
            .to_vec()
    } else {
        args[2].split(',').map(String::from).collect()
    };
    let ns: Vec<usize> = args[3].split(',').map(|v| v.parse().unwrap()).collect();
    let paced: usize = args.get(4).map(|v| v.parse().unwrap()).unwrap_or(1000);
    let burst: usize = args.get(5).map(|v| v.parse().unwrap()).unwrap_or(2000);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let w = World {
        authors: (0..AUTHORS)
            .map(|i| TestAccount::new(&format!("a{i}")))
            .collect(),
    };
    for scn in &scenarios {
        let all = rt.block_on(corpus(scn, 50 + paced + burst, &w));
        for &n in &ns {
            // the memory held per delivery grows with N x events: cap the burst for large N
            let b = if n >= 10_000 { burst.min(500) } else { burst };
            run(&backend, scn, n, paced, b, &w, &all);
        }
    }
}
