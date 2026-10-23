//! File-backed full-pipeline release diagnostic. Run alone with one test thread.

use super::support::{applies, select_records};
use super::*;
use fava_event_model::{CoordinateState, EventRank, deletion_targets, merge};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_event_store_sqlite::{SqliteStoreBackend, SqliteStoreError};
use nostr::prelude::{
    Coordinate, EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp,
};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Timing {
    id: EventId,
    start: OnceLock<Instant>,
    first: AtomicU64,
    last: AtomicU64,
    outputs: AtomicU64,
    committed: AtomicU64,
    service: AtomicU64,
}
impl Timing {
    fn new(id: EventId) -> Self {
        Self {
            id,
            start: OnceLock::new(),
            first: AtomicU64::new(u64::MAX),
            last: AtomicU64::new(0),
            outputs: AtomicU64::new(0),
            committed: AtomicU64::new(0),
            service: AtomicU64::new(0),
        }
    }
    fn visible(&self) {
        let elapsed = self.start.get().unwrap().elapsed().as_nanos() as u64;
        self.first.fetch_min(elapsed, Ordering::Relaxed);
        self.last.fetch_max(elapsed, Ordering::Relaxed);
        self.outputs.fetch_add(1, Ordering::Relaxed);
    }
}
struct Phase {
    name: &'static str,
    records: Vec<EventWithRelays>,
    timings: Vec<Arc<Timing>>,
    added: BTreeMap<EventId, (usize, usize)>,
    removed: BTreeMap<EventId, usize>,
    /// Arrivals `FavaEvents` drops because they are already deleted: no write, no output.
    ignored: BTreeSet<EventId>,
    marker: EventWithRelays,
    marker_timing: Arc<Timing>,
}
impl Phase {
    fn new(name: &'static str, records: Vec<EventWithRelays>, marker: EventWithRelays) -> Self {
        Self {
            name,
            records,
            timings: Vec::new(),
            added: BTreeMap::new(),
            removed: BTreeMap::new(),
            ignored: BTreeSet::new(),
            marker_timing: Arc::new(Timing::new(marker.id())),
            marker,
        }
    }
}
struct Progress {
    expected: Vec<Arc<Timing>>,
    submitted: AtomicUsize,
    accepted: AtomicUsize,
    committed: AtomicUsize,
    max_worker_queue: AtomicUsize,
    max_writer_queue: AtomicUsize,
    commits: mpsc::Sender<(EventId, Instant)>,
    marker_ids: BTreeSet<EventId>,
}
impl Progress {
    fn sample(&self) {
        let submitted = self.submitted.load(Ordering::Relaxed);
        let accepted = self.accepted.load(Ordering::Relaxed);
        let committed = self.committed.load(Ordering::Relaxed);
        self.max_worker_queue
            .fetch_max(submitted.saturating_sub(accepted), Ordering::Relaxed);
        self.max_writer_queue
            .fetch_max(accepted.saturating_sub(committed), Ordering::Relaxed);
    }
}
#[derive(Clone)]
struct Backend {
    sqlite: SqliteStoreBackend,
    progress: Arc<Progress>,
}
impl StoreBackend for Backend {
    type Error = SqliteStoreError;
    fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
        let started = Instant::now();
        self.sqlite.write(change)?;
        let completed = Instant::now();
        let index = self.progress.committed.fetch_add(1, Ordering::Relaxed);
        let timing = &self.progress.expected[index];
        assert_eq!(
            change.event.as_ref().map(EventWithRelays::id),
            Some(timing.id),
            "physical FIFO differs from accepted input"
        );
        timing.service.store(
            completed.duration_since(started).as_nanos() as u64,
            Ordering::Relaxed,
        );
        timing.committed.store(
            completed
                .duration_since(*timing.start.get().unwrap())
                .as_nanos() as u64,
            Ordering::Relaxed,
        );
        self.progress.sample();
        if self.progress.marker_ids.contains(&timing.id) {
            self.progress.commits.send((timing.id, completed)).unwrap();
        }
        Ok(())
    }
    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>) -> Result<(), Self::Error> {
        self.sqlite.stop(stopped, restored)
    }
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventWithRelays>, Self::Error> {
        self.sqlite.read(filters)
    }
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        self.sqlite.latest(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        self.sqlite.is_deleted(id, author)
    }
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        self.sqlite.contains(id)
    }
}
struct Cache {
    store: EventStore<Backend>,
    progress: Arc<Progress>,
}
impl EventCache for Cache {
    fn query(&self, filters: &[Filter]) -> Vec<EventWithRelays> {
        self.store.query(filters)
    }
    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState> {
        self.store.latest(coordinate)
    }
    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventWithRelays>> {
        self.store.versions(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Option<bool> {
        self.store.is_deleted(id, author)
    }
    fn write(&self, change: &EventChange) {
        self.store.write(change);
        self.progress.accepted.fetch_add(1, Ordering::Relaxed);
        self.progress.sample();
    }
    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>) {
        self.store.stop(stopped, restored);
    }
}

fn event(
    keys: &Keys,
    kind: Kind,
    at: u64,
    content: impl Into<String>,
    tags: Vec<Tag>,
) -> EventWithRelays {
    EventWithRelays {
        event: Arc::new(
            EventBuilder::new(kind, content)
                .tags(tags)
                .custom_created_at(Timestamp::from_secs(at))
                .finalize(keys)
                .unwrap()
                .into(),
        ),
        relays: Default::default(),
    }
}
fn associated(record: &EventWithRelays, relay: &RelayUrl) -> EventWithRelays {
    EventWithRelays {
        event: Arc::clone(&record.event),
        relays: [relay.clone()].into(),
    }
}
fn filters(index: usize, keys: &[Keys]) -> Vec<Filter> {
    let mut filters = vec![
        Filter::new()
            .author(keys[index % 32].public_key())
            .kind(Kind::TextNote)
            .until(Timestamp::from_secs(20_000))
            .limit(20),
        Filter::new()
            .hashtag(format!("topic-{}", index % 64))
            .until(Timestamp::from_secs(20_000))
            .limit(20),
    ];
    if index.is_multiple_of(16) {
        filters.push(Filter::new().until(Timestamp::from_secs(20_000)).limit(20));
    }
    filters
}
fn admission(index: usize, a: &RelayUrl, b: &RelayUrl) -> Option<BTreeSet<RelayUrl>> {
    match index % 3 {
        0 => None,
        1 => Some([a.clone(), b.clone()].into()),
        _ => Some([b.clone()].into()),
    }
}
fn percentile(values: &mut [u64], percentile: usize) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_unstable();
    values[values.len() * percentile / 100] as f64 / 1000.0
}

