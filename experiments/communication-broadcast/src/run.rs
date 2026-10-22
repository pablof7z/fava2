//! One assembled event system under the communication baseline being
//! evaluated: a single bounded Tokio broadcast of ordinary event-bearing
//! changes, one fava-events input worker that owns the indexed matcher and the
//! per-read selected state, many readers sharing those selections, and an
//! independent cache worker that reads the same broadcast and is free to
//! be slower than everyone else.
//!
//! What this harness is faithful about, and what it leaves out, is listed
//! in `README.md` under "What the numbers cover".

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fava_event_model::{EventRecord, Source, SystemClock, VerifiedEvent};
use fava_event_store::EventStore;
use fava_event_store_sqlite::SqliteEventStore;
use fava_live::Value;
use imbl::OrdMap;
use nostr::prelude::*;
use rand::rngs::Xoshiro256PlusPlus;
use rand::{Rng, RngExt, SeedableRng};
use tokio::sync::broadcast;

use crate::matcher::Matcher;
use crate::metrics::{Histogram, resident_bytes, rusage};
use crate::workload::{self, MixKind};

/// Relays the load arrives from.
const RELAYS: usize = 8;
/// The kind the completion probe publishes and reads, replaceable like a
/// real relay list.
const RELAY_LIST_KIND: u16 = 10_002;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cache {
    /// No cache worker attached: the broadcast has one reader.
    Off,
    /// An independent SQLite cache worker, batching, on its own thread.
    Sqlite,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mix {
    /// Reads drawn from the seven realistic filter mixes.
    Sweep,
    /// Every read carries the same filter, and that filter matches a
    /// large share of the load: one matcher entry, maximum fan-out.
    Shared,
}

#[derive(Clone)]
pub struct Phase {
    pub name: String,
    /// Ordinary changes per second the writers offer. 0 means "as fast as
    /// the broadcast accepts them".
    pub rate: u64,
    pub seconds: f64,
}

#[derive(Clone)]
pub struct Config {
    pub label: String,
    pub reads: usize,
    pub capacity: usize,
    pub mix: Mix,
    pub cache: Cache,
    pub cache_batch: usize,
    /// Extra time the cache spends on each saved batch, for a cache whose
    /// backend is slower than local SQLite.
    pub cache_extra_micros: u64,
    pub phases: Vec<Phase>,
    /// Facts per thousand that are not a fresh event.
    pub relay_known_per_mille: u64,
    pub intended_per_mille: u64,
    pub withdrawn_per_mille: u64,
    /// Share of reads restricted to a subset of relays, so selection has
    /// to check scope and intended targets, not only the filter.
    pub restricted_share: f64,
    pub probes: usize,
    pub probe_phase: usize,
    pub reader_threads: usize,
    pub seed: u64,
}

/// One ordinary change on the broadcast: a shared full event plus the fact
/// that changed, never serialized bytes per receiver and never an id that
/// assumes the receiver already remembers the event.
#[derive(Clone)]
struct Ordinary {
    seq: u64,
    sent: Instant,
    fact: Fact,
}

#[derive(Clone)]
enum Fact {
    /// Admitted local input, or an EVENT from a relay.
    Event { event: Arc<Event>, source: Source },
    /// A relay is now known to hold an event already delivered: a
    /// duplicate EVENT, or a successful OK.
    RelayKnown { event: Arc<Event>, relay: RelayUrl },
    /// fava-publications' intended destinations for an event it holds.
    IntendedTargets {
        event: Arc<Event>,
        relays: Arc<BTreeSet<RelayUrl>>,
    },
    /// Local withdrawal: one source's contribution goes away.
    Withdrawn { event: Arc<Event>, source: Source },
}

impl Fact {
    fn event(&self) -> &Arc<Event> {
        match self {
            Self::Event { event, .. }
            | Self::RelayKnown { event, .. }
            | Self::IntendedTargets { event, .. }
            | Self::Withdrawn { event, .. } => event,
        }
    }
}

/// What one read holds: the current selection, the changes not yet taken,
/// and the collapsing wake its reader waits on.
struct Read {
    id: u64,
    /// Mirrors `ResolvedScope::admitted_relays()`: `None` admits every
    /// source, `Some` admits only those relays.
    admitted: Option<BTreeSet<RelayUrl>>,
    state: Mutex<Selected>,
    signal: Value<u64>,
}

#[derive(Default)]
struct Selected {
    current: OrdMap<EventId, Held>,
    pending: BTreeMap<EventId, Change>,
    total: u64,
    peak_pending: usize,
}

#[derive(Clone)]
struct Held {
    event: Arc<Event>,
    sources: Arc<BTreeSet<Source>>,
    #[allow(dead_code)]
    seq: u64,
    sent: Instant,
}

/// Two held entries are the same selection when the event and its known
/// sources are the same; when they were enqueued is measurement, not
/// selected state. Without this, a change that alters nothing a read can
/// see would still be reported to it.
impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        self.event.id == other.event.id && self.sources == other.sources
    }
}

