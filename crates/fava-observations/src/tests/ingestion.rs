//! File-backed full-pipeline release diagnostic. Run alone with one test thread.

use super::support::{AsInput, plain_selection, read};
use crate::*;
use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventWithRelays, merge};
use fava_event_store::{CacheError, EventCache, EventStore, StoreBackend};
use fava_event_store_sqlite::{SqliteStoreBackend, SqliteStoreError};
use fava_primitives::{Coordinate, KIND_EVENT_DELETION, KIND_TEXT_NOTE, PublicKey, Tag, Timestamp};
use fava_test_support::TestAccount;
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
    fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
        let started = Instant::now();
        self.sqlite.write(changes)?;
        let completed = Instant::now();
        let first = self
            .progress
            .committed
            .fetch_add(changes.len(), Ordering::Relaxed);
        for index in first..first + changes.len() {
            let timing = &self.progress.expected[index];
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
        }
        Ok(())
    }
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
        self.sqlite.stop(stopped, unmark)
    }
    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        self.sqlite.read(filters)
    }
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        self.sqlite.latest(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        self.sqlite.is_deleted(id, author)
    }
    fn count(&self) -> Result<u64, Self::Error> {
        self.sqlite.count()
    }
}
struct Cache {
    store: EventStore<Backend>,
    progress: Arc<Progress>,
}
impl EventCache for Cache {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        self.store.query(filters, admitted)
    }
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
        self.store.latest(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError> {
        self.store.is_deleted(id, author)
    }
    fn count(&self) -> Result<u64, CacheError> {
        self.store.count()
    }
    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.store.set_intended_relays(id, relays);
    }
    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
        self.store.intended_relays(id)
    }
    fn write(&self, change: &[EventChange]) {
        self.store.write(change);
        self.progress.accepted.fetch_add(1, Ordering::Relaxed);
        self.progress.sample();
    }
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.store.stop(stopped, unmark);
    }
    fn flush(&self) {
        self.store.flush();
    }
}