fn rss_kib() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    assert!(output.status.success());
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

struct Corpus {
    initial: Vec<EventWithRelays>,
    phases: Vec<Phase>,
    old_profiles: Vec<EventWithRelays>,
    all: BTreeMap<EventId, EventWithRelays>,
    replaced: BTreeSet<EventId>,
    removed: BTreeSet<EventId>,
}
fn corpus(keys: &[Keys], a: &RelayUrl, b: &RelayUrl) -> Corpus {
    let notes: Vec<_> = (0..3072)
        .map(|i| {
            event(
                &keys[i % 32],
                Kind::TextNote,
                if i < 2048 {
                    i as u64 + 1
                } else {
                    i as u64 + 952
                },
                format!("note-{i}: {}", "x".repeat(128)),
                vec![
                    Tag::hashtag(format!("topic-{}", i % 64)),
                    Tag::hashtag("shared"),
                ],
            )
        })
        .collect();
    let initial: Vec<_> = notes[..2048]
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let record = if index >= 1920 {
                let mut unsigned = (*record.event).clone();
                unsigned.sig = None;
                EventWithRelays {
                    event: Arc::new(unsigned),
                    relays: Default::default(),
                }
            } else {
                record.clone()
            };
            associated(&record, a)
        })
        .collect();
    let marker = |phase: u64| {
        event(
            &keys[0],
            Kind::TextNote,
            50_000 + phase,
            format!("completion-{phase}"),
            vec![],
        )
    };
    let mut ordinary = Phase::new(
        "ordinary",
        notes[2048..]
            .iter()
            .flat_map(|record| {
                [
                    associated(record, a),
                    associated(record, b),
                    associated(record, b),
                ]
            })
            .collect(),
        marker(0),
    );
    for (slot, record) in notes[2048..].iter().enumerate() {
        ordinary.added.insert(record.id(), (slot * 3, slot * 3 + 1));
    }
    let mut signatures = Phase::new(
        "signatures",
        notes[1920..2048]
            .iter()
            .map(|record| associated(record, b))
            .collect(),
        marker(1),
    );
    for (slot, record) in signatures.records.iter().enumerate() {
        signatures.added.insert(record.id(), (slot, slot));
    }
    let mut old_profiles = Vec::new();
    let mut new_profiles = Vec::new();
    let mut replacements = Phase::new("replacements", Vec::new(), marker(2));
    for index in 0..64 {
        let tags = vec![
            Tag::identifier(index.to_string()),
            Tag::hashtag(format!("topic-{index}")),
        ];
        let old = event(
            &keys[index % 32],
            Kind::from(30000),
            6000 + index as u64,
            "old profile",
            tags.clone(),
        );
        let new = event(
            &keys[index % 32],
            Kind::from(30000),
            7000 + index as u64,
            "new profile",
            tags,
        );
        let slot = replacements.records.len();
        replacements.added.insert(old.id(), (slot, slot));
        replacements.added.insert(new.id(), (slot + 1, slot + 1));
        replacements.removed.insert(old.id(), slot + 1);
        replacements
            .records
            .extend([associated(&old, a), associated(&new, b)]);
        old_profiles.push(old);
        new_profiles.push(new);
    }
    let mut deletions = Phase::new("deletions", Vec::new(), marker(3));
    for index in 0..32 {
        let own = &notes[2048 + index];
        let other = &notes[2048 + 32 + (index + 1) % 32];
        let future = event(
            &keys[index],
            Kind::TextNote,
            8100 + index as u64,
            "target arriving after deletion",
            vec![Tag::hashtag(format!("topic-{index}"))],
        );
        let deletion = event(
            &keys[index],
            Kind::EventDeletion,
            9000 + index as u64,
            "",
            vec![
                Tag::event(own.id()),
                Tag::event(other.id()),
                Tag::event(future.id()),
            ],
        );
        let slot = deletions.records.len();
        deletions.added.insert(deletion.id(), (slot, slot));
        deletions.removed.insert(own.id(), slot);
        deletions
            .records
            .extend([associated(&deletion, a), associated(&future, b)]);
        deletions.ignored.insert(future.id());
    }
    for (index, old) in old_profiles.iter().enumerate().take(8) {
        // A coordinate deletion removes only the current version; `old` stays for exact-ID reads.
        let current = &new_profiles[index];
        let deletion = event(
            &keys[index],
            Kind::EventDeletion,
            7500,
            "",
            vec![Tag::coordinate(old.event.coordinate().unwrap(), None)],
        );
        let slot = deletions.records.len();
        deletions.added.insert(deletion.id(), (slot, slot));
        deletions.removed.insert(current.id(), slot);
        deletions.records.push(associated(&deletion, a));
    }
    let mut phases = vec![ordinary, signatures, replacements, deletions];
    for phase in &mut phases {
        phase.timings = phase
            .records
            .iter()
            .map(|record| Arc::new(Timing::new(record.id())))
            .collect();
    }
    let mut all = BTreeMap::new();
    for record in initial
        .iter()
        .chain(phases.iter().flat_map(|phase| &phase.records))
    {
        all.entry(record.id())
            .and_modify(|held| merge(held, record))
            .or_insert_with(|| record.clone());
    }
    let mut latest = BTreeMap::new();
    for record in all.values() {
        if let Some(coordinate) = record.event.coordinate() {
            let rank = EventRank::of(&record.event);
            latest
                .entry(coordinate)
                .and_modify(|held| {
                    if rank.newer_than(*held) {
                        *held = rank;
                    }
                })
                .or_insert(rank);
        }
    }
    let targets: Vec<_> = all
        .values()
        .flat_map(|record| deletion_targets(&record.event))
        .collect();
    let removed = all
        .values()
        .filter(|record| {
            targets
                .iter()
                .any(|target| applies(target, &record.event, &latest))
        })
        .map(EventWithRelays::id)
        .collect();
    let replaced = all
        .values()
        .filter(|record| {
            record.event.coordinate().is_some_and(|coordinate| {
                latest[&coordinate].newer_than(EventRank::of(&record.event))
            })
        })
        .map(EventWithRelays::id)
        .collect();
    Corpus {
        initial,
        phases,
        old_profiles,
        all,
        replaced,
        removed,
    }
}

