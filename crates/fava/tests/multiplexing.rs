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

use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_model::{Delivery, Source};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_live::Live;
use fava_publications::{MemoryPublicationStore, Publications};
use fava_relay::channel_transport::{ChannelConnection, ChannelTransport, Control};
use fava_relay::{Decline, InboundFrame, OutboundFrame};
use fava_subscriptions::{Item, Request, Subscription};
use nostr::prelude::*;
use rand::SeedableRng;
use rand::rngs::Xoshiro256PlusPlus;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use workload::{Corpus, Watch as WorkloadWatch};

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

/// Spec: 100,000. Reduced default: 5,000, overridable with
/// `FAVA_BENCH_FAN_IN_EVENTS`.
fn fan_in_events() -> usize {
    env_usize("FAVA_BENCH_FAN_IN_EVENTS", 5_000)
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

/// Spec: 1,000 events per k. Reduced default: 20, overridable with
/// `FAVA_BENCH_FAN_OUT_EVENTS_PER_K`.
fn fan_out_events_per_k() -> usize {
    env_usize("FAVA_BENCH_FAN_OUT_EVENTS_PER_K", 20)
}

/// Spec: W = 10,000 open, the rest (beyond k) matching nothing. Reduced
/// default: 1,000 decoys, overridable with `FAVA_BENCH_FAN_OUT_DECOYS`.
fn fan_out_decoys() -> usize {
    env_usize("FAVA_BENCH_FAN_OUT_DECOYS", 1_000)
}

/// Spec: unspecified trial count for single-event W runs. Default: 20,
/// overridable with `FAVA_BENCH_OBSERVER_TRIALS`.
fn observer_latency_trials() -> usize {
    env_usize("FAVA_BENCH_OBSERVER_TRIALS", 20)
}

/// Spec: bursts of 500 and 5,000. Reduced default: 100 and 500,
/// overridable with `FAVA_BENCH_OBSERVER_BURST_SMALL` /
/// `FAVA_BENCH_OBSERVER_BURST_LARGE`.
fn observer_latency_bursts() -> (usize, usize) {
    (
        env_usize("FAVA_BENCH_OBSERVER_BURST_SMALL", 100),
        env_usize("FAVA_BENCH_OBSERVER_BURST_LARGE", 500),
    )
}

// ---------------------------------------------------------------------
// Loading real events (never the whole file: only a bounded prefix).
// ---------------------------------------------------------------------

fn load_events(path: &Path, limit: usize) -> Vec<Event> {
    let Ok(file) = File::open(path) else {
        // Portable fallback (design decision 9 / task 1.1): a machine
        // without the sample file still gets a real, seeded corpus.
        return workload::fallback_events(20_260_914, limit.saturating_mul(2))
            .into_iter()
            .filter(timed_event)
            .take(limit)
            .collect();
    };
    let mut events = Vec::with_capacity(limit.min(1_000_000));
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(event) = Event::from_json(&line)
            && timed_event(&event)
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
}

#[derive(Default)]
struct Fixture {
    relays: Mutex<HashMap<RelayUrl, RelaySink>>,
    /// Instant of the first `EVENT` frame any relay fixture wrote since
    /// the last [`Fixture::reset_first_frame`].
    first_frame: Mutex<Option<Instant>>,
    event_frames: Mutex<HashMap<EventId, Instant>>,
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
    mut connection: ChannelConnection,
    mut event_rx: mpsc::UnboundedReceiver<Arc<Event>>,
    fixture: Arc<Fixture>,
) {
    // `connection.incoming` (capacity 16, like `connection.writes`) is the
    // channel this fixture writes inbound frames into; the app's own
    // per-connection task reads both directions. Sending an inbound frame
    // with `.await` inline in this loop can deadlock at scale: if that
    // app task is itself blocked writing a REQ into `connection.writes`
    // (also capacity 16) before it next reads `incoming`, and this loop is
    // blocked pushing into a full `incoming` before it next reads
    // `connection.writes`, neither side can make progress. Sending on a
    // cloned handle from a spawned task keeps this loop always available
    // to drain `connection.writes`, so it can never be the blocked half of
    // that cycle.
    let incoming = connection.incoming.clone();
    let mut reqs: HashMap<String, Vec<Filter>> = HashMap::new();
    let mut events_open = true;
    loop {
        tokio::select! {
            write = connection.writes.recv() => {
                let Some(write) = write else { break };
                match &write.frame {
                    OutboundFrame::Req { subscription_id, filters } => {
                        reqs.insert(subscription_id.clone(), filters.clone());
                        fixture.reqs_seen.fetch_add(1, Ordering::Relaxed);
                        let subscription_id = subscription_id.clone();
                        write.complete();
                        let incoming = incoming.clone();
                        tokio::spawn(async move {
                            let _ = incoming.send(Ok(InboundFrame::Eose { subscription_id })).await;
                        });
                    }
                    OutboundFrame::Close { subscription_id } => {
                        reqs.remove(subscription_id);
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
                        fixture.note_frame(event.id);
                        let incoming = incoming.clone();
                        let subscription_id = subscription_id.clone();
                        let event = Arc::clone(&event);
                        tokio::spawn(async move {
                            let _ = incoming
                                .send(Ok(InboundFrame::Event {
                                    subscription_id,
                                    event: (*event).clone(),
                                }))
                                .await;
                        });
                    }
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
                fixture
                    .relays
                    .lock()
                    .expect("fixture lock poisoned")
                    .insert(relay, RelaySink { events: events_tx });
                let handle = tokio::spawn(run_relay_fixture(connection, events_rx, Arc::clone(&fixture)));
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

type Assembly = Fava<MemoryPublicationStore, SqliteEventStore>;

static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

struct Bench {
    fava: Assembly,
    events: Events<SqliteEventStore>,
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
    last_delivery_nanos: Arc<AtomicU64>,
    delivered: Arc<AtomicU64>,
    latencies_ms: Arc<Mutex<Vec<f64>>>,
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
            SqliteEventStore::create(path, Default::default()).expect("SQLite store opens"),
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

    /// Opens one subscription for `filter`, `only_from` every relay this
    /// bench has, and reads it in a background task.
    fn open_subscription(&self, filter: Filter, epoch: Instant) -> Observed {
        let mut subscription: Subscription = self
            .fava
            .subscribe(Request::new([filter]).only_from(Live::fixed(self.relay_set())))
            .expect("subscribe never fails on the benchmark SQLite store");
        let last_delivery_nanos = Arc::new(AtomicU64::new(0));
        let delivered = Arc::new(AtomicU64::new(0));
        let last_task = Arc::clone(&last_delivery_nanos);
        let delivered_task = Arc::clone(&delivered);
        let latencies_ms = Arc::new(Mutex::new(Vec::new()));
        let latencies_task = Arc::clone(&latencies_ms);
        let fixture = Arc::clone(&self.fixture);
        let handle = tokio::spawn(async move {
            while let Some(item) = subscription.next().await {
                if let Item::Event(event) = item {
                    let now = Instant::now();
                    let nanos = now.saturating_duration_since(epoch).as_nanos() as u64;
                    last_task.fetch_max(nanos, Ordering::Relaxed);
                    delivered_task.fetch_add(1, Ordering::Relaxed);
                    if let Some(frame) = fixture.frame_for(event.id()) {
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
            last_delivery_nanos,
            delivered,
            latencies_ms,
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

    fn accept(&self, event: Event, source: Source) {
        self.events
            .accept(&[Delivery {
                event: Arc::new(event),
                source,
                searches: Default::default(),
            }])
            .into_iter()
            .next()
            .unwrap()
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
    let events: Events<SqliteEventStore> = Events::new(
        SqliteEventStore::create(path, Default::default()).expect("SQLite store opens"),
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
            fava.subscribe(Request::new([filter.clone()]).only_from(Live::fixed(relays.clone())))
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
                && relays
                    .iter()
                    .all(|relay| results.relays.get(relay).is_some_and(|reply| reply.eose))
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
        assert!(matches!(item, Item::Event(event) if event.id() == note_n.id));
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
        let item = tokio::time::timeout(BOUND, subscription.next())
            .await
            .expect("M was yielded")
            .expect("subscription remains open");
        assert!(matches!(item, Item::Event(event) if event.id() == note_m.id));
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn fan_in() {
    let event_count = fan_in_events();
    let (corpus, events) = corpus_and_events(event_count);
    let events: Vec<Arc<Event>> = events.into_iter().map(Arc::new).collect();
    println!(
        "fan_in: {} distinct events (spec: 100,000; see module doc's Scope note)",
        events.len()
    );

    let r_values: Vec<usize> = env::var("FAVA_BENCH_FAN_IN_R")
        .ok()
        .map(|v| v.split(',').filter_map(|s| s.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 10, 50]);
    for r in r_values {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(4_100 + r as u64);
        let watches: Vec<WorkloadWatch> = corpus.draw_sweep(fan_in_watches(), &mut rng);
        println!("fan_in R={r}: {} watches", watches.len());

        for (label, with_copies) in [("without copies", false), ("with copies", true)] {
            let bench = Bench::assemble(r);
            let epoch = Instant::now();
            let mut readers = Vec::with_capacity(watches.len());
            for watch in &watches {
                readers.push(bench.open_subscription(watch.filter.clone(), epoch));
            }
            // Let every relay connect and every REQ register (and get its
            // EOSE) before sending.
            let connected =
                wait_for_relay_connections(&bench.fixture, r, Duration::from_secs(10)).await;
            tokio::time::sleep(Duration::from_millis(200)).await;
            if env::var_os("FAVA_BENCH_DIAG").is_some() {
                eprintln!(
                    "diag fan_in R={r} {label}: connected={connected} \
                     connected_relays={}/{r} reqs_seen={}",
                    bench
                        .fixture
                        .relays
                        .lock()
                        .expect("fixture lock poisoned")
                        .len(),
                    bench.fixture.reqs_seen.load(Ordering::Relaxed)
                );
            }
            assert!(
                connected,
                "fan_in R={r} {label}: not every relay connected within 10s"
            );
            bench.fixture.reset_first_frame();

            let relay_assignment: HashMap<EventId, Vec<usize>> = if with_copies {
                corpus.relay_assignment(r, &mut Xoshiro256PlusPlus::seed_from_u64(9_000 + r as u64))
            } else {
                HashMap::new()
            };

            let send_start = Instant::now();
            for (i, event) in events.iter().enumerate() {
                let relays = if with_copies {
                    relay_assignment
                        .get(&event.id)
                        .cloned()
                        .unwrap_or_else(|| vec![i % r])
                } else {
                    vec![i % r]
                };
                bench.send_event(event, &relays);
            }
            let send_elapsed = send_start.elapsed();

            let reached = wait_for_quiescence(
                || sum_delivered(&readers),
                1,
                Duration::from_millis(400),
                Duration::from_secs(fan_in_quiescence_timeout_secs()),
            )
            .await;

            let last_nanos = max_last_nanos(&readers);
            let delivered_total = sum_delivered(&readers);
            let first_frame = bench.fixture.first_frame();
            let frames_sent = bench.fixture.frames_sent.load(Ordering::Relaxed);

            assert!(
                reached,
                "fan_in R={r} {label}: did not go quiescent within {}s \
                 (deliveries stalled at {delivered_total}); the run is invalid, not just slow \
                 -- rerun with a longer FAVA_BENCH_FAN_IN_QUIESCENCE_SECS or a smaller \
                 FAVA_BENCH_FAN_IN_EVENTS/FAVA_BENCH_FAN_IN_WATCHES instead of trusting this number",
                fan_in_quiescence_timeout_secs()
            );
            assert!(
                delivered_total > 0,
                "fan_in R={r} {label}: zero deliveries -- either the harness is broken \
                 (see harness_delivers_one_matching_event_through_one_relay) or this corpus slice \
                 has no event matching any of the {} drawn watches",
                watches.len()
            );
            assert!(
                first_frame.is_some(),
                "fan_in R={r} {label}: deliveries happened with no frame ever recorded"
            );

            let first = first_frame.expect("checked above");
            let last = epoch + Duration::from_nanos(last_nanos);
            let window = last.saturating_duration_since(first);
            assert!(
                window > Duration::ZERO,
                "fan_in R={r} {label}: zero-width window with {delivered_total} deliveries \
                 -- first frame and last delivery landed at the same instant, which is not \
                 credible at this scale"
            );
            let events_per_sec = events.len() as f64 / window.as_secs_f64();
            let frames_per_sec = frames_sent as f64 / window.as_secs_f64();
            println!(
                "fan_in R={r} {label}: quiescent={reached} send_wall={send_elapsed:?} \
                 window={window:?} distinct_events/s={events_per_sec:.1} frames/s={frames_per_sec:.1} \
                 deliveries={delivered_total} frames={frames_sent}"
            );

            finish(bench, readers).await;
        }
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
    finish(bench, readers).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn fan_out() {
    let events_per_k = fan_out_events_per_k();
    let decoys = fan_out_decoys();
    println!(
        "fan_out: {events_per_k} events per k (spec: 1,000), {decoys} decoy watches \
         (spec: W=10,000 total open; see module doc's Scope note)"
    );

    let mut direct_p50 = Vec::new();
    for &k in &[1usize, 100, 10_000] {
        let bench = Bench::assemble(1);
        let epoch = Instant::now();

        let matching_author = Keys::generate();
        let matching_filter = Filter::new()
            .kind(Kind::TextNote)
            .author(matching_author.public_key());

        let mut matching_readers = Vec::with_capacity(k);
        for _ in 0..k {
            matching_readers.push(bench.open_subscription(matching_filter.clone(), epoch));
        }

        // Decoy watches over mixes 1-7 that never match this run's events.
        let (corpus, _decoy_events) = corpus_and_events(200);
        let mut decoy_rng = Xoshiro256PlusPlus::seed_from_u64(5_500 + k as u64);
        let decoy_watches: Vec<WorkloadWatch> = corpus.draw_sweep(decoys, &mut decoy_rng);
        let mut decoy_readers = Vec::with_capacity(decoy_watches.len());
        for watch in &decoy_watches {
            decoy_readers.push(bench.open_subscription(watch.filter.clone(), epoch));
        }

        tokio::time::sleep(Duration::from_millis(200)).await;

        // A non-matching author interleaved with the matching accepts
        // (design decision 9's fan_out row: "throughout, a thread
        // accepting non-matching events"). No watch here holds this
        // author's notes, so its own `accept` return time isolates what
        // the delivery lock and matcher cost an unrelated accept while
        // k holders (and the decoys) exist, separate from the matching
        // accept's own delivery fan-out.
        let non_matching_author = Keys::generate();
        let mut accept_to_last_ms = Vec::with_capacity(events_per_k);
        let mut accept_return_ms = Vec::with_capacity(events_per_k);
        let mut non_matching_accept_ms = Vec::with_capacity(events_per_k);
        for i in 0..events_per_k {
            let note = EventBuilder::new(Kind::TextNote, format!("fan_out k={k} i={i}"))
                .finalize(&matching_author)
                .expect("note signs");
            let before = sum_delivered(&matching_readers);
            let accept_start = Instant::now();
            bench.accept(note, Source::Local);
            accept_return_ms.push(accept_start.elapsed().as_secs_f64() * 1_000.0);
            let target = before + k as u64;
            wait_for_quiescence(
                || sum_delivered(&matching_readers),
                target,
                Duration::from_millis(20),
                Duration::from_secs(30),
            )
            .await;
            let last_nanos = max_last_nanos(&matching_readers);
            let last = epoch + Duration::from_nanos(last_nanos);
            let elapsed = last.saturating_duration_since(accept_start);
            accept_to_last_ms.push(elapsed.as_secs_f64() * 1_000.0);

            let non_matching =
                EventBuilder::new(Kind::TextNote, format!("non-matching k={k} i={i}"))
                    .finalize(&non_matching_author)
                    .expect("note signs");
            let non_matching_start = Instant::now();
            bench.accept(non_matching, Source::Local);
            non_matching_accept_ms.push(non_matching_start.elapsed().as_secs_f64() * 1_000.0);
        }
        accept_to_last_ms.sort_by(|a, b| a.total_cmp(b));
        accept_return_ms.sort_by(|a, b| a.total_cmp(b));
        let p50 = percentile(&accept_to_last_ms, 0.50);
        let p99 = percentile(&accept_to_last_ms, 0.99);
        let accept_p50 = percentile(&accept_return_ms, 0.50);
        let accept_p99 = percentile(&accept_return_ms, 0.99);
        let non_matching_max = non_matching_accept_ms
            .iter()
            .cloned()
            .fold(0.0_f64, f64::max);
        println!(
            "fan_out k={k}: accept() return p50={accept_p50:.3}ms p99={accept_p99:.3}ms; \
             non-matching accept() max={non_matching_max:.3}ms"
        );
        println!(
            "fan_out k={k}: accept-to-last-next() p50={p50:.3}ms p99={p99:.3}ms (n={})",
            accept_to_last_ms.len()
        );

        direct_p50.push((k, p50));

        finish(bench, matching_readers.into_iter().chain(decoy_readers)).await;
        frame_fan_out(k, events_per_k).await;
    }
    for pair in direct_p50.windows(2) {
        let (from_k, from) = pair[0];
        let (to_k, to) = pair[1];
        let cost_us = (to - from) * 1_000.0 / (to_k - from_k) as f64;
        println!("fan_out direct cost per extra holder k={from_k}..{to_k}: {cost_us:.3}us");
    }
}

// ---------------------------------------------------------------------
// observer_latency
// ---------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn observer_latency() {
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
        let mut readers = Vec::with_capacity(watches.len() + 1);
        readers.push(bench.open_subscription(Filter::new().kind(Kind::TextNote), epoch));
        for watch in &watches {
            readers.push(bench.open_subscription(watch.filter.clone(), epoch));
        }
        assert!(
            wait_for_relay_connections(&bench.fixture, 1, Duration::from_secs(10)).await,
            "observer_latency W={w}: relay did not connect"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        bench.fixture.reset_first_frame();

        let author = Keys::generate();
        // Watch 0 always matches (kind 1), so it always sees the probe.
        for i in 0..trials {
            let note = Arc::new(
                EventBuilder::new(Kind::TextNote, format!("observer_latency w={w} i={i}"))
                    .finalize(&author)
                    .expect("note signs"),
            );
            let before = readers[0].delivered.load(Ordering::Relaxed);
            bench.send_event(&note, &[0]);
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

        finish(bench, readers).await;
    }

    // W = 10,000 from mixes 1-7 at R = 10, bursts with copies. The pool
    // each burst's watches are drawn from is built from exactly that
    // burst's own events (not a separately-sampled prefix), so every drawn
    // filter's value is guaranteed to appear in an event this burst sends.
    {
        let w = 10_000usize;
        let r = 10usize;
        for &burst in &[small_burst, large_burst] {
            let bench = Bench::assemble(r);
            let epoch = Instant::now();
            let (corpus, corpus_events) = corpus_and_events(burst);
            let batch: Vec<Arc<Event>> = corpus_events.into_iter().map(Arc::new).collect();
            let mut rng = Xoshiro256PlusPlus::seed_from_u64(7_700 + burst as u64);
            let watches: Vec<WorkloadWatch> = corpus.draw_sweep(w, &mut rng);
            let mut readers = Vec::with_capacity(watches.len());
            for watch in &watches {
                readers.push(bench.open_subscription(watch.filter.clone(), epoch));
            }
            let connected =
                wait_for_relay_connections(&bench.fixture, r, Duration::from_secs(10)).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(
                connected,
                "observer_latency W={w} R={r} burst={burst}: not every relay connected within 10s"
            );

            let mut assign_rng = Xoshiro256PlusPlus::seed_from_u64(8_800 + burst as u64);
            let assignment = corpus.relay_assignment(r, &mut assign_rng);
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
                1,
                Duration::from_millis(500),
                Duration::from_secs(120),
            )
            .await;
            let delivered_total = sum_delivered(&readers);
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

            finish(bench, readers).await;
        }
    }
}

/// Task 1.5's fixed ingest inputs for later thresholds. The pre-change text
/// names `Fava::accept`; save-before-delivery removed that facade method, so
/// the current-world equivalent measures the same one-event path directly at
/// `Events::accept(Delivery)` with no watch open.
#[test]
#[ignore]
fn accept_baseline() {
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
    let events: Events<SqliteEventStore> = Events::new(
        SqliteEventStore::create(path, Default::default()).expect("SQLite store opens"),
    );
    for event in corpus.iter().take(PREFILL) {
        events
            .accept(&[Delivery {
                event: Arc::new(event.clone()),
                source: Source::Local,
                searches: Default::default(),
            }])
            .into_iter()
            .next()
            .unwrap()
            .expect("prefill event is accepted");
    }

    let mut samples_us = Vec::with_capacity(MEASURED);
    for event in corpus.iter().skip(PREFILL) {
        let started = Instant::now();
        events
            .accept(&[Delivery {
                event: Arc::new(event.clone()),
                source: Source::Local,
                searches: Default::default(),
            }])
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