#[derive(Clone)]
enum Change {
    Added(Held),
    /// Carried for the same reason the product's change carries it: the
    /// reader is told which event left its selection.
    Removed(#[allow(dead_code)] EventId),
}

impl Read {
    /// The product's own offer: collapse a repeat, cancel a pending
    /// removal, bump the total and wake once.
    fn offer_added(&self, held: Held) {
        let notification = {
            let mut state = self.state.lock().expect("read state poisoned");
            let id = held.event.id;
            if state.current.get(&id) == Some(&held) {
                return;
            }
            state.current.insert(id, held.clone());
            if matches!(state.pending.get(&id), Some(Change::Removed(_))) {
                state.pending.remove(&id);
            } else {
                state.pending.insert(id, Change::Added(held));
            }
            state.peak_pending = state.peak_pending.max(state.pending.len());
            state.total += 1;
            self.signal.replace(state.total).ok()
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }

    fn offer_removed(&self, id: EventId) {
        let notification = {
            let mut state = self.state.lock().expect("read state poisoned");
            if state.current.remove(&id).is_none() {
                return;
            }
            if matches!(state.pending.get(&id), Some(Change::Added(_))) {
                state.pending.remove(&id);
            } else {
                state.pending.insert(id, Change::Removed(id));
            }
            state.peak_pending = state.peak_pending.max(state.pending.len());
            state.total += 1;
            self.signal.replace(state.total).ok()
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }
}

/// The input worker's own support state for combined selection. One
/// owner, in the worker, never a second event database: it holds only what
/// selection needs about events it has already admitted.
struct Support {
    known: HashMap<EventId, Known>,
    versions: HashMap<(PublicKey, Kind, String), (Timestamp, EventId)>,
}

struct Known {
    event: Arc<Event>,
    sources: BTreeSet<Source>,
    intended: BTreeSet<RelayUrl>,
}

fn version_key(event: &Event) -> Option<(PublicKey, Kind, String)> {
    let replaceable = event.kind.is_replaceable();
    let addressable = event.kind.is_addressable();
    if !replaceable && !addressable {
        return None;
    }
    let identifier = if addressable {
        event
            .tags
            .iter()
            .find_map(|tag| {
                let slice = tag.as_slice();
                (slice.len() >= 2 && slice[0] == "d").then(|| slice[1].clone())
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    Some((event.pubkey, event.kind, identifier))
}

fn newer(left: (Timestamp, EventId), right: (Timestamp, EventId)) -> bool {
    left.0 > right.0 || (left.0 == right.0 && left.1 < right.1)
}

/// Whether a restricted read qualifies: an actual relay source it
/// admits, or an intended destination it admits.
///
/// A restricted read's admission set holds relays only. `fava-
/// subscriptions` builds it as `admitted_relays().map(Source::Relay)`
/// (`crates/fava-subscriptions/src/lib.rs:515`), and `docs/specs/
/// scope.md` says read admission covers on-relay attribution and
/// retained intent. So a local source on its own does not qualify a
/// restricted read: local events reach one only through retained intent
/// naming a relay it admits. Intended targets qualify the read; they
/// never make the event attributed to that relay.
fn qualifies(read: &Read, known: &Known) -> bool {
    let Some(admitted) = read.admitted.as_ref() else {
        return true;
    };
    known.sources.iter().any(|source| match source {
        Source::Local => false,
        Source::Relay(url) => admitted.contains(url),
    }) || known.intended.iter().any(|url| admitted.contains(url))
}

struct WorkerReport {
    cpu_seconds: f64,
    processed: u64,
    lost: u64,
    lag_events: u64,
    service: Histogram,
    enqueue_to_matched: Histogram,
    backlog: Histogram,
    matched: Histogram,
    delivered: Histogram,
    events_retained: u64,
    current_entries: u64,
    peak_pending: u64,
}

/// Counted in four separate units, because they are four different
/// things and were conflated in the first report: ordinary messages the
/// cache received, events it tried to store, distinct event ids among
/// them, and messages the broadcast overwrote before it read them.
struct CacheReport {
    cpu_seconds: f64,
    received: u64,
    event_save_attempts: u64,
    distinct_events: u64,
    /// Attribution-only and withdrawal facts the cache received and did
    /// not act on. This harness's cache stores events only; it does not
    /// apply every ordinary fact a real cache would have to.
    not_offered_to_backend: u64,
    lost: u64,
    batches: u64,
    backlog: Histogram,
    save: Histogram,
    enqueue_to_saved: Histogram,
}

struct ReaderReport {
    delivered: u64,
    removals: u64,
    wakes: u64,
    delay: Histogram,
    batch: Histogram,
}

/// The two outcomes are kept apart: a router that finds no list at all
/// and one that finds an older list are different consequences, and
/// summing them hides which happened. Each window histogram counts only
/// its own outcome, and `censored` counts the probes that hit the
/// two-second ceiling, where the percentile is a floor, not a value.
struct ProbeReport {
    probes: u64,
    missing_current_list: u64,
    stale_list: u64,
    missing_window: Histogram,
    stale_window: Histogram,
    censored: u64,
}

#[allow(clippy::too_many_lines)]
pub fn run(config: &Config) -> serde_json::Value {
    // Setup, outside every measurement below.
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(config.seed);
    let offered: u64 = config
        .phases
        .iter()
        .map(|phase| {
            if phase.rate == 0 {
                400_000
            } else {
                (phase.rate as f64 * phase.seconds).ceil() as u64
            }
        })
        .sum();
    let events = (offered as usize).clamp(4_096, 120_000);
    let (events, corpus) = workload::fallback(config.seed, events);
    let events: Vec<Arc<Event>> = events.into_iter().map(Arc::new).collect();
    let event_bytes = events
        .iter()
        .take(2_000)
        .map(|event| event.as_json().len() as u64)
        .sum::<u64>()
        / events.len().min(2_000) as u64;

    let relays: Vec<RelayUrl> = (0..RELAYS)
        .map(|index| RelayUrl::parse(&format!("wss://relay{index}.example")).expect("relay url"))
        .collect();
    let admitted: BTreeSet<RelayUrl> = relays.iter().take(2).cloned().collect();

    let filters = match config.mix {
        Mix::Sweep => corpus.draw_sweep(config.reads, &mut rng),
        Mix::Shared => {
            let one = corpus.build_mix(MixKind::LiveKinds, 1, &mut rng).remove(0);
            (0..config.reads).map(|_| one.clone()).collect()
        }
    };

    let probe_keys = deterministic_keys(&mut rng);
    let probe_events: Vec<Arc<Event>> = (0..config.probes)
        .map(|index| {
            Arc::new(
                EventBuilder::new(Kind::Custom(RELAY_LIST_KIND), "")
                    .tags(
                        relays
                            .iter()
                            .map(|relay| Tag::parse(["r", &relay.to_string()]).expect("r tag")),
                    )
                    .custom_created_at(Timestamp::from_secs(1_800_000_000 + index as u64))
                    .finalize(&probe_keys)
                    .expect("probe event"),
            )
        })
        .collect();

    let mut matcher = Matcher::default();
    let mut reads = Vec::with_capacity(config.reads + 1);
    for (index, watch) in filters.iter().enumerate() {
        let restricted = (index as f64) < config.reads as f64 * config.restricted_share;
        let read = Arc::new(Read {
            id: index as u64,
            admitted: restricted.then(|| admitted.clone()),
            state: Mutex::new(Selected::default()),
            signal: Value::new(0),
        });
        matcher.register(read.id, std::slice::from_ref(&watch.filter));
        reads.push(read);
    }
    // The completion probe's own read: a router asking for one author's
    // relay list, unrestricted.
    let probe_read = Arc::new(Read {
        id: config.reads as u64,
        admitted: None,
        state: Mutex::new(Selected::default()),
        signal: Value::new(0),
    });
    matcher.register(
        probe_read.id,
        &[Filter::new()
            .author(probe_keys.public_key())
            .kind(Kind::Custom(RELAY_LIST_KIND))],
    );
    reads.push(Arc::clone(&probe_read));

    let store = match config.cache {
        Cache::Off => None,
        Cache::Sqlite => {
            let path = std::env::temp_dir().join(format!(
                "commbench-{}-{}.db",
                std::process::id(),
                config.label.replace(['/', ' '], "-")
            ));
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension("db-wal"));
            Some(
                SqliteEventStore::<SystemClock>::create(&path, SystemClock)
                    .expect("event cache opens"),
            )
        }
    };

    let (sender, worker_rx) = broadcast::channel::<Ordinary>(config.capacity);
    let cache_rx = store.as_ref().map(|_| sender.subscribe());

    // The completion report the probe's router reads: Relay exposes it on
    // a state output of its own, after the relay-list EVENT is enqueued.
    let completion: Value<(u64, u64)> = Value::new((0, 0));

    let phase_now = Arc::new(AtomicU64::new(0));
    let sent_total = Arc::new(AtomicU64::new(0));

    let setup_rss = resident_bytes();
    let load_before = crate::metrics::load_average();
    let before = rusage();
    let started = Instant::now();

    // The fava-events input worker: its own thread, so the processor time and
    // the backlog measured here are the matching and selection path, not
    // the reader scheduler.
    let worker_reads: Vec<Arc<Read>> = reads.clone();
    let worker = std::thread::Builder::new()
        .name("events-worker".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("worker runtime");
            runtime.block_on(events_worker(worker_rx, matcher, worker_reads))
        })
        .expect("worker thread");

    // The independent cache worker: a second reader of the same
    // broadcast, deliberately free to fall behind.
    let cache_thread = cache_rx.map(|receiver| {
        let store = store.clone().expect("cache store");
        let batch = config.cache_batch;
        let extra = config.cache_extra_micros;
        std::thread::Builder::new()
            .name("cache-worker".into())
            .spawn(move || cache_worker(receiver, store, batch, extra))
            .expect("cache thread")
    });

    // Readers and the probe router.
    let reader_runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(config.reader_threads)
        .enable_time()
        .build()
        .expect("reader runtime");
    let reader_handles: Vec<_> = reads
        .iter()
        .map(|read| {
            let read = Arc::clone(read);
            reader_runtime.spawn(reader(read))
        })
        .collect();
    let probe_handle = {
        let completion = completion.live();
        let read = Arc::clone(&probe_read);
        reader_runtime.spawn(probe_router(completion, read))
    };

    // The writers: relay input, local input, and publication facts.
    let producer = {
        let sender = sender.clone();
        let events = events.clone();
        let relays = relays.clone();
        let phases = config.phases.clone();
        let config = config.clone();
        let phase_now = Arc::clone(&phase_now);
        let sent_total = Arc::clone(&sent_total);
        std::thread::Builder::new()
            .name("writers".into())
            .spawn(move || {
                produce(
                    &sender,
                    &events,
                    &relays,
                    &config,
                    &phases,
                    &phase_now,
                    &sent_total,
                )
            })
            .expect("writer thread")
    };

    // The probe writer: enqueues a relay-list EVENT and only then reports
    // completion, during the phase the configuration names.
    let probe_writer = {
        let sender = sender.clone();
        let completion = completion.clone();
        let probe_events = probe_events.clone();
        let phase_now = Arc::clone(&phase_now);
        let target = config.probe_phase as u64;
        let sent_total = Arc::clone(&sent_total);
        std::thread::Builder::new()
            .name("probe-writer".into())
            .spawn(move || {
                while phase_now.load(Ordering::Relaxed) < target {
                    std::thread::sleep(Duration::from_millis(1));
                }
                for event in probe_events {
                    let seq = sent_total.fetch_add(1, Ordering::Relaxed);
                    let created = event.created_at.as_secs();
                    let _ = sender.send(Ordinary {
                        seq,
                        sent: Instant::now(),
                        fact: Fact::Event {
                            event,
                            source: Source::Relay(
                                RelayUrl::parse("wss://relay0.example").expect("relay url"),
                            ),
                        },
                    });
                    // Sending is not processing: the completion report
                    // follows the enqueue immediately, exactly as EOSE
                    // would follow an enqueued relay-list EVENT.
                    let _ = completion.set((created, created));
                    // Far enough apart that the router can observe each
                    // one: the completion output collapses intermediate
                    // answers, as every live value does.
                    std::thread::sleep(Duration::from_millis(15));
                }
            })
            .expect("probe writer")
    };

    let phase_results = producer.join().expect("writers finished");
    probe_writer.join().expect("probe writer finished");

    // Let the path drain before anything is torn down.
    std::thread::sleep(Duration::from_millis(500));
    let peak_rss = resident_bytes();
    drop(sender);
    let worker_report = worker.join().expect("worker finished");
    let cache_report = cache_thread.map(|thread| thread.join().expect("cache finished"));
    // Closing each read's wake ends its reader, which drains once more
    // before it reports; the probe router ends with the completion
    // output. Both are awaited, so no measurement is thrown away.
    for read in &reads {
        read.signal.close();
    }
    completion.close();
    let (reader_reports, probe_report) = reader_runtime.block_on(async move {
        let mut reports = Vec::with_capacity(reader_handles.len());
        for handle in reader_handles {
            reports.push(handle.await.expect("reader finished"));
        }
        (reports, probe_handle.await.expect("probe finished"))
    });
    reader_runtime.shutdown_timeout(Duration::from_secs(5));
    let elapsed = started.elapsed();
    let after = rusage();

    let mut delay = Histogram::new();
    let mut batch = Histogram::new();
    let mut delivered = 0;
    let mut removals = 0;
    let mut wakes = 0;
    for report in &reader_reports {
        delay.merge(&report.delay);
        batch.merge(&report.batch);
        delivered += report.delivered;
        removals += report.removals;
        wakes += report.wakes;
    }
    let probe = probe_report;

    serde_json::json!({
        "label": config.label,
        "settings": {
            "reads": config.reads,
            "mix": match config.mix { Mix::Sweep => "sweep", Mix::Shared => "shared" },
            "broadcast_capacity": config.capacity,
            "cache": match config.cache { Cache::Off => "off", Cache::Sqlite => "sqlite" },
            "cache_batch": config.cache_batch,
            "restricted_share": config.restricted_share,
            "reader_threads": config.reader_threads,
            "corpus_events": events.len(),
            "mean_event_bytes": event_bytes,
            "seed": config.seed,
            "scope_rule": "restricted reads admit relay sources in the \
                admitted set and retained intent naming one; a local \
                source alone does not qualify",
        },
        "phases": phase_results,
        "offered_total": sent_total.load(Ordering::Relaxed),
        "wall_seconds": (elapsed.as_secs_f64() * 1000.0).round() / 1000.0,
        "worker": {
            "cpu_seconds": (worker_report.cpu_seconds * 1000.0).round() / 1000.0,
            "processed": worker_report.processed,
            "lost_messages": worker_report.lost,
            "lag_events": worker_report.lag_events,
            "service_us": worker_report.service.summary(),
            "enqueue_to_matched_us": worker_report.enqueue_to_matched.summary(),
            "backlog_after_recv": worker_report.backlog.summary(),
            "matched_reads_per_change": worker_report.matched.summary(),
            "delivered_reads_per_change": worker_report.delivered.summary(),
            "events_retained": worker_report.events_retained,
            "current_entries_across_reads": worker_report.current_entries,
            "peak_pending_one_read": worker_report.peak_pending,
        },
        "cache": cache_report.as_ref().map(|report| serde_json::json!({
            "cpu_seconds": (report.cpu_seconds * 1000.0).round() / 1000.0,
            "ordinary_messages_received": report.received,
            "event_save_attempts": report.event_save_attempts,
            "distinct_events_offered": report.distinct_events,
            "facts_received_and_not_applied": report.not_offered_to_backend,
            "skipped_broadcast_messages": report.lost,
            "batches": report.batches,
            "backlog_after_recv": report.backlog.summary(),
            "save_batch_us": report.save.summary(),
            "enqueue_to_saved_us": report.enqueue_to_saved.summary(),
        })),
        "readers": {
            "count": reader_reports.len(),
            "delivered": delivered,
            "removals": removals,
            "wakes": wakes,
            "enqueue_to_reader_us": delay.summary(),
            "changes_per_wake": batch.summary(),
        },
        "completion_probe": {
            "probes_offered": config.probes,
            "probes_observed": probe.probes,
            "observed_current_list": probe.probes
                - probe.missing_current_list
                - probe.stale_list,
            "missing_current_list": probe.missing_current_list,
            "stale_list": probe.stale_list,
            "missing_window_us": probe.missing_window.summary(),
            "stale_window_us": probe.stale_window.summary(),
            "censored_at_two_seconds": probe.censored,
        },
        "resources": {
            "user_seconds": ((after.user - before.user) * 1000.0).round() / 1000.0,
            "system_seconds": ((after.system - before.system) * 1000.0).round() / 1000.0,
            "rss_after_setup_bytes": setup_rss,
            "rss_peak_bytes": peak_rss,
            "max_rss_bytes": after.max_rss_bytes,
            "host_load_before": load_before,
            "host_load_after": crate::metrics::load_average(),
        },
    })
}

fn deterministic_keys(rng: &mut Xoshiro256PlusPlus) -> Keys {
    loop {
        let mut bytes = [0u8; 32];
        rng.fill_bytes(&mut bytes);
        if let Ok(secret) = SecretKey::from_slice(&bytes) {
            return Keys::new(secret);
        }
    }
}

/// Waits until `deadline` without burning a core for the whole wait.
fn pace(deadline: Instant) {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        if left > Duration::from_micros(150) {
            std::thread::sleep(left - Duration::from_micros(100));
        } else {
            std::hint::spin_loop();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn produce(
    sender: &broadcast::Sender<Ordinary>,
    events: &[Arc<Event>],
    relays: &[RelayUrl],
    config: &Config,
    phases: &[Phase],
    phase_now: &AtomicU64,
    sent_total: &AtomicU64,
) -> Vec<serde_json::Value> {
    let mut results = Vec::new();
    let mut next_event = 0usize;
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(config.seed ^ 0xfeed);
    for (index, phase) in phases.iter().enumerate() {
        phase_now.store(index as u64, Ordering::Relaxed);
        let phase_start = Instant::now();
        let deadline = phase_start + Duration::from_secs_f64(phase.seconds);
        let mut sent = 0u64;
        if phase.rate == 0 {
            while Instant::now() < deadline {
                sent += send_tick(
                    sender,
                    events,
                    relays,
                    config,
                    &mut rng,
                    &mut next_event,
                    sent_total,
                    64,
                );
            }
        } else {
            // One millisecond ticks: a relay's arrivals are bursty at this
            // scale anyway, and sleeping finer than this is not reliable.
            let per_tick = phase.rate as f64 / 1_000.0;
            let mut tick = 0u64;
            let mut owed = 0.0f64;
            while Instant::now() < deadline {
                tick += 1;
                owed += per_tick;
                let now = owed.floor() as u64;
                owed -= now as f64;
                if now > 0 {
                    sent += send_tick(
                        sender,
                        events,
                        relays,
                        config,
                        &mut rng,
                        &mut next_event,
                        sent_total,
                        now as usize,
                    );
                }
                pace(phase_start + Duration::from_micros(tick * 1_000));
            }
        }
        let seconds = phase_start.elapsed().as_secs_f64();
        results.push(serde_json::json!({
            "name": phase.name,
            "offered_rate": phase.rate,
            "seconds": (seconds * 1000.0).round() / 1000.0,
            "sent": sent,
            "achieved_rate": (sent as f64 / seconds).round(),
        }));
    }
    phase_now.store(phases.len() as u64, Ordering::Relaxed);
    results
}

#[allow(clippy::too_many_arguments)]
fn send_tick(
    sender: &broadcast::Sender<Ordinary>,
    events: &[Arc<Event>],
    relays: &[RelayUrl],
    config: &Config,
    rng: &mut Xoshiro256PlusPlus,
    next_event: &mut usize,
    sent_total: &AtomicU64,
    count: usize,
) -> u64 {
    let mut sent = 0;
    for _ in 0..count {
        let draw = rng.random_range(0..1_000u64);
        let seq = sent_total.fetch_add(1, Ordering::Relaxed);
        let earlier = events[rng
            .random_range(0..(*next_event).max(1))
            .min(events.len() - 1)]
        .clone();
        let fact = if draw < config.relay_known_per_mille {
            Fact::RelayKnown {
                event: earlier,
                relay: relays[rng.random_range(0..relays.len())].clone(),
            }
        } else if draw < config.relay_known_per_mille + config.intended_per_mille {
            Fact::IntendedTargets {
                event: earlier,
                relays: Arc::new(
                    relays
                        .iter()
                        .take(1 + rng.random_range(0..3))
                        .cloned()
                        .collect(),
                ),
            }
        } else if draw
            < config.relay_known_per_mille + config.intended_per_mille + config.withdrawn_per_mille
        {
            Fact::Withdrawn {
                event: earlier,
                source: Source::Local,
            }
        } else {
            let event = events[*next_event % events.len()].clone();
            *next_event += 1;
            // One in ten ordinary events is local input; the rest arrive
            // from a relay.
            let source = if rng.random_range(0..10u64) == 0 {
                Source::Local
            } else {
                Source::Relay(relays[rng.random_range(0..relays.len())].clone())
            };
            Fact::Event { event, source }
        };
        let _ = sender.send(Ordinary {
            seq,
            sent: Instant::now(),
            fact,
        });
        sent += 1;
    }
    sent
}

async fn events_worker(
    mut receiver: broadcast::Receiver<Ordinary>,
    mut matcher: Matcher,
    reads: Vec<Arc<Read>>,
) -> WorkerReport {
    let by_id: HashMap<u64, Arc<Read>> = reads
        .iter()
        .map(|read| (read.id, Arc::clone(read)))
        .collect();
    let mut support = Support {
        known: HashMap::new(),
        versions: HashMap::new(),
    };
    let cpu_started = crate::metrics::thread_cpu_seconds();
    let mut report = WorkerReport {
        cpu_seconds: 0.0,
        processed: 0,
        lost: 0,
        lag_events: 0,
        service: Histogram::new(),
        enqueue_to_matched: Histogram::new(),
        backlog: Histogram::new(),
        matched: Histogram::new(),
        delivered: Histogram::new(),
        events_retained: 0,
        current_entries: 0,
        peak_pending: 0,
    };
    loop {
        match receiver.recv().await {
            Ok(message) => {
                let backlog = receiver.len() as u64;
                let started = Instant::now();
                let (matched, delivered) = apply(&mut matcher, &mut support, &by_id, &message);
                report.service.record(started.elapsed().as_micros() as u64);
                report
                    .enqueue_to_matched
                    .record(message.sent.elapsed().as_micros() as u64);
                report.backlog.record(backlog);
                report.matched.record(matched as u64);
                report.delivered.record(delivered as u64);
                report.processed += 1;
            }
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                report.lost += skipped;
                report.lag_events += 1;
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
    report.cpu_seconds = crate::metrics::thread_cpu_seconds() - cpu_started;
    report.events_retained = support.known.len() as u64;
    for read in &reads {
        let state = read.state.lock().expect("read state poisoned");
        report.current_entries += state.current.len() as u64;
        report.peak_pending = report.peak_pending.max(state.peak_pending as u64);
    }
    report
}

/// Combined selection for one ordinary change. Returns how many reads the
/// filter index matched and how many of those the change was delivered to
/// after the scope check.
fn apply(
    matcher: &mut Matcher,
    support: &mut Support,
    reads: &HashMap<u64, Arc<Read>>,
    message: &Ordinary,
) -> (usize, usize) {
    let event = message.fact.event();
    let id = event.id;
    let mut replaced: Option<Arc<Event>> = None;

    match &message.fact {
        Fact::Event { .. } | Fact::RelayKnown { .. } => {
            let source = match &message.fact {
                Fact::RelayKnown { relay, .. } => Source::Relay(relay.clone()),
                Fact::Event { source, .. } => source.clone(),
                _ => unreachable!("outer arm"),
            };
            match support.known.get_mut(&id) {
                Some(known) => {
                    if !known.sources.insert(source) {
                        // Nothing changed about this event.
                        return (0, 0);
                    }
                }
                None => {
                    if let Some(key) = version_key(event) {
                        let candidate = (event.created_at, id);
                        match support.versions.get(&key).copied() {
                            Some(best) if !newer(candidate, best) => return (0, 0),
                            Some(best) => {
                                support.versions.insert(key, candidate);
                                replaced =
                                    support.known.get(&best.1).map(|old| Arc::clone(&old.event));
                            }
                            None => {
                                support.versions.insert(key, candidate);
                            }
                        }
                    }
                    support.known.insert(
                        id,
                        Known {
                            event: Arc::clone(event),
                            sources: BTreeSet::from([source]),
                            intended: BTreeSet::new(),
                        },
                    );
                }
            }
        }
        Fact::IntendedTargets { relays, .. } => match support.known.get_mut(&id) {
            Some(known) => {
                let before = known.intended.len();
                known.intended.extend(relays.iter().cloned());
                if known.intended.len() == before {
                    return (0, 0);
                }
            }
            None => return (0, 0),
        },
        Fact::Withdrawn { source, .. } => match support.known.get_mut(&id) {
            Some(known) => {
                if !known.sources.remove(source) {
                    return (0, 0);
                }
            }
            None => return (0, 0),
        },
    }

    let matched = matcher.matching(event);
    let known = support.known.get(&id).expect("known after update");
    let gone = known.sources.is_empty();
    let held = Held {
        event: Arc::clone(&known.event),
        sources: Arc::new(known.sources.clone()),
        seq: message.seq,
        sent: message.sent,
    };
    let mut delivered = 0;
    for watch in &matched {
        let Some(read) = reads.get(watch) else {
            continue;
        };
        if gone || !qualifies(read, known) {
            read.offer_removed(id);
        } else {
            read.offer_added(held.clone());
            delivered += 1;
        }
    }
    if gone {
        forget(support, id, event);
    }

    if let Some(old) = replaced {
        let old_id = old.id;
        for watch in matcher.matching(&old) {
            if let Some(read) = reads.get(&watch) {
                read.offer_removed(old_id);
            }
        }
        support.known.remove(&old_id);
    }
    (matched.len(), delivered)
}

/// Drops an event the worker no longer holds, including the version it
/// was the best of, so the same event can be admitted again later.
fn forget(support: &mut Support, id: EventId, event: &Event) {
    support.known.remove(&id);
    if let Some(key) = version_key(event)
        && support.versions.get(&key).is_some_and(|best| best.1 == id)
    {
        support.versions.remove(&key);
    }
}

async fn reader(read: Arc<Read>) -> ReaderReport {
    let mut changes = read.signal.live().changes();
    let mut report = ReaderReport {
        delivered: 0,
        removals: 0,
        wakes: 0,
        delay: Histogram::new(),
        batch: Histogram::new(),
    };
    loop {
        let taken = {
            let mut state = read.state.lock().expect("read state poisoned");
            std::mem::take(&mut state.pending)
        };
        if !taken.is_empty() {
            report.batch.record(taken.len() as u64);
        }
        for change in taken.into_values() {
            match change {
                Change::Added(held) => {
                    report.delay.record(held.sent.elapsed().as_micros() as u64);
                    report.delivered += 1;
                }
                Change::Removed(_) => report.removals += 1,
            }
        }
        if changes.changed().await.is_err() {
            let taken = {
                let mut state = read.state.lock().expect("read state poisoned");
                std::mem::take(&mut state.pending)
            };
            for change in taken.into_values() {
                match change {
                    Change::Added(held) => {
                        report.delay.record(held.sent.elapsed().as_micros() as u64);
                        report.delivered += 1;
                    }
                    Change::Removed(_) => report.removals += 1,
                }
            }
            return report;
        }
        report.wakes += 1;
    }
}

/// The consuming router: it waits for the completion report and then
/// asks "is there a relay list, and is it the one completion was
/// reported for?"
///
/// One shared live value carries every probe's answer here. That is not
/// the proposed per-request answer handle, so the gap between probes
/// offered and probes observed is this fixture coalescing one shared
/// value — it is not evidence that a per-request terminal answer can be
/// lost. The reporting order is constructed on purpose: the report is
/// set immediately after the enqueue, which maximizes the gap rather
/// than sampling how often it occurs in a product.
async fn probe_router(completion: fava_live::Live<(u64, u64)>, read: Arc<Read>) -> ProbeReport {
    let mut changes = completion.changes();
    let mut report = ProbeReport {
        probes: 0,
        missing_current_list: 0,
        stale_list: 0,
        missing_window: Histogram::new(),
        stale_window: Histogram::new(),
        censored: 0,
    };
    while changes.changed().await.is_ok() {
        let (_, expected) = *completion.snapshot();
        if expected == 0 {
            continue;
        }
        report.probes += 1;
        let asked = Instant::now();
        let newest = newest_version(&read);
        if newest == Some(expected) {
            continue;
        }
        let missing = newest.is_none();
        if missing {
            report.missing_current_list += 1;
        } else {
            report.stale_list += 1;
        }
        // How long the router would have had to wait to be right. Polled
        // by yielding, not sleeping: a timer's granularity is wider than
        // the window being measured. A probe that reaches the ceiling is
        // counted as censored, because its event may never arrive.
        loop {
            let waited = asked.elapsed();
            let ceiling = waited > Duration::from_secs(2);
            if newest_version(&read) == Some(expected) || ceiling {
                if ceiling {
                    report.censored += 1;
                }
                let window = if missing {
                    &mut report.missing_window
                } else {
                    &mut report.stale_window
                };
                window.record(waited.as_micros() as u64);
                break;
            }
            tokio::task::yield_now().await;
        }
    }
    report
}

fn newest_version(read: &Read) -> Option<u64> {
    let state = read.state.lock().expect("read state poisoned");
    state
        .current
        .values()
        .map(|held| held.event.created_at.as_secs())
        .max()
}

fn cache_worker(
    mut receiver: broadcast::Receiver<Ordinary>,
    store: SqliteEventStore<SystemClock>,
    batch_size: usize,
    extra_micros: u64,
) -> CacheReport {
    let cpu_started = crate::metrics::thread_cpu_seconds();
    let mut report = CacheReport {
        cpu_seconds: 0.0,
        received: 0,
        event_save_attempts: 0,
        distinct_events: 0,
        not_offered_to_backend: 0,
        lost: 0,
        batches: 0,
        backlog: Histogram::new(),
        save: Histogram::new(),
        enqueue_to_saved: Histogram::new(),
    };
    let mut seen: BTreeSet<EventId> = BTreeSet::new();
    loop {
        let first = match receiver.blocking_recv() {
            Ok(message) => message,
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                report.lost += skipped;
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => break,
        };
        report.backlog.record(receiver.len() as u64);
        let mut batch = vec![first];
        let mut closed = false;
        while batch.len() < batch_size {
            match receiver.try_recv() {
                Ok(message) => batch.push(message),
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Lagged(skipped)) => report.lost += skipped,
                Err(broadcast::error::TryRecvError::Closed) => {
                    closed = true;
                    break;
                }
            }
        }
        // This cache stores events. Attribution-only and withdrawal
        // facts are received, counted, and acted on by nothing: a real
        // cache would have to apply them, and the timing below does not
        // include that work.
        let mut grouped: BTreeMap<Source, Vec<VerifiedEvent>> = BTreeMap::new();
        let mut sent = Vec::new();
        for message in batch {
            report.received += 1;
            if let Fact::Event { event, source } = &message.fact {
                seen.insert(event.id);
                let record = EventRecord::new(Arc::clone(event), [source.clone()]);
                grouped
                    .entry(source.clone())
                    // The event was admitted once, at input; handing the
                    // held record back never checks the signature again.
                    .or_default()
                    .push(VerifiedEvent::from_held(&record));
                sent.push(message.sent);
            } else {
                report.not_offered_to_backend += 1;
            }
        }
        if !grouped.is_empty() {
            let started = Instant::now();
            for (source, events) in &grouped {
                store.save(events, source).expect("cache save");
                report.event_save_attempts += events.len() as u64;
            }
            if extra_micros > 0 {
                std::thread::sleep(Duration::from_micros(extra_micros));
            }
            report.save.record(started.elapsed().as_micros() as u64);
            report.batches += 1;
            for at in sent {
                report
                    .enqueue_to_saved
                    .record(at.elapsed().as_micros() as u64);
            }
        }
        if closed {
            break;
        }
    }
    report.distinct_events = seen.len() as u64;
    report.cpu_seconds = crate::metrics::thread_cpu_seconds() - cpu_started;
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference's view of one event, replayed fact by fact in order,
    /// with the same eager version rule the worker uses: an older version
    /// arriving late is dropped and a withdrawn newer version does not
    /// bring an older one back.
    struct Replayed {
        event: Arc<Event>,
        sources: BTreeSet<Source>,
        intended: BTreeSet<RelayUrl>,
    }

    fn replay(facts: &[Fact]) -> HashMap<EventId, Replayed> {
        let mut known: HashMap<EventId, Replayed> = HashMap::new();
        let mut versions: HashMap<(PublicKey, Kind, String), (Timestamp, EventId)> = HashMap::new();
        for fact in facts {
            let event = fact.event();
            let id = event.id;
            match fact {
                Fact::Event { .. } | Fact::RelayKnown { .. } => {
                    let source = match fact {
                        Fact::RelayKnown { relay, .. } => Source::Relay(relay.clone()),
                        Fact::Event { source, .. } => source.clone(),
                        _ => unreachable!("outer arm"),
                    };
                    if let Some(entry) = known.get_mut(&id) {
                        entry.sources.insert(source);
                        continue;
                    }
                    if let Some(key) = version_key(event) {
                        let candidate = (event.created_at, id);
                        match versions.get(&key).copied() {
                            Some(best) if !newer(candidate, best) => continue,
                            Some(best) => {
                                versions.insert(key, candidate);
                                known.remove(&best.1);
                            }
                            None => {
                                versions.insert(key, candidate);
                            }
                        }
                    }
                    known.insert(
                        id,
                        Replayed {
                            event: Arc::clone(event),
                            sources: BTreeSet::from([source]),
                            intended: BTreeSet::new(),
                        },
                    );
                }
                Fact::IntendedTargets { relays, .. } => {
                    if let Some(entry) = known.get_mut(&id) {
                        entry.intended.extend(relays.iter().cloned());
                    }
                }
                Fact::Withdrawn { source, .. } => {
                    if let Some(entry) = known.get_mut(&id) {
                        entry.sources.remove(source);
                        if entry.sources.is_empty() {
                            known.remove(&id);
                            if let Some(key) = version_key(event)
                                && versions.get(&key).is_some_and(|best| best.1 == id)
                            {
                                versions.remove(&key);
                            }
                        }
                    }
                }
            }
        }
        known
    }

    /// Which events a read should be holding, decided by matching every
    /// filter against every surviving event, with no index and no
    /// incremental offer in sight.
    fn expected(
        known: &HashMap<EventId, Replayed>,
        filter: &Filter,
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> BTreeSet<EventId> {
        known
            .iter()
            .filter(|(_, entry)| {
                filter.match_event(&entry.event, MatchEventOptions::default())
                    && admitted.is_none_or(|admitted| {
                        // Relay sources only, plus retained intent: the
                        // same rule `qualifies` applies, written here
                        // over the final state instead of incrementally.
                        // Sharing the rule is a limit of this check, and
                        // is stated in README.md.
                        entry.sources.iter().any(|source| match source {
                            Source::Local => false,
                            Source::Relay(url) => admitted.contains(url),
                        }) || entry.intended.iter().any(|url| admitted.contains(url))
                    })
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Everything the measured path reports rests on its selection being
    /// right: a worker that silently dropped work would report the same
    /// zero loss and better delays.
    #[test]
    fn selection_matches_a_linear_reference() {
        let (events, corpus) = workload::fallback(7, 3_000);
        let events: Vec<Arc<Event>> = events.into_iter().map(Arc::new).collect();
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(7);
        let relays: Vec<RelayUrl> = (0..RELAYS)
            .map(|index| RelayUrl::parse(&format!("wss://relay{index}.example")).expect("url"))
            .collect();
        let admitted: BTreeSet<RelayUrl> = relays.iter().take(2).cloned().collect();
        let watches = corpus.draw_sweep(120, &mut rng);

        let mut matcher = Matcher::default();
        let mut reads = Vec::new();
        for (index, watch) in watches.iter().enumerate() {
            let read = Arc::new(Read {
                id: index as u64,
                admitted: (index % 2 == 0).then(|| admitted.clone()),
                state: Mutex::new(Selected::default()),
                signal: Value::new(0),
            });
            matcher.register(read.id, std::slice::from_ref(&watch.filter));
            reads.push(read);
        }
        let by_id: HashMap<u64, Arc<Read>> = reads
            .iter()
            .map(|read| (read.id, Arc::clone(read)))
            .collect();

        let mut facts = Vec::new();
        for (index, event) in events.iter().enumerate() {
            facts.push(Fact::Event {
                event: Arc::clone(event),
                source: if index % 10 == 0 {
                    Source::Local
                } else {
                    Source::Relay(relays[index % relays.len()].clone())
                },
            });
            if index % 5 == 0 {
                facts.push(Fact::RelayKnown {
                    event: Arc::clone(&events[index / 2]),
                    relay: relays[(index + 3) % relays.len()].clone(),
                });
            }
            if index % 7 == 0 {
                facts.push(Fact::IntendedTargets {
                    event: Arc::clone(&events[index / 3]),
                    relays: Arc::new(relays.iter().skip(1).take(2).cloned().collect()),
                });
            }
            if index % 23 == 0 {
                facts.push(Fact::Withdrawn {
                    event: Arc::clone(&events[index / 4]),
                    source: Source::Local,
                });
            }
            // A late older version of an event already replaced.
            if index % 31 == 0 && index > 0 {
                facts.push(Fact::Event {
                    event: Arc::clone(&events[index - 1]),
                    source: Source::Relay(relays[(index + 5) % relays.len()].clone()),
                });
            }
        }

        let mut support = Support {
            known: HashMap::new(),
            versions: HashMap::new(),
        };
        for (seq, fact) in facts.iter().enumerate() {
            apply(
                &mut matcher,
                &mut support,
                &by_id,
                &Ordinary {
                    seq: seq as u64,
                    sent: Instant::now(),
                    fact: fact.clone(),
                },
            );
        }

        let replayed = replay(&facts);
        let mut selected = 0;
        for (index, read) in reads.iter().enumerate() {
            let held: BTreeSet<EventId> = read
                .state
                .lock()
                .expect("read state poisoned")
                .current
                .keys()
                .copied()
                .collect();
            let wanted = expected(&replayed, &watches[index].filter, read.admitted.as_ref());
            assert_eq!(held, wanted, "read {index} ({:?})", watches[index].kind);
            selected += held.len();
        }
        // A test that selected nothing would prove nothing.
        assert!(selected > 1_000, "only {selected} entries selected");
    }

    /// The rule the first fixture got wrong: a local source is not a
    /// relay the read admits, so it does not qualify a restricted read on
    /// its own. An unrestricted read still sees it.
    #[test]
    fn a_local_source_alone_does_not_qualify_a_restricted_read() {
        let (events, _) = workload::fallback(13, 16);
        let event = Arc::new(events[0].clone());
        let admitted: BTreeSet<RelayUrl> =
            BTreeSet::from([RelayUrl::parse("wss://admitted.example").expect("url")]);
        let restricted = Arc::new(Read {
            id: 0,
            admitted: Some(admitted),
            state: Mutex::new(Selected::default()),
            signal: Value::new(0),
        });
        let open = Arc::new(Read {
            id: 1,
            admitted: None,
            state: Mutex::new(Selected::default()),
            signal: Value::new(0),
        });
        let mut matcher = Matcher::default();
        matcher.register(0, &[Filter::new().author(event.pubkey)]);
        matcher.register(1, &[Filter::new().author(event.pubkey)]);
        let by_id = HashMap::from([(0u64, Arc::clone(&restricted)), (1u64, Arc::clone(&open))]);
        let mut support = Support {
            known: HashMap::new(),
            versions: HashMap::new(),
        };

        apply(
            &mut matcher,
            &mut support,
            &by_id,
            &Ordinary {
                seq: 0,
                sent: Instant::now(),
                fact: Fact::Event {
                    event: Arc::clone(&event),
                    source: Source::Local,
                },
            },
        );

        assert!(
            restricted
                .state
                .lock()
                .expect("poisoned")
                .current
                .get(&event.id)
                .is_none(),
            "a local source qualified a restricted read"
        );
        assert!(
            open.state
                .lock()
                .expect("poisoned")
                .current
                .get(&event.id)
                .is_some()
        );
    }

    /// A restricted read sees an event it has no relay attribution for
    /// once fava-publications says it is meant for a relay the read admits,
    /// and the event is still attributed only to where it came from.
    #[test]
    fn intended_targets_qualify_a_restricted_read_without_attributing_the_event() {
        let (events, _) = workload::fallback(11, 16);
        let event = Arc::new(events[0].clone());
        let admitted: BTreeSet<RelayUrl> =
            BTreeSet::from([RelayUrl::parse("wss://admitted.example").expect("url")]);
        let read = Arc::new(Read {
            id: 0,
            admitted: Some(admitted.clone()),
            state: Mutex::new(Selected::default()),
            signal: Value::new(0),
        });
        let mut matcher = Matcher::default();
        matcher.register(0, &[Filter::new().author(event.pubkey)]);
        let by_id = HashMap::from([(0u64, Arc::clone(&read))]);
        let mut support = Support {
            known: HashMap::new(),
            versions: HashMap::new(),
        };
        let send = |fact| Ordinary {
            seq: 0,
            sent: Instant::now(),
            fact,
        };

        let elsewhere = Source::Relay(RelayUrl::parse("wss://elsewhere.example").expect("url"));
        apply(
            &mut matcher,
            &mut support,
            &by_id,
            &send(Fact::Event {
                event: Arc::clone(&event),
                source: elsewhere.clone(),
            }),
        );
        assert!(
            read.state
                .lock()
                .expect("poisoned")
                .current
                .get(&event.id)
                .is_none()
        );

        apply(
            &mut matcher,
            &mut support,
            &by_id,
            &send(Fact::IntendedTargets {
                event: Arc::clone(&event),
                relays: Arc::new(admitted),
            }),
        );
        let state = read.state.lock().expect("poisoned");
        let held = state.current.get(&event.id).expect("now qualifies");
        assert_eq!(held.sources.as_ref(), &BTreeSet::from([elsewhere]));
    }
}