#[test]
#[ignore = "file-backed full ingestion release measurement; run alone"]
fn sqlite_ingestion() {
    assert!(
        !cfg!(debug_assertions),
        "run this diagnostic in release mode"
    );
    let keys: Vec<_> = (1..=32)
        .map(|value| Keys::parse(&format!("{value:064x}")).unwrap())
        .collect();
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    println!(
        "ingestion,observers,phase,inputs,outputs,visible_inputs,submit_ms,visible_drain_ms,physical_drain_ms,physical_minus_visible_ms,worker_queue_max,writer_queue_max,handoff_p50_us,handoff_p99_us,first_visible_p50_us,first_visible_p99_us,last_visible_p50_us,last_visible_p99_us,commit_p50_us,commit_p99_us,write_service_p50_us,write_service_p99_us"
    );
    for count in [128, 1024, 4096] {
        run(count, &keys, &a, &b);
    }
}

fn run(count: usize, keys: &[Keys], a: &RelayUrl, b: &RelayUrl) {
    let corpus = Arc::new(corpus(keys, a, b));
    let path = std::env::temp_dir().join(format!(
        "fava-sqlite-ingestion-{}-{count}-{}.sqlite",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let sqlite = SqliteStoreBackend::open(&path).unwrap();
    for record in &corpus.initial {
        sqlite
            .write(&EventChange {
                event: Some(record.clone()),
                ..Default::default()
            })
            .unwrap();
    }
    let registered_rust_before = super::burst::allocation_stats().0;
    let rss_before = rss_kib();
    let (commits, physical) = mpsc::channel();
    let progress = Arc::new(Progress {
        expected: corpus
            .phases
            .iter()
            .flat_map(|phase| {
                phase
                    .timings
                    .iter()
                    .filter(|timing| !phase.ignored.contains(&timing.id))
                    .cloned()
                    .chain([Arc::clone(&phase.marker_timing)])
            })
            .collect(),
        submitted: AtomicUsize::new(0),
        accepted: AtomicUsize::new(0),
        committed: AtomicUsize::new(0),
        max_worker_queue: AtomicUsize::new(0),
        max_writer_queue: AtomicUsize::new(0),
        commits,
        marker_ids: corpus
            .phases
            .iter()
            .map(|phase| phase.marker.id())
            .collect(),
    });
    let cache = Arc::new(Cache {
        store: EventStore::new(Backend {
            sqlite: sqlite.clone(),
            progress: Arc::clone(&progress),
        }),
        progress: Arc::clone(&progress),
    });
    let events = FavaEvents::new(cache.clone());
    let observations = FavaObservations::new(events.clone());
    let active = Arc::new(AtomicUsize::new(usize::MAX));
    let opened = Instant::now();
    let mut views = Vec::new();
    for index in 0..count {
        let active = Arc::clone(&active);
        let corpus = Arc::clone(&corpus);
        views.push(observations.observe(
            filters(index, keys),
            admission(index, a, b),
            Arc::new(move |change| {
                let phase = active.load(Ordering::Relaxed);
                if phase == usize::MAX {
                    return;
                }
                let phase = &corpus.phases[phase];
                let slot = match change {
                    ObservationChange::AddedOrUpdated(event) => phase
                        .added
                        .get(&event.id)
                        .map(|(first, only_b)| if index % 3 == 2 { *only_b } else { *first }),
                    ObservationChange::Removed(id) => phase.removed.get(&id).copied(),
                }
                .expect("unexpected workload output");
                phase.timings[slot].visible();
            }),
        ));
    }
    for old in &corpus.old_profiles {
        let active = Arc::clone(&active);
        let corpus = Arc::clone(&corpus);
        views.push(observations.observe(
            Filter::new().id(old.id()).limit(0),
            None,
            Arc::new(move |change| {
                let phase = &corpus.phases[active.load(Ordering::Relaxed)];
                let slot = match change {
                    ObservationChange::AddedOrUpdated(event) => phase.added[&event.id].0,
                    ObservationChange::Removed(id) => phase.removed[&id],
                };
                phase.timings[slot].visible();
            }),
        ));
    }
    let (completed, visible) = mpsc::channel();
    let marker_view = observations.observe(
        Filter::new().ids(corpus.phases.iter().map(|phase| phase.marker.id())),
        None,
        Arc::new(move |change| {
            if let ObservationChange::AddedOrUpdated(event) = change {
                completed.send((event.id, Instant::now())).unwrap();
            }
        }),
    );
    println!(
        "backfill,{count},{},{:.3}",
        views.len() + 1,
        opened.elapsed().as_secs_f64() * 1000.0
    );
    println!(
        "registration_memory,{count},{},{},{}",
        super::burst::allocation_stats().0 as i128 - registered_rust_before as i128,
        rss_before,
        rss_kib()
    );
    for (index, phase) in corpus.phases.iter().enumerate() {
        active.store(index, Ordering::Relaxed);
        progress.max_worker_queue.store(0, Ordering::Relaxed);
        progress.max_writer_queue.store(0, Ordering::Relaxed);
        super::burst::reset_peak();
        let memory_before = super::burst::allocation_stats();
        let started = Instant::now();
        let mut handoff = Vec::with_capacity(phase.records.len());
        for (record, timing) in phase.records.iter().zip(&phase.timings) {
            let record = record.clone();
            if phase.ignored.contains(&record.id()) {
                events.accept(record);
                continue;
            }
            timing.start.set(Instant::now()).unwrap();
            progress.submitted.fetch_add(1, Ordering::Relaxed);
            let call = Instant::now();
            events.accept(record);
            handoff.push(call.elapsed().as_nanos() as u64);
            progress.sample();
        }
        let submitted = started.elapsed();
        phase.marker_timing.start.set(Instant::now()).unwrap();
        progress.submitted.fetch_add(1, Ordering::Relaxed);
        events.accept(phase.marker.clone());
        let (id, observed_at) = visible.recv_timeout(Duration::from_secs(120)).unwrap();
        assert_eq!(id, phase.marker.id());
        let memory_visible = super::burst::allocation_stats();
        let (id, committed_at) = physical.recv_timeout(Duration::from_secs(120)).unwrap();
        assert_eq!(id, phase.marker.id());
        let memory_after = super::burst::allocation_stats();
        println!(
            "phase_memory,{count},{},{},{},{},{},{},{}",
            phase.name,
            memory_visible.0 as i128 - memory_before.0 as i128,
            memory_after.0 as i128 - memory_before.0 as i128,
            memory_after.1.saturating_sub(memory_before.0),
            memory_after.2 - memory_before.2,
            memory_after.3 - memory_before.3,
            rss_kib()
        );
        let mut first: Vec<_> = phase
            .timings
            .iter()
            .filter(|t| t.outputs.load(Ordering::Relaxed) != 0)
            .map(|t| t.first.load(Ordering::Relaxed))
            .collect();
        let mut last: Vec<_> = phase
            .timings
            .iter()
            .filter(|t| t.outputs.load(Ordering::Relaxed) != 0)
            .map(|t| t.last.load(Ordering::Relaxed))
            .collect();
        let mut committed: Vec<_> = phase
            .timings
            .iter()
            .filter(|t| !phase.ignored.contains(&t.id))
            .map(|t| t.committed.load(Ordering::Relaxed))
            .collect();
        let mut service: Vec<_> = phase
            .timings
            .iter()
            .filter(|t| !phase.ignored.contains(&t.id))
            .map(|t| t.service.load(Ordering::Relaxed))
            .collect();
        let outputs: u64 = phase
            .timings
            .iter()
            .map(|t| t.outputs.load(Ordering::Relaxed))
            .sum();
        println!(
            "ingestion,{count},{},{},{outputs},{},{:.3},{:.3},{:.3},{:.3},{},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}",
            phase.name,
            phase.records.len(),
            first.len(),
            submitted.as_secs_f64() * 1000.0,
            observed_at.duration_since(started).as_secs_f64() * 1000.0,
            committed_at.duration_since(started).as_secs_f64() * 1000.0,
            (committed_at.duration_since(started).as_secs_f64()
                - observed_at.duration_since(started).as_secs_f64())
                * 1000.0,
            progress.max_worker_queue.load(Ordering::Relaxed),
            progress.max_writer_queue.load(Ordering::Relaxed),
            percentile(&mut handoff, 50),
            percentile(&mut handoff, 99),
            percentile(&mut first, 50),
            percentile(&mut first, 99),
            percentile(&mut last, 50),
            percentile(&mut last, 99),
            percentile(&mut committed, 50),
            percentile(&mut committed, 99),
            percentile(&mut service, 50),
            percentile(&mut service, 99)
        );
    }
    assert_eq!(
        progress.submitted.load(Ordering::Relaxed),
        progress.committed.load(Ordering::Relaxed)
    );
    assert_eq!(cache.store.status(), Default::default());
    verify(&corpus, &views, count, keys, a, b);
    let mut expected: BTreeSet<_> = corpus
        .all
        .keys()
        .filter(|id| !corpus.removed.contains(id))
        .copied()
        .collect();
    expected.extend(corpus.phases.iter().map(|phase| phase.marker.id()));
    let reopened = SqliteStoreBackend::open(&path).unwrap();
    assert_eq!(
        reopened
            .read(&[Filter::new()])
            .unwrap()
            .iter()
            .map(EventWithRelays::id)
            .collect::<BTreeSet<_>>(),
        expected
    );
    for (name, filter) in [
        ("id", Filter::new().id(corpus.initial[100].id())),
        (
            "author_kind",
            Filter::new()
                .author(keys[0].public_key())
                .kind(Kind::TextNote)
                .limit(20),
        ),
        ("tag", Filter::new().hashtag("topic-0").limit(20)),
        ("kind", Filter::new().kind(Kind::TextNote).limit(20)),
    ] {
        let expected = select_records(
            corpus
                .all
                .values()
                .cloned()
                .chain(corpus.phases.iter().map(|p| p.marker.clone()))
                .collect(),
            std::slice::from_ref(&filter),
            None,
            &corpus.replaced,
            &corpus.removed,
        );
        let mut samples = Vec::with_capacity(16);
        for _ in 0..16 {
            let started = Instant::now();
            let result = observations.query(std::slice::from_ref(&filter), None);
            samples.push(started.elapsed().as_nanos() as u64);
            assert_eq!(
                result.iter().map(|event| event.id).collect::<Vec<_>>(),
                expected.iter().map(EventWithRelays::id).collect::<Vec<_>>()
            );
        }
        println!(
            "query,{count},{name},16,{},{:.3},{:.3}",
            expected.len(),
            percentile(&mut samples, 50),
            percentile(&mut samples, 99)
        );
    }
    println!(
        "database,{count},{},{}",
        std::fs::metadata(&path).unwrap().len(),
        std::fs::metadata(format!("{}-wal", path.display())).map_or(0, |metadata| metadata.len())
    );
    let inspection = rusqlite::Connection::open(&path).unwrap();
    let journal: String = inspection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    let pages: i64 = inspection
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    let page_size: i64 = inspection
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    let free: i64 = inspection
        .query_row("PRAGMA freelist_count", [], |row| row.get(0))
        .unwrap();
    println!("sqlite_layout,{count},{journal},{pages},{page_size},{free}");
    let tables: Vec<String> = inspection
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for table in tables {
        let rows: i64 = inspection
            .query_row(
                &format!("SELECT count(*) FROM \"{}\"", table.replace('"', "\"\"")),
                [],
                |row| row.get(0),
            )
            .unwrap();
        println!("table_rows,{count},{table},{rows}");
    }
    let usage: Vec<(String, i64, i64)> = inspection
        .prepare("SELECT name, sum(pgsize), count(*) FROM dbstat GROUP BY name ORDER BY name")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for (name, bytes, pages) in usage {
        println!("dbstat,{count},{name},{bytes},{pages}");
    }
    println!("final_rss_kib,{count},{}", rss_kib());
    drop(inspection);
    drop(marker_view);
    drop(views);
    drop(observations);
    drop(events);
    drop(cache);
    drop(reopened);
    drop(sqlite);
    std::fs::remove_file(&path).unwrap();
}

fn verify(
    corpus: &Corpus,
    views: &[Observation],
    count: usize,
    keys: &[Keys],
    a: &RelayUrl,
    b: &RelayUrl,
) {
    let mut cohorts = BTreeMap::new();
    for (index, view) in views.iter().enumerate() {
        let expected = if index < count {
            cohorts
                .entry((index % 64, index % 3))
                .or_insert_with(|| {
                    let filters = filters(index, keys);
                    let admission = admission(index, a, b);
                    let candidates = select_records(
                        corpus.initial.clone(),
                        &filters,
                        admission.as_ref(),
                        &Default::default(),
                        &Default::default(),
                    )
                    .into_iter()
                    .chain(
                        corpus
                            .phases
                            .iter()
                            .flat_map(|phase| phase.records.iter().cloned()),
                    )
                    .collect();
                    let unlimited: Vec<_> = filters
                        .into_iter()
                        .map(|mut filter| {
                            filter.limit = None;
                            filter
                        })
                        .collect();
                    select_records(
                        candidates,
                        &unlimited,
                        admission.as_ref(),
                        &corpus.replaced,
                        &corpus.removed,
                    )
                    .iter()
                    .map(EventWithRelays::id)
                    .collect::<BTreeSet<_>>()
                })
                .clone()
        } else {
            let old = &corpus.old_profiles[index - count];
            if corpus.removed.contains(&old.id()) {
                BTreeSet::new()
            } else {
                [old.id()].into()
            }
        };
        let (actual, signed) = {
            let selection = view.inner.selection.lock().unwrap();
            (
                selection.memberships().collect::<BTreeSet<_>>(),
                selection.all_signed(),
            )
        };
        assert!(
            actual == expected,
            "observation {index}: actual {}, expected {}, unexpected {:?}, missing {:?}",
            actual.len(),
            expected.len(),
            actual.difference(&expected).take(8).collect::<Vec<_>>(),
            expected.difference(&actual).take(8).collect::<Vec<_>>()
        );
        assert!(signed);
    }
}