async fn event(
    keys: &TestAccount,
    kind: u16,
    at: u64,
    content: impl Into<String>,
    tags: Vec<Tag>,
) -> EventWithRelays {
    let event = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .add_tags(tags)
        .created_at(Timestamp::from_secs(at))
        .finalize(keys.public_key())
        .unwrap();
    EventWithRelays {
        event: Arc::new(keys.sign(event).await),
        relays: Default::default(),
    }
}
fn associated(record: &EventWithRelays, relay: &RelayUrl) -> EventWithRelays {
    EventWithRelays {
        event: Arc::clone(&record.event),
        relays: [relay.clone()].into(),
    }
}
fn filters(index: usize, keys: &[TestAccount]) -> Vec<FilterSnapshot> {
    let mut filters = vec![
        FilterSnapshot::new()
            .author(keys[index % 32].public_key())
            .kind(KIND_TEXT_NOTE)
            .until(Timestamp::from_secs(20_000))
            .limit(20),
        FilterSnapshot::new()
            .hashtag(format!("topic-{}", index % 64))
            .until(Timestamp::from_secs(20_000))
            .limit(20),
    ];
    if index.is_multiple_of(16) {
        filters.push(
            FilterSnapshot::new()
                .until(Timestamp::from_secs(20_000))
                .limit(20),
        );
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
    /// The old profile versions, which the workload replaces by construction.
    replaced: BTreeSet<EventId>,
    /// The events the workload's deletions target, stated by construction, including targets
    /// that arrive after their deletion and are never stored.
    deleted: BTreeSet<EventId>,
}
impl Corpus {
    /// What no broad query returns: replaced versions and deleted events.
    fn hidden(&self) -> BTreeSet<EventId> {
        self.replaced.union(&self.deleted).copied().collect()
    }
}
async fn corpus(keys: &[TestAccount], a: &RelayUrl, b: &RelayUrl) -> Corpus {
    let mut notes = Vec::new();
    for i in 0..3072 {
        notes.push(
            event(
                &keys[i % 32],
                KIND_TEXT_NOTE,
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
            .await,
        );
    }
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
            KIND_TEXT_NOTE,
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
        marker(0).await,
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
        marker(1).await,
    );
    for (slot, record) in signatures.records.iter().enumerate() {
        signatures.added.insert(record.id(), (slot, slot));
    }
    let mut old_profiles = Vec::new();
    let mut new_profiles = Vec::new();
    let mut replacements = Phase::new("replacements", Vec::new(), marker(2).await);
    for index in 0..64 {
        let tags = vec![
            Tag::identifier(index.to_string()),
            Tag::hashtag(format!("topic-{index}")),
        ];
        let old = event(
            &keys[index % 32],
            30000,
            6000 + index as u64,
            "old profile",
            tags.clone(),
        )
        .await;
        let new = event(
            &keys[index % 32],
            30000,
            7000 + index as u64,
            "new profile",
            tags,
        )
        .await;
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
    let mut deleted = BTreeSet::new();
    let mut deletions = Phase::new("deletions", Vec::new(), marker(3).await);
    for index in 0..32 {
        let own = &notes[2048 + index];
        let other = &notes[2048 + 32 + (index + 1) % 32];
        let future = event(
            &keys[index],
            KIND_TEXT_NOTE,
            8100 + index as u64,
            "target arriving after deletion",
            vec![Tag::hashtag(format!("topic-{index}"))],
        )
        .await;
        let deletion = event(
            &keys[index],
            KIND_EVENT_DELETION,
            9000 + index as u64,
            "",
            vec![
                Tag::event(own.id()),
                Tag::event(other.id()),
                Tag::event(future.id()),
            ],
        )
        .await;
        let slot = deletions.records.len();
        deletions.added.insert(deletion.id(), (slot, slot));
        deletions.removed.insert(own.id(), slot);
        deleted.extend([own.id(), future.id()]);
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
            KIND_EVENT_DELETION,
            7500,
            "",
            vec![Tag::coordinate(&old.event.coordinate().unwrap(), None)],
        )
        .await;
        let slot = deletions.records.len();
        deletions.added.insert(deletion.id(), (slot, slot));
        deletions.removed.insert(current.id(), slot);
        deleted.insert(current.id());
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
    let replaced = old_profiles.iter().map(EventWithRelays::id).collect();
    Corpus {
        initial,
        phases,
        old_profiles,
        all,
        replaced,
        deleted,
    }
}

#[tokio::test]
#[ignore = "file-backed full ingestion release measurement; run alone"]
async fn sqlite_ingestion() {
    if cfg!(debug_assertions) {
        panic!("run this diagnostic in release mode");
    }
    let keys: Vec<_> = (1..=32)
        .map(|value| TestAccount::new(&format!("k{value}")))
        .collect();
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    println!(
        "ingestion,observers,phase,inputs,outputs,visible_inputs,submit_ms,visible_drain_ms,physical_drain_ms,physical_minus_visible_ms,worker_queue_max,writer_queue_max,handoff_p50_us,handoff_p99_us,first_visible_p50_us,first_visible_p99_us,last_visible_p50_us,last_visible_p99_us,commit_p50_us,commit_p99_us,write_service_p50_us,write_service_p99_us"
    );
    for count in [128, 1024, 4096] {
        run(count, &keys, &a, &b).await;
    }
}

async fn run(count: usize, keys: &[TestAccount], a: &RelayUrl, b: &RelayUrl) {
    let corpus = Arc::new(corpus(keys, a, b).await);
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
            .write(&[EventChange {
                event: Some(record.clone()),
                ..Default::default()
            }])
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
            filters(index, keys).input(),
            admission(index, a, b),
            true,
            Arc::new(move |change| {
                let phase = active.load(Ordering::Relaxed);
                if phase == usize::MAX {
                    return ObservationAdmission::Accepted;
                }
                let phase = &corpus.phases[phase];
                for event in &change.added_or_updated {
                    let slot = phase
                        .added
                        .get(&event.id)
                        .map(|(first, only_b)| if index % 3 == 2 { *only_b } else { *first })
                        .expect("unexpected workload output");
                    phase.timings[slot].visible();
                }
                for id in &change.removed {
                    let slot = phase
                        .removed
                        .get(id)
                        .copied()
                        .expect("unexpected workload output");
                    phase.timings[slot].visible();
                }
                ObservationAdmission::Accepted
            }),
        ));
    }
    for old in &corpus.old_profiles {
        let active = Arc::clone(&active);
        let corpus = Arc::clone(&corpus);
        views.push(observations.observe(
            FilterSnapshot::new().id(old.id()).limit(0).input(),
            None,
            true,
            Arc::new(move |change| {
                let phase = &corpus.phases[active.load(Ordering::Relaxed)];
                for event in &change.added_or_updated {
                    phase.timings[phase.added[&event.id].0].visible();
                }
                for id in &change.removed {
                    phase.timings[phase.removed[id]].visible();
                }
                ObservationAdmission::Accepted
            }),
        ));
    }
    let (completed, visible) = mpsc::channel();
    let marker_view = observations.observe(
        FilterSnapshot::new()
            .ids(corpus.phases.iter().map(|phase| phase.marker.id()))
            .input(),
        None,
        true,
        Arc::new(move |change| {
            for event in change.added_or_updated {
                completed.send((event.id, Instant::now())).unwrap();
            }
            ObservationAdmission::Accepted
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
    verify(&corpus, &views, count, keys, a, b);
    for (name, filter) in [
        ("id", FilterSnapshot::new().id(corpus.initial[100].id())),
        (
            "author_kind",
            FilterSnapshot::new()
                .author(keys[0].public_key())
                .kind(KIND_TEXT_NOTE)
                .limit(20),
        ),
        ("tag", FilterSnapshot::new().hashtag("topic-0").limit(20)),
        ("kind", FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(20)),
    ] {
        let expected = plain_selection(
            corpus
                .all
                .values()
                .cloned()
                .chain(corpus.phases.iter().map(|p| p.marker.clone()))
                .collect(),
            std::slice::from_ref(&filter),
            None,
            &corpus.hidden(),
        );
        let mut samples = Vec::with_capacity(16);
        for _ in 0..16 {
            let started = Instant::now();
            let result = read(&observations, std::slice::from_ref(&filter), None);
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
    println!("final_rss_kib,{count},{}", rss_kib());
    drop(marker_view);
    drop(views);
    drop(observations);
    drop(events);
    drop(cache);
    drop(sqlite);
    std::fs::remove_file(&path).unwrap();
}

fn verify(
    corpus: &Corpus,
    views: &[Observation],
    count: usize,
    keys: &[TestAccount],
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
                    let candidates = plain_selection(
                        corpus.initial.clone(),
                        &filters,
                        admission.as_ref(),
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
                    plain_selection(candidates, &unlimited, admission.as_ref(), &corpus.hidden())
                        .iter()
                        .map(EventWithRelays::id)
                        .collect::<BTreeSet<_>>()
                })
                .clone()
        } else {
            let old = &corpus.old_profiles[index - count];
            // An exact-ID observation keeps a replaced version.
            [old.id()].into()
        };
        let actual = view
            .inner
            .selection
            .lock()
            .unwrap()
            .memberships()
            .collect::<BTreeSet<_>>();
        assert!(
            actual == expected,
            "observation {index}: actual {}, expected {}, unexpected {:?}, missing {:?}",
            actual.len(),
            expected.len(),
            actual.difference(&expected).take(8).collect::<Vec<_>>(),
            expected.difference(&actual).take(8).collect::<Vec<_>>()
        );
    }
}
