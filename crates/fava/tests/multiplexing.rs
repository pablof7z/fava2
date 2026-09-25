//! The multiplexing benchmark (design decision 9 of `event-ingest-matching`):
//! `fan_in`, `fan_out` and `observer_latency`. Events arrive on many relay
//! REQs, often the same event from several relays, and are verified once,
//! matched, and delivered to many subscriptions and their observers; that
//! fan-in/fan-out behaviour, not store speed or single-filter matching, is
//! the headline number (`fava2-pad/directives.md`).
//!
//! Task 1.2 runs these three measures on TODAY'S code, before any of this
//! change's production rewrite, and records the numbers under "Before" in
//! `openspec/changes/event-ingest-matching/benchmarks.md`. No threshold is
//! asserted here; task 6.1 adds the "After" run with thresholds
//! once the rewrite lands.
//!
//! **Scope note (task 1.2, recorded here and in `benchmarks.md`).** Design
//! decision 9's table gives `fan_in` 100,000 distinct events and `fan_out`
//! 1,000 events per `k`. Run at those exact sizes, this benchmark's *shape*
//! (`k`, `R` and `W` values, which determine the cost curves the design
//! cares about) is unchanged, but the total wall-clock time to execute all
//! of `fan_in` x `fan_out` x `observer_latency` at full size, on today's
//! O(W) matcher and unbounded queues, is many multiples of what a single
//! interactive session can spend before group 2 (the actual rewrite) even
//! starts. Every measure here keeps the spec's `R`, `k` and `W` values
//! exactly; only the *iteration count* per data point (events streamed per
//! `R`, events accepted per `k`, bursts per `W`) is reduced, each constant
//! named and overridable by an environment variable so a full-size run is
//! one export away. This does not change what is measured, only how many
//! samples are taken of it.

#![allow(dead_code)]

#[path = "../../fava-events/tests/support/workload.rs"]
mod workload;

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use fava::{Fava, Scope, Sources};
use fava_accounts::Accounts;
use fava_event_model::{Source, SystemClock};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_live::{Live, Value};
use fava_publications::{MemoryPublicationStore, Publications};
use fava_relay::channel_transport::{ChannelConnection, ChannelTransport, Control};
use fava_relay::{Decline, InboundFrame, OutboundFrame};
use fava_subscriptions::{
    Item, LiveFilter, Request, Results, Subscription, begin_sync_hold_measurement,
    end_sync_hold_measurement,
};
use nostr::prelude::*;
use rand::SeedableRng;
use rand::rngs::Xoshiro256PlusPlus;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use workload::{Corpus, Watch as WorkloadWatch};

static BENCH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
const ACCEPT_BASELINE_P50_US: f64 = 155.542;

struct CountingAllocator;

// SAFETY: every operation is delegated to `System` with the original pointer
// and layout; the atomics only account for successfully allocated bytes.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let replacement = unsafe { System.realloc(pointer, layout, new_size) };
        if !replacement.is_null() {
            if new_size >= layout.size() {
                LIVE_BYTES.fetch_add(new_size - layout.size(), Ordering::Relaxed);
            } else {
                LIVE_BYTES.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        replacement
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

// ---------------------------------------------------------------------
// Iteration-count knobs (see the module doc's "Scope note"). Every one
// keeps design decision 9's structural inputs (R, k, W) and reduces only
// how many samples are taken.
// ---------------------------------------------------------------------

fn env_usize(name: &str, default: usize) -> usize {
    env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// Spec: 100,000, overridable with
/// `FAVA_BENCH_FAN_IN_EVENTS`.
fn fan_in_events() -> usize {
    env_usize("FAVA_BENCH_FAN_IN_EVENTS", 100_000)
}

/// Spec: W = 1,000. Overridable with `FAVA_BENCH_FAN_IN_WATCHES` (for fast
/// local iteration only; the recorded "Before" run uses the spec value).
fn fan_in_watches() -> usize {
    env_usize("FAVA_BENCH_FAN_IN_WATCHES", 1_000)
}

/// How long `fan_in` waits for one (R, copies) run to go quiescent before
/// treating it as broken rather than slow. Overridable with
/// `FAVA_BENCH_FAN_IN_QUIESCENCE_SECS`.
fn fan_in_quiescence_timeout_secs() -> u64 {
    env_usize("FAVA_BENCH_FAN_IN_QUIESCENCE_SECS", 180) as u64
}

/// Spec: 1,000 events per k, overridable with
/// `FAVA_BENCH_FAN_OUT_EVENTS_PER_K`.
fn fan_out_events_per_k() -> usize {
    env_usize("FAVA_BENCH_FAN_OUT_EVENTS_PER_K", 1_000)
}

/// Spec: W = 10,000 open, the rest (beyond k) matching nothing.
fn fan_out_decoys(k: usize) -> usize {
    env::var("FAVA_BENCH_FAN_OUT_DECOYS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| 10_000usize.saturating_sub(k))
}

/// Spec: unspecified trial count for single-event W runs. Default: 20,
/// overridable with `FAVA_BENCH_OBSERVER_TRIALS`.
fn observer_latency_trials() -> usize {
    env_usize("FAVA_BENCH_OBSERVER_TRIALS", 20)
}

/// Spec: bursts of 500 and 5,000,
/// overridable with `FAVA_BENCH_OBSERVER_BURST_SMALL` /
/// `FAVA_BENCH_OBSERVER_BURST_LARGE`.
fn observer_latency_bursts() -> (usize, usize) {
    (
        env_usize("FAVA_BENCH_OBSERVER_BURST_SMALL", 500),
        env_usize("FAVA_BENCH_OBSERVER_BURST_LARGE", 5_000),
    )
}

// ---------------------------------------------------------------------
// Loading real events (never the whole file: only a bounded prefix).
// ---------------------------------------------------------------------

fn load_events(path: &Path, limit: usize) -> Vec<Event> {
    let Ok(file) = File::open(path) else {
        // Portable fallback (design decision 9 / task 1.1): a machine
        // without the sample file still gets a real, seeded corpus.
        let mut seen = BTreeSet::new();
        return workload::fallback_events(20_260_914, limit.saturating_mul(2))
            .into_iter()
            .filter(timed_event)
            .filter(|event| seen.insert(event.id))
            .take(limit)
            .collect();
    };
    let mut events = Vec::with_capacity(limit.min(1_000_000));
    let mut seen = BTreeSet::new();
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(event) = Event::from_json(&line)
            && timed_event(&event)
            && seen.insert(event.id)
        {
            events.push(event);
        }
        if events.len() >= limit {
            break;
        }
    }
    if events.is_empty() {
        return workload::fallback_events(20_260_914, limit.saturating_mul(2))
            .into_iter()
            .filter(timed_event)
            .take(limit)
            .collect();
    }
    events
}

fn timed_event(event: &Event) -> bool {
    event.kind != Kind::EventDeletion
        && !event.kind.is_replaceable()
        && !event.kind.is_addressable()
        && event.tags.expiration().is_none()
}

fn corpus_and_events(limit: usize) -> (Corpus, Vec<Event>) {
    let events = load_events(&workload::events_path(), limit);
    let corpus = Corpus::from_events(&events);
    (corpus, events)
}

fn non_matching_watches(
    corpus: &Corpus,
    count: usize,
    rng: &mut Xoshiro256PlusPlus,
    probe: &Event,
) -> Vec<WorkloadWatch> {
    let mut watches = Vec::with_capacity(count);
    while watches.len() < count {
        let remaining = count - watches.len();
        watches.extend(
            corpus
                .draw_sweep(remaining.saturating_mul(2).saturating_add(7), rng)
                .into_iter()
                .filter(|watch| !watch.filter.match_event(probe, MatchEventOptions::new())),
        );
    }
    watches.truncate(count);
    watches
}

// ---------------------------------------------------------------------
// Relay fixture: one task per accepted connection, answering every REQ
// with EOSE at once (these are live feeds, never historical replay: this
// benchmark is about live multiplexing, not the cache), then writing an
// `EVENT` frame to every REQ whose filters match an event this fixture is
// told to send. Matching a REQ's filters against a ready `Event` is the
// only work this task does per event, per design decision 9's "Relays".
// ---------------------------------------------------------------------

struct RelaySink {
    events: mpsc::UnboundedSender<Arc<Event>>,
    raw_bursts: mpsc::UnboundedSender<Vec<Arc<Event>>>,
}

struct FrameRegistry(HashMap<EventId, OnceLock<Instant>>);

impl FrameRegistry {
    fn new(events: &[Arc<Event>]) -> Self {
        Self(
            events
                .iter()
                .map(|event| (event.id, OnceLock::new()))
                .collect(),
        )
    }

    fn record(&self, id: EventId, at: Instant) {
        if let Some(frame) = self.0.get(&id) {
            let _ = frame.set(at);
        }
    }

    fn get(&self, id: EventId) -> Option<Instant> {
        self.0.get(&id).and_then(OnceLock::get).copied()
    }
}

#[derive(Default)]
struct Fixture {
    relays: Mutex<HashMap<RelayUrl, RelaySink>>,
    active_reqs: Mutex<HashMap<RelayUrl, HashMap<String, Vec<Filter>>>>,
    /// Instant of the first `EVENT` frame any relay fixture wrote since
    /// the last [`Fixture::reset_first_frame`].
    first_frame: Mutex<Option<Instant>>,
    event_frames: Mutex<HashMap<EventId, Instant>>,
    frame_registry: Mutex<Option<Arc<FrameRegistry>>>,
    frames_sent: AtomicU64,
    reqs_seen: AtomicU64,
    /// Every background task this fixture owns: `dispatch_connections` and
    /// one `run_relay_fixture` per accepted connection. None of these are
    /// part of `Fava` and so `Fava::shutdown()` never touches them --
    /// aborting them is this harness's own job (see [`Bench::teardown`]).
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl Fixture {
    fn note_frame(&self, id: EventId) {
        let now = Instant::now();
        let mut guard = self.first_frame.lock().expect("fixture lock poisoned");
        if guard.is_none() {
            *guard = Some(now);
        }
        drop(guard);
        self.event_frames
            .lock()
            .expect("fixture frame lock poisoned")
            .entry(id)
            .or_insert(now);
        if let Some(registry) = self
            .frame_registry
            .lock()
            .expect("fixture frame registry poisoned")
            .as_ref()
        {
            registry.record(id, now);
        }
        self.frames_sent.fetch_add(1, Ordering::Relaxed);
    }

    fn reset_first_frame(&self) {
        *self.first_frame.lock().expect("fixture lock poisoned") = None;
        self.event_frames
            .lock()
            .expect("fixture frame lock poisoned")
            .clear();
        self.frames_sent.store(0, Ordering::Relaxed);
    }

    fn first_frame(&self) -> Option<Instant> {
        *self.first_frame.lock().expect("fixture lock poisoned")
    }

    fn frame_for(&self, id: EventId) -> Option<Instant> {
        self.event_frames
            .lock()
            .expect("fixture frame lock poisoned")
            .get(&id)
            .copied()
    }

    fn install_frame_registry(&self, events: &[Arc<Event>]) -> Arc<FrameRegistry> {
        let registry = Arc::new(FrameRegistry::new(events));
        *self
            .frame_registry
            .lock()
            .expect("fixture frame registry poisoned") = Some(Arc::clone(&registry));
        registry
    }

    fn track(&self, handle: JoinHandle<()>) {
        self.tasks
            .lock()
            .expect("fixture lock poisoned")
            .push(handle);
    }

    fn abort_tasks(&self) {
        for handle in self.tasks.lock().expect("fixture lock poisoned").drain(..) {
            handle.abort();
        }
    }
}

async fn run_relay_fixture(
    relay: RelayUrl,
    mut connection: ChannelConnection,
    mut event_rx: mpsc::UnboundedReceiver<Arc<Event>>,
    mut raw_burst_rx: mpsc::UnboundedReceiver<Vec<Arc<Event>>>,
    fixture: Arc<Fixture>,
) {
    // `connection.incoming` (capacity 16, like `connection.writes`) is the
    // channel this fixture writes inbound frames into; the app's own
    // per-connection task reads both directions. Sending an inbound frame
    // with `.await` inline in this loop can deadlock at scale: if that
    // app task is itself blocked writing a REQ into `connection.writes`
    // (also capacity 16) before it next reads `incoming`, and this loop is
    // blocked pushing into a full `incoming` before it next reads
    // `connection.writes`, neither side can make progress. One ordered
    // outbound pump owns that await while this loop stays available to drain
    // writes; unlike a task per frame, it remains bounded in task count.
    let incoming = connection.incoming.clone();
    let (outbound, mut outbound_rx) = mpsc::unbounded_channel::<(Option<EventId>, InboundFrame)>();
    let outbound_fixture = Arc::clone(&fixture);
    fixture.track(tokio::spawn(async move {
        while let Some((event_id, frame)) = outbound_rx.recv().await {
            if let Some(event_id) = event_id {
                outbound_fixture.note_frame(event_id);
            }
            if incoming.send(Ok(frame)).await.is_err() {
                break;
            }
        }
    }));
    let mut reqs: HashMap<String, Vec<Filter>> = HashMap::new();
    let mut events_open = true;
    loop {
        tokio::select! {
            write = connection.writes.recv() => {
                let Some(write) = write else { break };
                match &write.frame {
                    OutboundFrame::Req { subscription_id, filters } => {
                        reqs.insert(subscription_id.clone(), filters.clone());
                        fixture.active_reqs.lock().expect("fixture lock poisoned").insert(relay.clone(), reqs.clone());
                        fixture.reqs_seen.fetch_add(1, Ordering::Relaxed);
                        let subscription_id = subscription_id.clone();
                        write.complete();
                        let _ = outbound.send((None, InboundFrame::Eose { subscription_id }));
                    }
                    OutboundFrame::Close { subscription_id } => {
                        reqs.remove(subscription_id);
                        fixture.active_reqs.lock().expect("fixture lock poisoned").insert(relay.clone(), reqs.clone());
                        write.complete();
                    }
                    _ => write.complete(),
                }
            }
            event = event_rx.recv(), if events_open => {
                let Some(event) = event else {
                    events_open = false;
                    continue;
                };
                for (subscription_id, filters) in reqs.iter() {
                    if filters.iter().any(|filter| filter.match_event(&event, MatchEventOptions::new())) {
                        let subscription_id = subscription_id.clone();
                        let _ = outbound.send((
                            Some(event.id),
                            InboundFrame::Event {
                                subscription_id,
                                event: (*event).clone(),
                            },
                        ));
                    }
                }
            }
            burst = raw_burst_rx.recv() => {
                let Some(burst) = burst else { continue };
                let Some(subscription_id) = reqs.keys().next().cloned() else { continue };
                for event in burst {
                    let _ = outbound.send((
                        Some(event.id),
                        InboundFrame::Event {
                            subscription_id: subscription_id.clone(),
                            event: (*event).clone(),
                        },
                    ));
                }
            }
        }
    }
}

async fn dispatch_connections(mut control: Control, fixture: Arc<Fixture>) {
    loop {
        tokio::select! {
            connect = control.connects.recv() => {
                let Some(connect) = connect else { break };
                let relay = connect.relay.clone();
                let connection = connect.succeed();
                let (events_tx, events_rx) = mpsc::unbounded_channel();
                let (raw_bursts_tx, raw_bursts_rx) = mpsc::unbounded_channel();
                fixture
                    .relays
                    .lock()
                    .expect("fixture lock poisoned")
                    .insert(relay.clone(), RelaySink { events: events_tx, raw_bursts: raw_bursts_tx });
                let handle = tokio::spawn(run_relay_fixture(
                    relay,
                    connection,
                    events_rx,
                    raw_bursts_rx,
                    Arc::clone(&fixture),
                ));
                fixture.track(handle);
            }
            document = control.documents.recv() => {
                let Some(document) = document else { break };
                document.complete(fava_relay::DocumentResult::Missing);
            }
        }
    }
}

// ---------------------------------------------------------------------
// Assembly: `Fava` over SQLite, R relays on `ChannelTransport`, no routers.
// SQLite is the only current event store; this is the task's current-world
// adaptation of decision 9's pre-deletion memory-store wording.
// ---------------------------------------------------------------------

type Assembly = Fava<MemoryPublicationStore>;

static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

struct Bench {
    fava: Assembly,
    events: Events,
    relay_urls: Vec<RelayUrl>,
    fixture: Arc<Fixture>,
}

fn relay_url(index: usize) -> RelayUrl {
    format!("wss://relay{index}.bench.fava2.example")
        .parse()
        .expect("relay url parses")
}

/// One opened subscription under measurement: the background reader task,
/// the instant (ns since a shared epoch) of its most recent `Item::Event`,
/// and its running delivered count.
struct Observed {
    handle: JoinHandle<()>,
    live: Option<Live<Results>>,
    last_delivery_nanos: Arc<AtomicU64>,
    delivered: Arc<AtomicU64>,
    latencies_ms: Arc<Mutex<Vec<f64>>>,
    /// Re-deliveries of an equal-id record whose source set did not grow.
    redundant: Arc<AtomicU64>,
}

impl Bench {
    fn assemble(relay_count: usize) -> Self {
        let accounts = Accounts::new();
        let path = std::env::temp_dir().join(format!(
            "fava-multiplexing-{}-{}.db",
            std::process::id(),
            NEXT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        let events = Events::new(
            SqliteEventStore::<SystemClock>::create(path, Default::default())
                .expect("SQLite store opens"),
        );
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .expect("infallible publication store");
        let (transport, control) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events.clone(),
            publications,
            transport,
            Arc::new(Decline),
        );
        let fixture = Arc::new(Fixture::default());
        let dispatch_handle = tokio::spawn(dispatch_connections(control, Arc::clone(&fixture)));
        fixture.track(dispatch_handle);
        let relay_urls: Vec<RelayUrl> = (0..relay_count.max(1)).map(relay_url).collect();
        Self {
            fava,
            events,
            relay_urls,
            fixture,
        }
    }

    fn relay_set(&self) -> BTreeSet<RelayUrl> {
        self.relay_urls.iter().cloned().collect()
    }

    /// Opens one subscription for `filter` on every relay this bench has.
    fn open_subscription(&self, filter: Filter, epoch: Instant) -> Observed {
        self.open_request_with_frame_timing(Request::new([filter]), epoch, false, None, 0)
    }

    fn open_timed_subscription(
        &self,
        filter: Filter,
        epoch: Instant,
        registry: Option<Arc<FrameRegistry>>,
        expected_deliveries: usize,
    ) -> Observed {
        self.open_request_with_frame_timing(
            Request::new([filter]),
            epoch,
            false,
            registry,
            expected_deliveries,
        )
    }

    fn open_direct_request(&self, request: Request, epoch: Instant, keep_live: bool) -> Observed {
        self.open_request_with_frame_timing(request, epoch, keep_live, None, 0)
    }

    fn open_request_with_frame_timing(
        &self,
        request: Request,
        epoch: Instant,
        keep_live: bool,
        frame_registry: Option<Arc<FrameRegistry>>,
        expected_deliveries: usize,
    ) -> Observed {
        let mut subscription: Subscription = self
            .fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(self.relay_set()),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .subscribe(request)
            .expect("subscribe never fails on the benchmark SQLite store");
        let live = keep_live.then(|| subscription.live());
        let last_delivery_nanos = Arc::new(AtomicU64::new(0));
        let delivered = Arc::new(AtomicU64::new(0));
        let last_task = Arc::clone(&last_delivery_nanos);
        let delivered_task = Arc::clone(&delivered);
        let latencies_ms = Arc::new(Mutex::new(Vec::with_capacity(expected_deliveries)));
        let latencies_task = Arc::clone(&latencies_ms);
        let redundant = Arc::new(AtomicU64::new(0));
        let redundant_task = Arc::clone(&redundant);
        let fixture = Arc::clone(&self.fixture);
        let handle = tokio::spawn(async move {
            // One event level re-delivers an equal-id record when its source
            // set changes (another relay's copy). Copies of one id accepted
            // concurrently are not serialized (no lock by design), so a reader
            // may see {a}, {b}, then the merged {a,b}: each differs from the
            // record before it. Only a record identical to the previous one
            // for its id is a duplicate delivery.
            let mut last: std::collections::HashMap<EventId, BTreeSet<Source>> =
                std::collections::HashMap::new();
            while let Some(item) = subscription.next().await {
                if let Item::Event(event) = item {
                    let sources = event.sources().clone();
                    if let Some(previous) = last.insert(event.event().id, sources.clone()) {
                        if previous == sources {
                            redundant_task.fetch_add(1, Ordering::Relaxed);
                        }
                        continue;
                    }
                    let now = Instant::now();
                    let nanos = now.saturating_duration_since(epoch).as_nanos() as u64;
                    last_task.fetch_max(nanos, Ordering::Relaxed);
                    delivered_task.fetch_add(1, Ordering::Relaxed);
                    let frame = frame_registry
                        .as_ref()
                        .and_then(|registry| registry.get(event.event().id))
                        .or_else(|| {
                            if expected_deliveries != 0 {
                                fixture.frame_for(event.event().id)
                            } else {
                                None
                            }
                        });
                    if let Some(frame) = frame {
                        latencies_task
                            .lock()
                            .expect("observer latency lock poisoned")
                            .push(now.saturating_duration_since(frame).as_secs_f64() * 1_000.0);
                    }
                }
            }
        });
        Observed {
            handle,
            live,
            last_delivery_nanos,
            delivered,
            latencies_ms,
            redundant,
        }
    }

    /// Sends `event` on the relays at `relay_indices`.
    fn send_event(&self, event: &Arc<Event>, relay_indices: &[usize]) {
        let relays = self.fixture.relays.lock().expect("fixture lock poisoned");
        for &index in relay_indices {
            let url = &self.relay_urls[index];
            if let Some(sink) = relays.get(url) {
                let _ = sink.events.send(Arc::clone(event));
            }
        }
    }

    fn send_raw_burst(&self, events: Vec<Arc<Event>>, relay_index: usize) {
        let relays = self.fixture.relays.lock().expect("fixture lock poisoned");
        let url = &self.relay_urls[relay_index];
        relays[url]
            .raw_bursts
            .send(events)
            .expect("relay fixture remains open");
    }

    fn accept(&self, event: Event) {
        self.fava
            .accept(event)
            .expect("fresh valid event is accepted by SQLite");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_event_from_five_relays() {
    const RELAYS: usize = 5;
    const SUBSCRIPTIONS: usize = 100;
    const BOUND: Duration = Duration::from_secs(5);

    let accounts = Accounts::new();
    let path = std::env::temp_dir().join(format!(
        "fava-five-relays-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let events: Events = Events::new(
        SqliteEventStore::<SystemClock>::create(path, Default::default())
            .expect("SQLite store opens"),
    );
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .expect("infallible publication store");
    let (transport, mut control) = ChannelTransport::new();
    let fava = Fava::with_transport_and_authentication(
        accounts,
        events,
        publications,
        transport,
        Arc::new(Decline),
    );
    let relays: BTreeSet<_> = (0..RELAYS).map(relay_url).collect();
    let author = Keys::generate();
    let filter = Filter::new()
        .kind(Kind::TextNote)
        .author(author.public_key());
    let mut subscriptions: Vec<_> = (0..SUBSCRIPTIONS)
        .map(|_| {
            fava.scoped(Scope {
                sources: Sources {
                    on_relays: Some(relays.clone()),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .subscribe(Request::new([filter.clone()]))
            .expect("the subscription opens")
        })
        .collect();

    let mut connections = Vec::with_capacity(RELAYS);
    for _ in 0..RELAYS {
        let request = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .expect("relay connection was requested")
            .expect("transport remains open");
        let relay = request.relay.clone();
        let mut connection = request.succeed();
        let write = tokio::time::timeout(BOUND, connection.writes.recv())
            .await
            .expect("REQ was written")
            .expect("connection remains open");
        let OutboundFrame::Req {
            subscription_id, ..
        } = write.frame.clone()
        else {
            panic!("expected REQ, got {:?}", write.frame);
        };
        write.complete();
        connections.push((relay, connection, subscription_id));
    }

    for subscription in &mut subscriptions {
        let mut added = BTreeSet::new();
        for _ in 0..RELAYS {
            let item = tokio::time::timeout(BOUND, subscription.next())
                .await
                .expect("relay addition was yielded")
                .expect("subscription remains open");
            let Item::RelayAdded { relay, .. } = item else {
                panic!("expected relay addition, got {item:?}");
            };
            assert!(added.insert(relay), "each relay is added once");
        }
        assert_eq!(added, relays);
    }

    let note_n = EventBuilder::new(Kind::TextNote, "N")
        .finalize(&author)
        .unwrap();
    for (_, connection, subscription_id) in &connections {
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event: note_n.clone(),
            }))
            .await
            .unwrap();
    }
    for (_, connection, subscription_id) in &connections {
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
    }

    let live = subscriptions[0].live();
    tokio::time::timeout(BOUND, async {
        loop {
            let results = live.snapshot();
            if results.events.contains_key(&note_n.id)
                && relays.iter().all(|relay| {
                    results
                        .relays
                        .get(relay)
                        .is_some_and(|reply| reply.status == fava::RelayStatus::Eosed)
                })
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("N and every relay's EOSE reached the shared results");

    for subscription in &mut subscriptions {
        let item = tokio::time::timeout(BOUND, subscription.next())
            .await
            .expect("N was yielded")
            .expect("subscription remains open");
        assert!(matches!(item, Item::Event(event) if event.event().id == note_n.id));
        let mut answered = BTreeSet::new();
        for _ in 0..RELAYS {
            let item = tokio::time::timeout(BOUND, subscription.next())
                .await
                .expect("EOSE was yielded")
                .expect("subscription remains open");
            let Item::Eose(relay) = item else {
                panic!("expected EOSE, got {item:?}");
            };
            assert!(answered.insert(relay), "each relay yields EOSE once");
        }
        assert_eq!(answered, relays);
    }

    let note_m = EventBuilder::new(Kind::TextNote, "M")
        .finalize(&author)
        .unwrap();
    let (_, connection, subscription_id) = &connections[0];
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: subscription_id.clone(),
            event: note_m.clone(),
        }))
        .await
        .unwrap();
    for subscription in &mut subscriptions {
        tokio::time::timeout(BOUND, async {
            loop {
                match subscription.next().await {
                    Some(Item::Event(event)) if event.event().id == note_m.id => break,
                    Some(Item::Event(event)) if event.event().id == note_n.id => {
                        assert!(
                            event.sources().len() > 1,
                            "a repeated N item only reports source-set enrichment"
                        );
                    }
                    Some(item) => panic!("expected M or enriched N, got {item:?}"),
                    None => panic!("subscription closed before M"),
                }
            }
        })
        .await
        .expect("M was yielded");
    }

    fava.shutdown().await;
}

/// Waits until every one of `r` relays has a live connection in `fixture`,
/// or `timeout` elapses. At larger `R`, a fixed sleep after opening
/// subscriptions is not long enough for every relay's connection to land
/// (observed directly: 30/50 connected at the 200ms mark for `fan_in`
/// R=50), and `Bench::send_event` silently drops an event addressed to a
/// relay index with no connection yet, undercounting that run.
async fn wait_for_relay_connections(fixture: &Fixture, r: usize, timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if fixture.relays.lock().expect("fixture lock poisoned").len() >= r {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Waits until every assigned relay has an active REQ covering each event that
/// the workload says should be delivered. REQ packing can differ by relay, so
/// equal REQ counts are neither necessary nor sufficient.
async fn wait_for_relay_coverage(
    fixture: &Fixture,
    relay_urls: &[RelayUrl],
    events: &[Arc<Event>],
    assignment: &HashMap<EventId, Vec<usize>>,
    expected_pairs: &HashMap<EventId, usize>,
    timeout: Duration,
) -> bool {
    let start = Instant::now();
    loop {
        let missing = {
            let requests = fixture.active_reqs.lock().expect("fixture lock poisoned");
            events
                .iter()
                .find(|event| {
                    expected_pairs.get(&event.id).copied().unwrap_or(0) > 0
                        && assignment
                            .get(&event.id)
                            .into_iter()
                            .flatten()
                            .any(|index| {
                                requests.get(&relay_urls[*index]).is_none_or(|reqs| {
                                    !reqs.values().flatten().any(|filter| {
                                        filter.match_event(event, MatchEventOptions::new())
                                    })
                                })
                            })
                })
                .map(|event| event.id)
        };
        if missing.is_none() {
            return true;
        }
        if start.elapsed() >= timeout {
            let requests = fixture.active_reqs.lock().expect("fixture lock poisoned");
            let mut counts: Vec<_> = requests.values().map(HashMap::len).collect();
            counts.sort_unstable();
            println!(
                "relay coverage timeout: active REQ counts={counts:?}, first missing event={}",
                missing.expect("missing was checked")
            );
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn abort_all(observed: impl IntoIterator<Item = Observed>) {
    for o in observed {
        o.handle.abort();
    }
}

/// Ends one bench cleanly before the next variant/`R`/`k`/`W` starts.
///
/// `Fava::shutdown` (a plain `fn`) does call every owner's own `shutdown`,
/// and each of those does its stopping work synchronously before it
/// returns a future (e.g. `Subscriptions::shutdown` sends `stop` and
/// closes its task tracker at once, `crates/fava-subscriptions/src/
/// lib.rs:439-452`) -- so `Fava`'s `Drop` calling `self.shutdown()` does
/// start shutdown even though it drops the returned future unpolled. What
/// it does *not* do is wait for the owners' already-spawned tasks to
/// finish. So relying on `Bench` simply going out of scope is not a
/// correctness bug in `Fava`, but it is not enough for *this harness*:
/// every relay connection, `run_network` task and queued (potentially
/// still-arriving) event from the finished variant stays alive for a
/// while, competing with the next variant's fresh subscriptions and relay
/// fixture for the same 4 Tokio worker threads. On a large run this
/// starves the next variant outright: it was the cause of the all-zero
/// "with copies" and second-burst results this benchmark produced before
/// this fix (see the module doc's Scope note and the "Before" section of
/// benchmarks.md for the full account). Aborting every reader task first,
/// then explicitly awaiting `Fava::shutdown()` to completion, is this
/// harness's own measurement isolation between variants, not a fava-2
/// defect being worked around.
async fn finish(bench: Bench, observed: impl IntoIterator<Item = Observed>) {
    abort_all(observed);
    // Let `Fava`'s owners finish closing their side of every connection on
    // their own terms first. Aborting this harness's own relay-fixture
    // tasks *before* that finished (tried first) crashed the whole
    // process: `fava_relay::relay::RelayInner`'s own `Drop` calls
    // `Shared::lock().expect(..)` (`crates/fava-relay/src/relay.rs:
    // 558-560`, `:207-214`), and when the relay's lock was poisoned by an
    // earlier panic (from the hard task abort landing mid-operation), that
    // `expect` panics again during unwind, which aborts the process. This
    // is a real fava-relay defect -- a `Drop` that panics on a poisoned
    // lock after an earlier panic, not a shutdown-path defect -- that the
    // lead is tracking separately; this harness just must not trigger it.
    // Once `shutdown()` returns, `Fava`'s owners hold nothing more in this
    // transport, so this harness's own tasks are safe to abort.
    bench.fava.shutdown().await;
    // `dispatch_connections` and `run_relay_fixture` are never part of
    // `Fava`'s own task tracking (see `Fixture::tasks`'s doc), so without
    // this a fixture still working through a large backlog of queued
    // events keeps spawning delivery-send tasks and consuming worker
    // threads for a long time after this variant is done with it --
    // starving the next variant's setup (this was the R=10-after-R=1
    // "connected_relays=0/10" bug; see benchmarks.md's "Before" section).
    bench.fixture.abort_tasks();
}

fn sum_delivered(observed: &[Observed]) -> u64 {
    observed
        .iter()
        .map(|o| o.delivered.load(Ordering::Relaxed))
        .sum()
}

fn assert_no_redundant_deliveries(observed: &[Observed]) {
    let redundant: u64 = observed
        .iter()
        .map(|o| o.redundant.load(Ordering::Relaxed))
        .sum();
    assert_eq!(
        redundant, 0,
        "readers received the same record again without a new source"
    );
}

fn max_last_nanos(observed: &[Observed]) -> u64 {
    observed
        .iter()
        .map(|o| o.last_delivery_nanos.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0)
}

fn latency_samples(observed: &[Observed]) -> Vec<f64> {
    let mut samples: Vec<f64> = observed
        .iter()
        .flat_map(|observer| {
            observer
                .latencies_ms
                .lock()
                .expect("observer latency lock poisoned")
                .clone()
        })
        .collect();
    samples.sort_by(|a, b| a.total_cmp(b));
    samples
}

fn expected_pairs_by_event(
    watches: &[WorkloadWatch],
    events: &[Arc<Event>],
) -> HashMap<EventId, usize> {
    events
        .iter()
        .map(|event| {
            let pairs = watches
                .iter()
                .filter(|watch| watch.filter.match_event(event, MatchEventOptions::new()))
                .count();
            (event.id, pairs)
        })
        .collect()
}

fn expected_pairs_with_watch_counts(
    watches: &[WorkloadWatch],
    events: &[Arc<Event>],
) -> (HashMap<EventId, usize>, Vec<usize>) {
    let mut by_watch = vec![0; watches.len()];
    let by_event = events
        .iter()
        .map(|event| {
            let mut pairs = 0;
            for (index, watch) in watches.iter().enumerate() {
                if watch.filter.match_event(event, MatchEventOptions::new()) {
                    pairs += 1;
                    by_watch[index] += 1;
                }
            }
            (event.id, pairs)
        })
        .collect();
    (by_event, by_watch)
}

/// Polls `sum` (a closure reading whatever counters this call cares
/// about) until it has reached `at_least` and stayed unchanged for
/// `quiet`, or until `timeout` elapses. Returns whether it settled by
/// quiescence (`true`) or hit the timeout (`false`). A generous quiet
/// window plus a bounded overall timeout stands in for design decision
/// 11's precomputed "linear match of the workload" expected-pairs count,
/// which this reduced run does not precompute (module doc's Scope note).
async fn wait_for_quiescence(
    mut sum: impl FnMut() -> u64,
    at_least: u64,
    quiet: Duration,
    timeout: Duration,
) -> bool {
    let start = Instant::now();
    let mut last_seen = sum();
    let mut last_change = Instant::now();
    loop {
        if last_seen >= at_least && last_change.elapsed() >= quiet {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
        let now = sum();
        if now != last_seen {
            last_seen = now;
            last_change = Instant::now();
        }
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[rank.min(sorted.len() - 1)]
}

// ---------------------------------------------------------------------
// fan_in
// ---------------------------------------------------------------------

#[test]
#[ignore]
fn fan_in() {
    let _serial = BENCH_LOCK.blocking_lock();
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .max_blocking_threads(4)
        .enable_all()
        .build()
        .expect("fan-in runtime builds")
        .block_on(fan_in_measure());
}

fn benchmark_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("benchmark runtime builds")
}

async fn fan_in_measure() {
    let event_count = fan_in_events();
    let (corpus, events) = corpus_and_events(event_count);
    let events: Vec<Arc<Event>> = events.into_iter().map(Arc::new).collect();
    println!("fan_in: {} distinct events (spec: 100,000)", events.len());

    let r_values: Vec<usize> = env::var("FAVA_BENCH_FAN_IN_R")
        .ok()
        .map(|v| v.split(',').filter_map(|s| s.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 10, 50]);
    let mut measured: HashMap<(usize, bool), Vec<FanInMetrics>> = HashMap::new();
    for r in r_values {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(4_100 + r as u64);
        let watches: Vec<WorkloadWatch> = corpus.draw_sweep(fan_in_watches(), &mut rng);
        let expected_by_event = expected_pairs_by_event(&watches, &events);
        println!("fan_in R={r}: {} watches", watches.len());

        for (label, with_copies) in [("without copies", false), ("with copies", true)] {
            let repetitions = usize::from(!with_copies && matches!(r, 1 | 10)) + 1;
            for run in 0..repetitions {
                let relay_assignment = with_copies.then(|| {
                    corpus.relay_assignment(
                        r,
                        &mut Xoshiro256PlusPlus::seed_from_u64(9_000 + r as u64),
                    )
                });
                let result = run_fan_in_cell(
                    r,
                    label,
                    relay_assignment,
                    run + 1,
                    &events,
                    &watches,
                    &expected_by_event,
                )
                .await;
                measured.entry((r, with_copies)).or_default().push(result);
            }
        }
    }

    if let (Some(r1), Some(r50)) = (measured.get(&(1, false)), measured.get(&(50, false))) {
        let baseline_low = r1
            .iter()
            .map(|run| run.events_per_second)
            .fold(f64::INFINITY, f64::min);
        let spread = r1
            .iter()
            .map(|run| run.events_per_second)
            .fold(0.0_f64, f64::max)
            - baseline_low;
        let floor = (baseline_low - spread.max(baseline_low * 0.10)).max(0.0);
        assert!(
            r50[0].events_per_second >= floor,
            "fan_in R=50 without copies {:.1} events/s is below R=1 baseline margin {:.1}",
            r50[0].events_per_second,
            floor
        );
    }
    if let (Some(without), Some(with)) = (measured.get(&(10, false)), measured.get(&(10, true))) {
        let baseline_low = without
            .iter()
            .map(|run| run.frames_per_second)
            .fold(f64::INFINITY, f64::min);
        let spread = without
            .iter()
            .map(|run| run.frames_per_second)
            .fold(0.0_f64, f64::max)
            - baseline_low;
        let floor = (baseline_low - spread.max(baseline_low * 0.10)).max(0.0);
        assert!(
            with[0].frames_per_second >= floor,
            "fan_in R=10 with copies {:.1} frames/s is below no-copy baseline margin {:.1}",
            with[0].frames_per_second,
            floor
        );
    }

    if env::var_os("FAVA_BENCH_FAN_IN_R").is_none() {
        for threads in [1usize, 2, 4] {
            let events = events.clone();
            let mut rng = Xoshiro256PlusPlus::seed_from_u64(4_101);
            let watches = corpus.draw_sweep(fan_in_watches(), &mut rng);
            let expected_by_event = expected_pairs_by_event(&watches, &events);
            let handle = tokio::task::spawn_blocking(move || {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(threads)
                    .max_blocking_threads(threads)
                    .enable_all()
                    .build()
                    .expect("benchmark runtime builds")
                    .block_on(run_fan_in_cell(
                        1,
                        &format!("without copies workers={threads} blocking={threads}"),
                        None,
                        1,
                        &events,
                        &watches,
                        &expected_by_event,
                    ))
            });
            let _ = handle.await.expect("fan-in runtime thread completes");
        }
    }
}

struct FanInMetrics {
    events_per_second: f64,
    frames_per_second: f64,
}

async fn run_fan_in_cell(
    r: usize,
    label: &str,
    relay_assignment: Option<HashMap<EventId, Vec<usize>>>,
    run: usize,
    events: &[Arc<Event>],
    watches: &[WorkloadWatch],
    expected_by_event: &HashMap<EventId, usize>,
) -> FanInMetrics {
    let bench = Bench::assemble(r);
    let epoch = Instant::now();
    let mut readers = Vec::with_capacity(watches.len());
    for watch in watches {
        readers.push(bench.open_subscription(watch.filter.clone(), epoch));
    }
    assert!(
        wait_for_relay_connections(&bench.fixture, r, Duration::from_secs(10)).await,
        "fan_in R={r} {label}: not every relay connected within 10s"
    );
    let relay_assignment = relay_assignment.unwrap_or_else(|| {
        events
            .iter()
            .enumerate()
            .map(|(index, event)| (event.id, vec![index % r]))
            .collect()
    });
    assert!(
        wait_for_relay_coverage(
            &bench.fixture,
            &bench.relay_urls,
            events,
            &relay_assignment,
            expected_by_event,
            Duration::from_secs(fan_in_quiescence_timeout_secs()),
        )
        .await,
        "fan_in R={r} {label}: assigned relays lacked matching REQs"
    );
    bench.fixture.reset_first_frame();
    let send_start = Instant::now();
    for (index, event) in events.iter().enumerate() {
        let relays = relay_assignment
            .get(&event.id)
            .cloned()
            .unwrap_or_else(|| vec![index % r]);
        bench.send_event(event, &relays);
    }
    let send_elapsed = send_start.elapsed();
    let reached = wait_for_quiescence(
        || sum_delivered(&readers),
        expected_by_event.values().sum::<usize>() as u64,
        Duration::from_millis(400),
        Duration::from_secs(fan_in_quiescence_timeout_secs()),
    )
    .await;
    let delivered_total = sum_delivered(&readers);
    assert_no_redundant_deliveries(&readers);
    assert!(
        reached && delivered_total > 0,
        "fan_in R={r} {label}: invalid incomplete run, deliveries={delivered_total}"
    );
    let first = bench.fixture.first_frame().expect("at least one frame");
    let last = epoch + Duration::from_nanos(max_last_nanos(&readers));
    let window = last.saturating_duration_since(first);
    assert!(window > Duration::ZERO);
    let frames = bench.fixture.frames_sent.load(Ordering::Relaxed);
    let events_per_second = events.len() as f64 / window.as_secs_f64();
    let frames_per_second = frames as f64 / window.as_secs_f64();
    println!(
        "fan_in R={r} {label} run={run}: send_wall={send_elapsed:?} window={window:?} distinct_events/s={events_per_second:.1} delivered_pairs/s={:.1} frames/s={frames_per_second:.1} frames/distinct={:.3} deliveries={delivered_total} frames={frames}",
        delivered_total as f64 / window.as_secs_f64(),
        frames as f64 / events.len() as f64
    );
    finish(bench, readers).await;
    FanInMetrics {
        events_per_second,
        frames_per_second,
    }
}

// ---------------------------------------------------------------------
// fan_out
// ---------------------------------------------------------------------

async fn frame_fan_out(k: usize, events_per_k: usize) {
    let bench = Bench::assemble(1);
    let epoch = Instant::now();
    let author = Keys::generate();
    let filter = Filter::new()
        .kind(Kind::TextNote)
        .author(author.public_key());
    let mut readers = Vec::with_capacity(k);
    for _ in 0..k {
        readers.push(bench.open_subscription(filter.clone(), epoch));
    }
    let (corpus, _decoy_events) = corpus_and_events(200);
    let probe = EventBuilder::new(Kind::TextNote, "fan_out frame decoy probe")
        .finalize(&author)
        .expect("probe signs");
    let mut decoy_rng = Xoshiro256PlusPlus::seed_from_u64(15_500 + k as u64);
    let decoy_watches = non_matching_watches(&corpus, fan_out_decoys(k), &mut decoy_rng, &probe);
    let mut decoy_readers = Vec::with_capacity(decoy_watches.len());
    for watch in decoy_watches {
        decoy_readers.push(bench.open_subscription(watch.filter, epoch));
    }
    assert!(
        wait_for_relay_connections(&bench.fixture, 1, Duration::from_secs(10)).await,
        "fan_out frame k={k}: relay did not connect"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    bench.fixture.reset_first_frame();

    let mut samples = Vec::with_capacity(events_per_k);
    for i in 0..events_per_k {
        let event = Arc::new(
            EventBuilder::new(Kind::TextNote, format!("fan_out frame k={k} i={i}"))
                .finalize(&author)
                .expect("note signs"),
        );
        let before = sum_delivered(&readers);
        bench.send_event(&event, &[0]);
        let target = before + k as u64;
        assert!(
            wait_for_quiescence(
                || sum_delivered(&readers),
                target,
                Duration::from_millis(20),
                Duration::from_secs(30),
            )
            .await,
            "fan_out frame k={k}: observers did not receive event {i}"
        );
        let frame = bench
            .fixture
            .frame_for(event.id)
            .expect("fixture records each EVENT frame");
        let last = epoch + Duration::from_nanos(max_last_nanos(&readers));
        samples.push(last.saturating_duration_since(frame).as_secs_f64() * 1_000.0);
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    println!(
        "fan_out frame identical k={k}: frame-to-last-next() p50={:.3}ms p99={:.3}ms (n={})",
        percentile(&samples, 0.50),
        percentile(&samples, 0.99),
        samples.len()
    );
    finish(bench, readers.into_iter().chain(decoy_readers)).await;
}

#[test]
#[ignore]
fn fan_out() {
    let _serial = BENCH_LOCK.blocking_lock();
    benchmark_runtime().block_on(fan_out_measure());
}

async fn fan_out_measure() {
    let events_per_k = fan_out_events_per_k();
    println!("fan_out: {events_per_k} events per k (spec: 1,000), W=10,000 total open");

    for shape in [
        FanOutShape::Shared,
        FanOutShape::SharedHandle,
        FanOutShape::Unshared,
    ] {
        for held_results in [false, true] {
            let mut metrics = Vec::new();
            for k in [1usize, 100, 10_000] {
                metrics.push(run_fan_out(shape, held_results, k, events_per_k).await);
            }
            let early = metrics[0].cost_to(&metrics[1]);
            let late = metrics[1].cost_to(&metrics[2]);
            println!(
                "fan_out {} held_results={held_results}: cost per extra subscription k=1..100 {early:.3}us, k=100..10000 {late:.3}us",
                shape.name()
            );
            if events_per_k >= 1_000
                && !held_results
                && matches!(shape, FanOutShape::Shared | FanOutShape::Unshared)
            {
                let repeat_low = run_fan_out(shape, false, 1, events_per_k).await;
                let repeat_high = run_fan_out(shape, false, 100, events_per_k).await;
                let repeated_early = repeat_low.cost_to(&repeat_high);
                let baseline = early.max(repeated_early);
                let margin = (early - repeated_early).abs().max(baseline * 0.10);
                let limit = baseline + margin;
                println!(
                    "fan_out {} slope baseline repeat: first={early:.3}us second={repeated_early:.3}us limit={limit:.3}us",
                    shape.name()
                );
                assert!(
                    late <= limit,
                    "fan_out {}: later slope {late:.3} us exceeds repeated early-slope margin {limit:.3} us",
                    shape.name()
                );
            }
        }
    }
    for k in [1usize, 100, 10_000] {
        frame_fan_out(k, events_per_k).await;
    }
}

#[derive(Clone, Copy)]
enum FanOutShape {
    Shared,
    SharedHandle,
    Unshared,
}

impl FanOutShape {
    fn name(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::SharedHandle => "shared-handle",
            Self::Unshared => "unshared",
        }
    }
}

struct FanOutMetrics {
    k: usize,
    p50_ms: f64,
}

impl FanOutMetrics {
    fn cost_to(&self, other: &Self) -> f64 {
        ((other.p50_ms - self.p50_ms).max(0.0) * 1_000.0) / (other.k - self.k) as f64
    }
}

async fn run_fan_out(
    shape: FanOutShape,
    held_results: bool,
    k: usize,
    events_per_k: usize,
) -> FanOutMetrics {
    let decoys = fan_out_decoys(k);
    let bench = Bench::assemble(1);
    let epoch = Instant::now();
    let matching_author = Keys::generate();
    let matching_filter = Filter::new()
        .kind(Kind::TextNote)
        .author(matching_author.public_key());
    let mut live_kinds = Vec::with_capacity(
        matches!(shape, FanOutShape::Unshared)
            .then_some(k)
            .unwrap_or(0),
    );
    let mut matching_readers = Vec::with_capacity(k);
    for _ in 0..k {
        let request = match shape {
            FanOutShape::Shared | FanOutShape::SharedHandle => {
                Request::new([matching_filter.clone()])
            }
            FanOutShape::Unshared => {
                let kinds = Value::new(BTreeSet::from([Kind::TextNote]));
                let request = Request::new([LiveFilter::from(
                    Filter::new().author(matching_author.public_key()),
                )
                .kinds(kinds.live())]);
                live_kinds.push(kinds);
                request
            }
        };
        matching_readers.push(bench.open_direct_request(request, epoch, held_results));
    }

    let (corpus, _decoy_events) = corpus_and_events(200);
    let mut decoy_rng = Xoshiro256PlusPlus::seed_from_u64(5_500 + k as u64);
    let decoy_probe = EventBuilder::new(Kind::TextNote, "fan_out decoy probe")
        .finalize(&matching_author)
        .expect("probe signs");
    let decoy_watches = non_matching_watches(&corpus, decoys, &mut decoy_rng, &decoy_probe);
    let mut decoy_readers = Vec::with_capacity(decoy_watches.len());
    for watch in &decoy_watches {
        decoy_readers.push(bench.open_subscription(watch.filter.clone(), epoch));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;

    if held_results {
        for i in 0..100 {
            let note = EventBuilder::new(Kind::TextNote, format!("fan_out held seed {k}/{i}"))
                .finalize(&matching_author)
                .expect("note signs");
            let before = sum_delivered(&matching_readers);
            bench.accept(note);
            assert!(
                wait_for_quiescence(
                    || sum_delivered(&matching_readers),
                    before + k as u64,
                    Duration::from_millis(5),
                    Duration::from_secs(30),
                )
                .await,
                "fan_out {} held-results seed {i} did not reach every reader",
                shape.name()
            );
        }
    }
    let _held: Vec<_> = matching_readers
        .iter()
        .filter_map(|reader| reader.live.as_ref().map(Live::snapshot))
        .collect();
    if held_results {
        assert_eq!(_held.len(), k);
        assert!(_held.iter().all(|results| results.events.len() == 100));
    }

    let non_matching_author = Keys::generate();
    let mut accept_to_last_ms = Vec::with_capacity(events_per_k);
    let mut accept_return_ms = Vec::with_capacity(events_per_k);
    let mut non_matching_accept_ms = Vec::with_capacity(events_per_k);
    for i in 0..events_per_k {
        let note = EventBuilder::new(
            Kind::TextNote,
            format!("fan_out {} held={held_results} k={k} i={i}", shape.name()),
        )
        .finalize(&matching_author)
        .expect("note signs");
        let before = sum_delivered(&matching_readers);
        let accept_start = Instant::now();
        bench.accept(note);
        accept_return_ms.push(accept_start.elapsed().as_secs_f64() * 1_000.0);
        assert!(
            wait_for_quiescence(
                || sum_delivered(&matching_readers),
                before + k as u64,
                Duration::from_millis(20),
                Duration::from_secs(30),
            )
            .await,
            "fan_out {} held_results={held_results} k={k} event {i} did not reach every reader",
            shape.name()
        );
        let last = epoch + Duration::from_nanos(max_last_nanos(&matching_readers));
        accept_to_last_ms
            .push(last.saturating_duration_since(accept_start).as_secs_f64() * 1_000.0);

        let non_matching = EventBuilder::new(
            Kind::TextNote,
            format!(
                "non-matching {} held={held_results} k={k} i={i}",
                shape.name()
            ),
        )
        .finalize(&non_matching_author)
        .expect("note signs");
        let non_matching_start = Instant::now();
        bench.accept(non_matching);
        non_matching_accept_ms.push(non_matching_start.elapsed().as_secs_f64() * 1_000.0);
    }
    accept_to_last_ms.sort_by(|a, b| a.total_cmp(b));
    accept_return_ms.sort_by(|a, b| a.total_cmp(b));
    non_matching_accept_ms.sort_by(|a, b| a.total_cmp(b));
    let p50 = percentile(&accept_to_last_ms, 0.50);
    let p99 = percentile(&accept_to_last_ms, 0.99);
    println!(
        "fan_out {} held_results={held_results} k={k}: accept p50={:.3}ms p99={:.3}ms; accept-to-last-next p50={p50:.3}ms p99={p99:.3}ms; non-matching p99={:.3}ms max={:.3}ms (n={})",
        shape.name(),
        percentile(&accept_return_ms, 0.50),
        percentile(&accept_return_ms, 0.99),
        percentile(&non_matching_accept_ms, 0.99),
        non_matching_accept_ms.last().copied().unwrap_or(0.0),
        accept_to_last_ms.len()
    );
    if k == 10_000 && !held_results {
        match shape {
            FanOutShape::Shared | FanOutShape::SharedHandle => assert!(
                p99 <= 10.0,
                "fan_out {} k=10000 p99 {p99:.3} ms exceeds 10.000 ms",
                shape.name()
            ),
            FanOutShape::Unshared => assert!(
                p99 <= 136.0,
                "fan_out unshared k=10000 p99 {p99:.3} ms exceeds 136.000 ms"
            ),
        }
    }
    finish(bench, matching_readers.into_iter().chain(decoy_readers)).await;
    FanOutMetrics { k, p50_ms: p50 }
}

// ---------------------------------------------------------------------
// observer_latency
// ---------------------------------------------------------------------

#[test]
#[ignore]
fn observer_latency() {
    let _serial = BENCH_LOCK.blocking_lock();
    benchmark_runtime().block_on(observer_latency_measure());
}

async fn observer_latency_measure() {
    let trials = observer_latency_trials();
    let (small_burst, large_burst) = observer_latency_bursts();

    for &w in &[10usize, 1_000, 10_000] {
        let bench = Bench::assemble(1);
        let epoch = Instant::now();
        let (corpus, _seed_events) = corpus_and_events(200);
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(6_600 + w as u64);
        // Watch 0 is built explicitly as an unrestricted kind-1 filter, not
        // drawn from the sweep: the sweep's mixes are filtered by real
        // corpus authors/tags (design decision 9's table), which a fresh
        // probe key's note would not match, so relying on the draw to give
        // an always-matching watch 0 would time out every trial below.
        // The remaining w - 1 watches are the real decoy draw.
        let watches: Vec<WorkloadWatch> = corpus.draw_sweep(w.saturating_sub(1), &mut rng);
        let author = Keys::generate();
        let notes: Vec<_> = (0..trials)
            .map(|i| {
                Arc::new(
                    EventBuilder::new(Kind::TextNote, format!("observer_latency w={w} i={i}"))
                        .finalize(&author)
                        .expect("note signs"),
                )
            })
            .collect();
        let registry = bench.fixture.install_frame_registry(&notes);
        let mut readers = Vec::with_capacity(watches.len() + 1);
        readers.push(bench.open_timed_subscription(
            Filter::new().kind(Kind::TextNote),
            epoch,
            Some(Arc::clone(&registry)),
            trials,
        ));
        for watch in &watches {
            readers.push(bench.open_timed_subscription(
                watch.filter.clone(),
                epoch,
                Some(Arc::clone(&registry)),
                trials,
            ));
        }
        assert!(
            wait_for_relay_connections(&bench.fixture, 1, Duration::from_secs(10)).await,
            "observer_latency W={w}: relay did not connect"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        bench.fixture.reset_first_frame();

        // Watch 0 always matches (kind 1), so it always sees the probe.
        for note in &notes {
            let before = readers[0].delivered.load(Ordering::Relaxed);
            bench.send_event(note, &[0]);
            let target = before + 1;
            wait_for_quiescence(
                || readers[0].delivered.load(Ordering::Relaxed),
                target,
                Duration::from_millis(5),
                Duration::from_secs(5),
            )
            .await;
        }
        assert!(
            wait_for_quiescence(
                || sum_delivered(&readers),
                trials as u64,
                Duration::from_millis(100),
                Duration::from_secs(10),
            )
            .await,
            "observer_latency W={w}: observers did not quiesce"
        );
        let samples = latency_samples(&readers);
        assert!(!samples.is_empty(), "observer_latency W={w}: no samples");
        println!(
            "observer_latency W={w} R=1 single events: p50={:.3}ms p99={:.3}ms max={:.3}ms (pairs={})",
            percentile(&samples, 0.50),
            percentile(&samples, 0.99),
            samples.last().copied().unwrap_or(0.0),
            samples.len()
        );
        let p99 = percentile(&samples, 0.99);
        assert!(
            p99 <= 10.0,
            "observer_latency single W={w} p99 {p99:.3} ms exceeds 10.000 ms"
        );

        finish(bench, readers).await;
    }

    // W = 10,000 from mixes 1-7 at R = 10, bursts with copies. The pool
    // each burst's watches are drawn from is built from exactly that
    // burst's own events (not a separately-sampled prefix), so every drawn
    // filter's value is guaranteed to appear in an event this burst sends.
    {
        let w = 10_000usize;
        let r = 10usize;
        for burst in BTreeSet::from([small_burst, large_burst]) {
            let bench = Bench::assemble(r);
            let epoch = Instant::now();
            let (corpus, corpus_events) = corpus_and_events(burst);
            let batch: Vec<Arc<Event>> = corpus_events.into_iter().map(Arc::new).collect();
            let mut rng = Xoshiro256PlusPlus::seed_from_u64(7_700 + burst as u64);
            let watches: Vec<WorkloadWatch> = corpus.draw_sweep(w, &mut rng);
            let (expected_by_event, expected_by_watch) =
                expected_pairs_with_watch_counts(&watches, &batch);
            let expected_pairs: usize = expected_by_event.values().sum();
            let registry = bench.fixture.install_frame_registry(&batch);
            let mut readers = Vec::with_capacity(watches.len());
            for (watch, expected) in watches.iter().zip(expected_by_watch) {
                readers.push(bench.open_timed_subscription(
                    watch.filter.clone(),
                    epoch,
                    Some(Arc::clone(&registry)),
                    expected,
                ));
            }
            let connected =
                wait_for_relay_connections(&bench.fixture, r, Duration::from_secs(10)).await;
            assert!(
                connected,
                "observer_latency W={w} R={r} burst={burst}: not every relay connected within 10s"
            );
            let mut assign_rng = Xoshiro256PlusPlus::seed_from_u64(8_800 + burst as u64);
            let assignment = corpus.relay_assignment(r, &mut assign_rng);
            assert!(
                wait_for_relay_coverage(
                    &bench.fixture,
                    &bench.relay_urls,
                    &batch,
                    &assignment,
                    &expected_by_event,
                    Duration::from_secs(60),
                )
                .await,
                "observer_latency W={w} R={r} burst={burst}: assigned relays lacked matching REQs"
            );
            bench.fixture.reset_first_frame();
            let sent_at = Instant::now();
            for (i, event) in batch.iter().enumerate() {
                let relays = assignment
                    .get(&event.id)
                    .cloned()
                    .unwrap_or_else(|| vec![i % r]);
                bench.send_event(event, &relays);
            }
            let reached = wait_for_quiescence(
                || sum_delivered(&readers),
                expected_pairs as u64,
                Duration::from_millis(500),
                Duration::from_secs(120),
            )
            .await;
            let delivered_total = sum_delivered(&readers);
            assert_no_redundant_deliveries(&readers);
            let last_nanos = max_last_nanos(&readers);
            let last = epoch + Duration::from_nanos(last_nanos);
            let window = last.saturating_duration_since(sent_at);
            assert!(
                reached,
                "observer_latency W={w} R={r} burst={burst}: did not go quiescent \
                 (deliveries stalled at {delivered_total}) -- the run is invalid, not just slow"
            );
            assert!(
                delivered_total > 0,
                "observer_latency W={w} R={r} burst={burst}: zero deliveries -- either the \
                 harness is broken or this burst's corpus has no event matching any of the \
                 {w} drawn watches"
            );
            let samples = latency_samples(&readers);
            assert!(
                !samples.is_empty(),
                "observer_latency burst produced no samples"
            );
            println!(
                "observer_latency W={w} R={r} burst={burst}: quiescent={reached} \
                 p50={:.3}ms p99={:.3}ms max={:.3}ms frame-to-last={window:?} \
                 deliveries={delivered_total}",
                percentile(&samples, 0.50),
                percentile(&samples, 0.99),
                samples.last().copied().unwrap_or(0.0),
            );
            if delivered_total as usize != expected_pairs {
                for event in &batch {
                    let expected = expected_by_event[&event.id];
                    if expected > 0
                        && bench
                            .fava
                            .count(&[Filter::new().id(event.id)])
                            .expect("SQLite count succeeds")
                            == 0
                    {
                        println!(
                            "observer_latency missing event {} expected_pairs={expected} relays={:?}",
                            event.id,
                            assignment.get(&event.id)
                        );
                    }
                }
            }
            assert_eq!(
                delivered_total as usize, expected_pairs,
                "observer_latency burst delivered-pair count differs from the linear match"
            );
            let bound_ms = 10.0
                + burst as f64 * (ACCEPT_BASELINE_P50_US + 50.0) / 1_000.0
                + expected_pairs as f64 / 1_000.0;
            let p99 = percentile(&samples, 0.99);
            assert!(
                p99 <= bound_ms,
                "observer_latency burst={burst} p99 {p99:.3} ms exceeds formula bound {bound_ms:.3} ms (P={expected_pairs}, a50={ACCEPT_BASELINE_P50_US:.3} us)"
            );

            finish(bench, readers).await;
        }
    }

    batch_head_latency().await;
}

async fn batch_head_latency() {
    const BURST: usize = 1_000;
    let trials = env_usize("FAVA_BENCH_BATCH_HEAD_TRIALS", 100);
    let bench = Bench::assemble(1);
    let epoch = Instant::now();
    let matching = Keys::generate();
    let other = Keys::generate();
    let filter = Filter::new()
        .kind(Kind::TextNote)
        .author(matching.public_key());
    let readers = vec![bench.open_timed_subscription(filter, epoch, None, trials)];
    assert!(
        wait_for_relay_connections(&bench.fixture, 1, Duration::from_secs(10)).await,
        "observer_latency batch head: relay did not connect"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;

    for trial in 0..trials {
        let mut events = Vec::with_capacity(BURST);
        events.push(Arc::new(
            EventBuilder::new(Kind::TextNote, format!("batch head {trial}"))
                .finalize(&matching)
                .expect("note signs"),
        ));
        for index in 1..BURST {
            events.push(Arc::new(
                EventBuilder::new(Kind::TextNote, format!("batch tail {trial}/{index}"))
                    .finalize(&other)
                    .expect("note signs"),
            ));
        }
        let first = events[0].id;
        let last = events[BURST - 1].id;
        let before = readers[0].delivered.load(Ordering::Relaxed);
        bench.send_raw_burst(events, 0);
        assert!(
            wait_for_quiescence(
                || readers[0].delivered.load(Ordering::Relaxed),
                before + 1,
                Duration::from_millis(5),
                Duration::from_secs(10),
            )
            .await,
            "observer_latency batch head trial {trial} was not delivered"
        );
        let start = Instant::now();
        while bench
            .fava
            .count(&[Filter::new().id(last)])
            .expect("SQLite count succeeds")
            == 0
        {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "observer_latency batch head trial {trial} tail was not accepted"
            );
            tokio::task::yield_now().await;
        }
        assert!(bench.fixture.frame_for(first).is_some());
    }
    let samples = latency_samples(&readers);
    assert_eq!(samples.len(), trials);
    let p99 = percentile(&samples, 0.99);
    println!(
        "observer_latency batch head D={BURST}: p50={:.3}ms p99={p99:.3}ms max={:.3}ms (n={})",
        percentile(&samples, 0.50),
        samples.last().copied().unwrap_or(0.0),
        samples.len()
    );
    assert!(
        p99 <= 10.0,
        "observer_latency batch head p99 {p99:.3} ms exceeds 10.000 ms"
    );
    finish(bench, readers).await;
}

#[test]
#[ignore]
fn slow_observer() {
    let _serial = BENCH_LOCK.blocking_lock();
    benchmark_runtime().block_on(slow_observer_measure());
}

async fn slow_observer_measure() {
    let burst = env_usize("FAVA_BENCH_SLOW_OBSERVER_EVENTS", 5_000);
    let first = run_slow_observer("a1", burst, SlowObserverKind::Baseline).await;
    let second = run_slow_observer("a2", burst, SlowObserverKind::Baseline).await;
    let stalled = run_slow_observer("b", burst, SlowObserverKind::Stalled).await;
    let sleeping = run_slow_observer("c", burst, SlowObserverKind::Sleeping).await;

    let p99_spread = (first.p99_ms - second.p99_ms).abs();
    let p99_limit =
        first.p99_ms.max(second.p99_ms) + p99_spread.max(first.p99_ms.max(second.p99_ms) * 0.10);
    let rate_spread = (first.events_per_second - second.events_per_second).abs();
    let rate_floor = (first.events_per_second.min(second.events_per_second)
        - rate_spread.max(first.events_per_second.min(second.events_per_second) * 0.10))
    .max(0.0);
    for measured in [&stalled, &sleeping] {
        assert!(
            measured.p99_ms <= p99_limit,
            "slow_observer {} p99 {:.3} ms exceeds baseline margin {:.3} ms",
            measured.label,
            measured.p99_ms,
            p99_limit
        );
        assert!(
            measured.events_per_second >= rate_floor,
            "slow_observer {} rate {:.1} events/s is below baseline margin {:.1}",
            measured.label,
            measured.events_per_second,
            rate_floor
        );
    }
}

#[derive(Clone, Copy)]
enum SlowObserverKind {
    Baseline,
    Stalled,
    Sleeping,
}

struct SlowObserverMetrics {
    label: &'static str,
    p99_ms: f64,
    events_per_second: f64,
}

async fn run_slow_observer(
    label: &'static str,
    burst: usize,
    kind: SlowObserverKind,
) -> SlowObserverMetrics {
    let bench = Bench::assemble(10);
    let epoch = Instant::now();
    let (corpus, corpus_events) = corpus_and_events(burst);
    let batch: Vec<Arc<Event>> = corpus_events.into_iter().map(Arc::new).collect();
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(9_900 + burst as u64);
    let watches = corpus.draw_sweep(10_000, &mut rng);
    let (expected_by_event, expected_by_watch) = expected_pairs_with_watch_counts(&watches, &batch);
    let expected_pairs: usize = expected_by_event.values().sum();
    let registry = bench.fixture.install_frame_registry(&batch);
    let mut readers = Vec::with_capacity(watches.len());
    for (watch, expected) in watches.iter().zip(expected_by_watch) {
        readers.push(bench.open_timed_subscription(
            watch.filter.clone(),
            epoch,
            Some(Arc::clone(&registry)),
            expected,
        ));
    }

    let mut extra_handles = Vec::new();
    let mut stalled_live = None;
    let mut flat = None;
    if !matches!(kind, SlowObserverKind::Baseline) {
        let request = Request::new([Filter::new().kind(Kind::TextNote)]);
        let mut slow = bench
            .fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(bench.relay_set()),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .subscribe(request)
            .expect("slow observer opens");
        stalled_live = Some(slow.live());
        extra_handles.push(match kind {
            SlowObserverKind::Stalled => tokio::spawn(async move {
                let _ = slow.next().await;
                std::future::pending::<()>().await;
            }),
            SlowObserverKind::Sleeping => tokio::spawn(async move {
                while slow.next().await.is_some() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }),
            SlowObserverKind::Baseline => unreachable!(),
        });
        if matches!(kind, SlowObserverKind::Stalled) {
            flat = Some(
                bench
                    .fava
                    .scoped(Scope {
                        sources: Sources {
                            on_relays: Some(bench.relay_set()),
                            ..Sources::default()
                        },
                        ..Scope::default()
                    })
                    .unwrap()
                    .subscribe(Request::new([Filter::new().kind(Kind::TextNote)]))
                    .expect("flat-map observer opens")
                    .flat_map(|matched| [matched.event().id]),
            );
        }
    }

    assert!(
        wait_for_relay_connections(&bench.fixture, 10, Duration::from_secs(10)).await,
        "slow_observer {label}: relays did not connect"
    );
    let mut assignment_rng = Xoshiro256PlusPlus::seed_from_u64(10_100 + burst as u64);
    let assignment = corpus.relay_assignment(10, &mut assignment_rng);
    assert!(
        wait_for_relay_coverage(
            &bench.fixture,
            &bench.relay_urls,
            &batch,
            &assignment,
            &expected_by_event,
            Duration::from_secs(60),
        )
        .await,
        "slow_observer {label}: assigned relays lacked matching REQs"
    );
    bench.fixture.reset_first_frame();
    for (index, event) in batch.iter().enumerate() {
        let relays = assignment
            .get(&event.id)
            .cloned()
            .unwrap_or_else(|| vec![index % 10]);
        bench.send_event(event, &relays);
    }
    assert!(
        wait_for_quiescence(
            || sum_delivered(&readers),
            expected_pairs as u64,
            Duration::from_millis(500),
            Duration::from_secs(300),
        )
        .await,
        "slow_observer {label}: fast readers did not settle"
    );
    assert_no_redundant_deliveries(&readers);
    let samples = latency_samples(&readers);
    assert!(!samples.is_empty());
    let first_frame = bench.fixture.first_frame().expect("at least one frame");
    let last = epoch + Duration::from_nanos(max_last_nanos(&readers));
    let window = last.saturating_duration_since(first_frame);
    let events_per_second = burst as f64 / window.as_secs_f64();
    let p99_ms = percentile(&samples, 0.99);
    println!(
        "slow_observer {label}: p99={p99_ms:.3}ms max={:.3}ms distinct_events/s={events_per_second:.1} deliveries={} stalled_live_events={} flat_map_held={}",
        samples.last().copied().unwrap_or(0.0),
        sum_delivered(&readers),
        stalled_live
            .as_ref()
            .map_or(0, |live| live.snapshot().events.len()),
        flat.is_some()
    );
    for handle in extra_handles {
        handle.abort();
    }
    drop(flat);
    drop(stalled_live);
    finish(bench, readers).await;
    SlowObserverMetrics {
        label,
        p99_ms,
        events_per_second,
    }
}

#[test]
#[ignore]
fn memory() {
    let _serial = BENCH_LOCK.blocking_lock();
    benchmark_runtime().block_on(memory_measure());
}

async fn memory_measure() {
    for shape in [FanOutShape::Shared, FanOutShape::Unshared] {
        memory_fan_out(shape).await;
    }

    let readers = env_usize("FAVA_BENCH_MEMORY_READERS", 1_000);
    let churn = env_usize("FAVA_BENCH_MEMORY_CHURN", 5_000);
    // The churn fills the store's recent-id cache regardless of readers; that
    // residue is measured with no readers and subtracted from the retained
    // bytes, so the bound stays a delta over what readers cause.
    let residue = memory_queue_run(0, churn, true).await.final_delta;
    let twin = memory_queue_run(readers, churn, true).await;
    let stalled = memory_queue_run(readers, churn, false).await;
    let queued_items =
        readers.saturating_mul(churn.saturating_sub(1)) + readers.saturating_mul(churn);
    let queue_bytes = stalled.peak_delta.saturating_sub(twin.peak_delta);
    let bytes_per_item = queue_bytes as f64 / queued_items.max(1) as f64;
    let entry_size = std::mem::size_of::<Item>() + 2 * std::mem::size_of::<usize>();
    let per_item_limit = 2 * entry_size + 94;
    let retained = stalled
        .final_delta
        .max(twin.final_delta)
        .saturating_sub(residue);
    let retained_limit = readers * (4 * entry_size + 94);
    println!(
        "memory stalled-together readers={readers} flat_maps={readers} churn={churn}: queue_bytes={queue_bytes} queued_items={queued_items} bytes/item={bytes_per_item:.1} limit={per_item_limit}; retained_after_read={retained} (residue={residue}) limit={retained_limit}; longest_core_sync={:?}",
        stalled.longest_sync_hold
    );
    assert!(
        bytes_per_item <= per_item_limit as f64,
        "memory queued item uses {bytes_per_item:.1} B, exceeds {per_item_limit} B"
    );
    assert!(
        retained <= retained_limit,
        "memory retained {retained} B after readers caught up, exceeds {retained_limit} B"
    );
}

async fn memory_fan_out(shape: FanOutShape) {
    let bench = Bench::assemble(1);
    let epoch = Instant::now();
    let author = Keys::generate();
    let filter = Filter::new()
        .kind(Kind::TextNote)
        .author(author.public_key());
    let before = LIVE_BYTES.load(Ordering::Relaxed);
    let mut live_kinds = Vec::new();
    let mut readers = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        let request = match shape {
            FanOutShape::Shared => Request::new([filter.clone()]),
            FanOutShape::Unshared => {
                let kinds = Value::new(BTreeSet::from([Kind::TextNote]));
                let request =
                    Request::new([LiveFilter::from(Filter::new().author(author.public_key()))
                        .kinds(kinds.live())]);
                live_kinds.push(kinds);
                request
            }
            FanOutShape::SharedHandle => unreachable!(),
        };
        readers.push(bench.open_direct_request(request, epoch, false));
    }
    let opened = LIVE_BYTES.load(Ordering::Relaxed);
    let note = EventBuilder::new(Kind::TextNote, "memory fan out")
        .finalize(&author)
        .unwrap();
    bench.accept(note);
    assert!(
        wait_for_quiescence(
            || sum_delivered(&readers),
            10_000,
            Duration::from_millis(20),
            Duration::from_secs(30),
        )
        .await,
        "memory {} event did not reach every reader",
        shape.name()
    );
    let delivered = LIVE_BYTES.load(Ordering::Relaxed);
    println!(
        "memory {}: open_bytes={} bytes/subscription={:.1}; one_event_bytes={} bytes/reader={:.1}",
        shape.name(),
        opened.saturating_sub(before),
        opened.saturating_sub(before) as f64 / 10_000.0,
        delivered.saturating_sub(opened),
        delivered.saturating_sub(opened) as f64 / 10_000.0
    );
    drop(live_kinds);
    finish(bench, readers).await;
}

struct MemoryQueueMetrics {
    peak_delta: usize,
    final_delta: usize,
    longest_sync_hold: Duration,
}

async fn memory_queue_run(readers: usize, churn: usize, keep_up: bool) -> MemoryQueueMetrics {
    let bench = Bench::assemble(1);
    let author = Keys::generate();
    let request = Request::new([Filter::new()
        .kind(Kind::TextNote)
        .author(author.public_key())]);
    let handle = bench
        .fava
        .scoped(Scope {
            sources: Sources {
                relays: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();
    // Deterministic retention check: bytes live before any reader exists.
    // After every reader has caught up and been dropped, the process must be
    // back at this level; one run, no subtraction of a second ~1 GB run.
    let before_open = LIVE_BYTES.load(Ordering::Relaxed);
    let mut subscriptions: Vec<_> = (0..readers)
        .map(|_| handle.subscribe(request.clone()).unwrap())
        .collect();
    let flat_maps: Vec<_> = (0..readers)
        .map(|_| {
            handle
                .subscribe(request.clone())
                .unwrap()
                .flat_map(|matched| [matched.event().id])
        })
        .collect();
    let delivered = Arc::new(AtomicU64::new(0));
    let mut handles = Vec::new();
    if keep_up {
        for mut subscription in subscriptions.drain(..) {
            let delivered = Arc::clone(&delivered);
            handles.push(tokio::spawn(async move {
                while let Some(item) = subscription.next().await {
                    if matches!(item, Item::Event(_)) {
                        delivered.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }));
        }
    } else {
        for subscription in &mut subscriptions {
            let _ = tokio::time::timeout(Duration::from_millis(1), subscription.next()).await;
        }
    }
    let baseline = LIVE_BYTES.load(Ordering::Relaxed);
    let mut level = (!keep_up).then(|| subscriptions[0].live());
    begin_sync_hold_measurement();
    for index in 0..churn {
        let note = EventBuilder::new(Kind::TextNote, format!("memory churn {index}"))
            .finalize(&author)
            .unwrap();
        bench.accept(note);
        if keep_up {
            while delivered.load(Ordering::Relaxed) < ((index + 1) * readers) as u64 {
                tokio::task::yield_now().await;
            }
            for flat in &flat_maps {
                let _ = flat.snapshot();
            }
        } else if let Some(level) = &mut level {
            let _ = level.changed().await;
            let _ = level.snapshot();
        }
    }
    let longest_sync_hold = end_sync_hold_measurement();
    let peak = LIVE_BYTES.load(Ordering::Relaxed);
    if !keep_up {
        for subscription in &mut subscriptions {
            for _ in 0..churn {
                assert!(matches!(subscription.next().await, Some(Item::Event(_))));
            }
        }
        for flat in &flat_maps {
            let _ = flat.snapshot();
        }
    }
    // Readers are caught up. Release everything the readers own, force
    // deferred frees, then measure against the pre-open level.
    for handle in handles {
        handle.abort();
    }
    drop(level);
    drop(subscriptions);
    drop(flat_maps);
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    let final_bytes = LIVE_BYTES.load(Ordering::Relaxed);
    finish(bench, []).await;
    MemoryQueueMetrics {
        peak_delta: peak.saturating_sub(baseline),
        final_delta: final_bytes.saturating_sub(before_open),
        longest_sync_hold,
    }
}

/// Task 1.5's fixed ingest inputs for later thresholds. The pre-change text
/// names `Fava::accept`; save-before-delivery removed that facade method, so
/// the current-world equivalent measures the same one-event path directly at
/// `Events::accept` with no watch open.
#[test]
#[ignore]
fn accept_baseline() {
    let _serial = BENCH_LOCK.blocking_lock();
    const PREFILL: usize = 50_000;
    const MEASURED: usize = 10_000;
    let corpus = load_events(&workload::events_path(), PREFILL + MEASURED);
    assert_eq!(
        corpus.len(),
        PREFILL + MEASURED,
        "the baseline needs 60,000 removal-safe signed events"
    );
    let path = std::env::temp_dir().join(format!(
        "fava-accept-baseline-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let events: Events = Events::new(
        SqliteEventStore::<SystemClock>::create(path, Default::default())
            .expect("SQLite store opens"),
    );
    for event in corpus.iter().take(PREFILL) {
        events
            .accept([event.clone()], Source::Local)
            .into_iter()
            .next()
            .unwrap()
            .expect("prefill event is accepted");
    }

    let mut samples_us = Vec::with_capacity(MEASURED);
    for event in corpus.iter().skip(PREFILL) {
        let started = Instant::now();
        events
            .accept([event.clone()], Source::Local)
            .into_iter()
            .next()
            .unwrap()
            .expect("measured event is accepted");
        samples_us.push(started.elapsed().as_secs_f64() * 1_000_000.0);
    }
    samples_us.sort_by(|a, b| a.total_cmp(b));
    let a50 = percentile(&samples_us, 0.50);
    let s99 = percentile(&samples_us, 0.99);
    println!(
        "accept_baseline prefill={PREFILL} measured={MEASURED}: a50={a50:.3}us s99={s99:.3}us"
    );
    if a50 > 75.0 {
        let max_batch = (4_800.0 / a50).floor().max(1.0) as usize;
        println!("accept_baseline a50>75us: MAX_BATCH=floor(4800us/{a50:.3}us)={max_batch}");
    } else {
        println!("accept_baseline a50<=75us: MAX_BATCH remains 64");
    }
}

// ---------------------------------------------------------------------
// Harness sanity check: proves the relay fixture and subscription
// plumbing above actually deliver an event end to end. Not `#[ignore]`:
// this is a correctness test of the benchmark harness itself, run by the
// ordinary gates, not a performance measure.
// ---------------------------------------------------------------------

#[tokio::test]
async fn harness_delivers_one_matching_event_through_one_relay() {
    let bench = Bench::assemble(1);
    let epoch = Instant::now();
    let author = Keys::generate();
    let filter = Filter::new()
        .kind(Kind::TextNote)
        .author(author.public_key());
    let observed = bench.open_subscription(filter, epoch);
    tokio::time::sleep(Duration::from_millis(150)).await;

    let note = EventBuilder::new(Kind::TextNote, "sanity")
        .finalize(&author)
        .expect("note signs");
    let note = Arc::new(note);
    bench.send_event(&note, &[0]);

    let delivered = wait_for_quiescence(
        || observed.delivered.load(Ordering::Relaxed),
        1,
        Duration::from_millis(50),
        Duration::from_secs(5),
    )
    .await;
    assert!(delivered, "the harness must deliver a matching event");
    assert_eq!(observed.delivered.load(Ordering::Relaxed), 1);
    finish(bench, [observed]).await;
}
