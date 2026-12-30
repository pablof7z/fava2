use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{CacheError, EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_events::FavaEvents;
use fava_live::{Live, Value};
use fava_observations::{
    By, FavaObservations, Mapped, Observation, ObservationAdmission, ObservationChange, Seen,
    mapped,
};
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, KIND_TEXT_NOTE, PublicKey,
    RelayUrl, Tag, Timestamp,
};
use fava_test_support::TestAccount;

const TIMEOUT: Duration = Duration::from_secs(5);

fn settle_id() -> EventId {
    EventId::from_byte_array([0; 32])
}

/// Real SQLite-backed cache with a deterministic barrier for `FavaEvents`'s worker.
struct SettlingCache {
    store: EventStore<SqliteStoreBackend>,
    settled: mpsc::Sender<()>,
    settling: Mutex<mpsc::Receiver<()>>,
}

impl SettlingCache {
    fn new() -> Arc<Self> {
        let (settled, settling) = mpsc::channel();
        Arc::new(Self {
            store: EventStore::new(SqliteStoreBackend::open(":memory:").unwrap()),
            settled,
            settling: Mutex::new(settling),
        })
    }

    fn settle(&self, events: &FavaEvents) {
        events.stop_callback()(settle_id());
        self.settling
            .lock()
            .unwrap()
            .recv_timeout(TIMEOUT)
            .expect("fava-events worker did not settle");
    }
}

impl EventCache for SettlingCache {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        if let [filter] = filters
            && filter
                .ids
                .as_ref()
                .is_some_and(|ids| ids.contains(&settle_id()))
        {
            self.settled.send(()).unwrap();
            return Ok(Vec::new());
        }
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
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.store.stop(stopped, unmark);
    }

    fn flush(&self) {
        self.store.flush();
    }
}

type HeldMap = Arc<Mutex<BTreeMap<EventId, Arc<Event>>>>;

struct RecordedObservation {
    handle: Option<Observation>,
    changes: Arc<Mutex<Vec<ObservationChange>>>,
    held: HeldMap,
    live_filters: Option<Value<Vec<FilterSnapshot>>>,
    notify: Arc<tokio::sync::Notify>,
}

struct RecordedMapped {
    _handle: Observation,
    values: Live<BTreeSet<String>>,
    seen: Live<BTreeMap<String, Seen>>,
    saved_revision: Option<u64>,
}

struct Harness {
    cache: Arc<SettlingCache>,
    events: FavaEvents,
    observations: FavaObservations,
}

impl Harness {
    fn new() -> Self {
        let cache = SettlingCache::new();
        let events = FavaEvents::new(cache.clone());
        let observations = FavaObservations::new(events.clone());
        Self {
            cache,
            events,
            observations,
        }
    }

    fn accept(&self, record: EventWithRelays) {
        self.events.accept(record);
        self.cache.settle(&self.events);
    }

    fn intend(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.events.intention_callback()(id, relays);
        self.cache.settle(&self.events);
    }
}

#[derive(Default, World)]
struct W {
    harness: Option<Harness>,
    named: HashMap<String, Arc<Event>>,
    observations: HashMap<String, RecordedObservation>,
    mapped_obs: HashMap<String, RecordedMapped>,
    last_query: Vec<Arc<Event>>,
    event_counter: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("named_count", &self.named.len())
            .field(
                "observations",
                &self.observations.keys().collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl W {
    fn harness(&mut self) -> &Harness {
        self.harness.get_or_insert_with(Harness::new)
    }

    fn account(name: &str) -> TestAccount {
        TestAccount::new(&format!("obs-bdd-{}", name.to_lowercase()))
    }

    fn named_event(&self, label: &str) -> Arc<Event> {
        self.named
            .get(label)
            .unwrap_or_else(|| panic!("unknown event label {label:?}"))
            .clone()
    }

    fn named_id(&self, label: &str) -> EventId {
        self.named_event(label).id
    }

    fn obs(&self, name: &str) -> &RecordedObservation {
        self.observations
            .get(name)
            .unwrap_or_else(|| panic!("unknown observation {name:?}"))
    }

    fn obs_mut(&mut self, name: &str) -> &mut RecordedObservation {
        self.observations
            .get_mut(name)
            .unwrap_or_else(|| panic!("unknown observation {name:?}"))
    }

    fn mapped_entry(&self, name: &str) -> &RecordedMapped {
        self.mapped_obs
            .get(name)
            .unwrap_or_else(|| panic!("unknown mapped observation {name:?}"))
    }

    fn mapped_entry_mut(&mut self, name: &str) -> &mut RecordedMapped {
        self.mapped_obs
            .get_mut(name)
            .unwrap_or_else(|| panic!("unknown mapped observation {name:?}"))
    }

    async fn build_signed(
        author: &str,
        kind: u16,
        at: u64,
        tags: Vec<Tag>,
        content: &str,
    ) -> Arc<Event> {
        let keys = Self::account(author);
        let builder = EventBuilder::new()
            .kind(kind)
            .add_tags(tags)
            .set_content(content)
            .created_at(Timestamp::from_secs(at));
        let finalized = builder.finalize(keys.public_key()).unwrap();
        Arc::new(keys.sign(finalized).await)
    }

    fn open_observation(
        &mut self,
        name: String,
        filters: Live<Vec<FilterSnapshot>>,
        admitted: Option<BTreeSet<RelayUrl>>,
        live_filters: Option<Value<Vec<FilterSnapshot>>>,
    ) {
        let changes = Arc::new(Mutex::new(Vec::<ObservationChange>::new()));
        let held = Arc::new(Mutex::new(BTreeMap::<EventId, Arc<Event>>::new()));
        let notify = Arc::new(tokio::sync::Notify::new());
        let changes_cb = Arc::clone(&changes);
        let held_cb = Arc::clone(&held);
        let notify_cb = Arc::clone(&notify);
        let handle = self.harness().observations.observe(
            filters,
            admitted,
            true,
            Arc::new(move |change| {
                {
                    let mut current = held_cb.lock().unwrap();
                    for id in &change.removed {
                        current.remove(id);
                    }
                    for event in &change.added_or_updated {
                        current.insert(event.id, Arc::clone(event));
                    }
                }
                changes_cb.lock().unwrap().push(change);
                notify_cb.notify_waiters();
                ObservationAdmission::Accepted
            }),
        );
        self.observations.insert(
            name,
            RecordedObservation {
                handle: Some(handle),
                changes,
                held,
                live_filters,
                notify,
            },
        );
    }
}

fn parse_csv(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_kinds(text: &str) -> Vec<u16> {
    parse_csv(text)
        .into_iter()
        .map(|item| item.parse::<u16>().expect("valid kind integer"))
        .collect()
}

fn parse_relays(text: &str) -> BTreeSet<RelayUrl> {
    parse_csv(text)
        .into_iter()
        .map(|url| RelayUrl::parse(&url).expect("valid relay URL"))
        .collect()
}

fn hashtags(event: &Event) -> Vec<String> {
    event
        .tags
        .iter()
        .filter(|tag| tag.as_slice().first().is_some_and(|name| name == "t"))
        .filter_map(|tag| tag.as_slice().get(1).cloned())
        .collect()
}

fn record_of(event: Arc<Event>, relays: BTreeSet<RelayUrl>) -> EventWithRelays {
    EventWithRelays { event, relays }
}

// ---------- Setup & Fixtures ----------

#[given("a fresh fava-observations registry")]
fn fresh_registry(w: &mut W) {
    w.harness();
}

#[given(expr = "{int} stored kind-1 notes exist in fava-events")]
async fn stored_notes(w: &mut W, count: usize) {
    for i in 1..=count {
        let seq = w.event_counter.fetch_add(1, Ordering::Relaxed);
        let event = W::build_signed(
            "alice",
            KIND_TEXT_NOTE,
            i as u64,
            vec![],
            &format!("n-{seq}"),
        )
        .await;
        w.named.insert(format!("stored-{i}"), Arc::clone(&event));
        w.harness().accept(record_of(event, BTreeSet::new()));
    }
}

#[given(expr = "{word}'s kind-1 note {string} exists at time {int}")]
async fn authors_note_exists(w: &mut W, author: String, label: String, at: u64) {
    let event = W::build_signed(&author, KIND_TEXT_NOTE, at, vec![], &label).await;
    w.named.insert(label, Arc::clone(&event));
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[given(expr = "{word}'s kind-{int} event {string} exists at time {int}")]
async fn authors_kind_event_exists(w: &mut W, author: String, kind: u16, label: String, at: u64) {
    let event = W::build_signed(&author, kind, at, vec![], &label).await;
    w.named.insert(label, Arc::clone(&event));
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[given(
    expr = "{word} prepares addressable kind-30000 event {string} at time {int} with hashtag {string}"
)]
async fn prepare_addressable_with_tag(
    w: &mut W,
    author: String,
    label: String,
    at: u64,
    tag: String,
) {
    let tags = vec![
        Tag::parse(["d", "addr"]).unwrap(),
        Tag::parse(["t", &tag]).unwrap(),
    ];
    let event = W::build_signed(&author, 30000, at, tags, &label).await;
    w.named.insert(label, event);
}

#[given(
    expr = "{word} prepares addressable kind-30000 event {string} at time {int} with no hashtag"
)]
async fn prepare_addressable_no_tag(w: &mut W, author: String, label: String, at: u64) {
    let tags = vec![Tag::parse(["d", "addr"]).unwrap()];
    let event = W::build_signed(&author, 30000, at, tags, &label).await;
    w.named.insert(label, event);
}

#[given(expr = "{word}'s kind-1 note {string} with an imminent NIP-40 expiration arrives")]
async fn imminent_expiring_note_arrives(w: &mut W, author: String, label: String) {
    let expires_at = Timestamp::from_secs(Timestamp::now().as_secs() + 1);
    let event = W::build_signed(
        &author,
        KIND_TEXT_NOTE,
        Timestamp::now().as_secs(),
        vec![Tag::expiration(expires_at)],
        &label,
    )
    .await;
    w.named.insert(label, Arc::clone(&event));
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[given(
    expr = "an unsigned copy of {word}'s kind-1 note {string} is stored at time {int} from relay {string}"
)]
async fn unsigned_copy_stored(w: &mut W, author: String, label: String, at: u64, relay: String) {
    let signed = W::build_signed(&author, KIND_TEXT_NOTE, at, vec![], &label).await;
    let mut unsigned = (*signed).clone();
    unsigned.sig = None;
    let relay = RelayUrl::parse(&relay).unwrap();
    w.named.insert(label, signed);
    w.harness().cache.write(&[EventChange {
        event: Some(record_of(Arc::new(unsigned), BTreeSet::from([relay]))),
        ..Default::default()
    }]);
}

#[given(expr = "a mapped hashtag observation {string} on kind {int}")]
fn open_mapped_hashtag_observation(w: &mut W, name: String, kind: u16) {
    let Mapped {
        on_change,
        values,
        seen,
        ..
    } = mapped(hashtags);
    let handle = w.harness().observations.observe(
        Live::fixed(vec![FilterSnapshot::new().kind(kind)]),
        None,
        true,
        on_change,
    );
    w.mapped_obs.insert(
        name,
        RecordedMapped {
            _handle: handle,
            values,
            seen,
            saved_revision: None,
        },
    );
}

// ---------- Opening & Managing Observations ----------

#[given(expr = "I open observation {string} for kind {int}")]
#[when(expr = "I open observation {string} for kind {int}")]
fn open_kind_observation(w: &mut W, name: String, kind: u16) {
    w.open_observation(
        name,
        Live::fixed(vec![FilterSnapshot::new().kind(kind)]),
        None,
        None,
    );
}

#[when(expr = "I open observation {string} for kind {int} with limit {int}")]
fn open_kind_observation_limit(w: &mut W, name: String, kind: u16, limit: usize) {
    w.open_observation(
        name,
        Live::fixed(vec![FilterSnapshot::new().kind(kind).limit(limit)]),
        None,
        None,
    );
}

#[given(expr = "I open observation {string} for exact ID of {string}")]
fn open_exact_id_observation(w: &mut W, name: String, label: String) {
    let id = w.named_id(&label);
    w.open_observation(
        name,
        Live::fixed(vec![FilterSnapshot::new().id(id)]),
        None,
        None,
    );
}

#[given(expr = "I open observation {string} for hashtag {string}")]
fn open_hashtag_observation(w: &mut W, name: String, tag: String) {
    w.open_observation(
        name,
        Live::fixed(vec![FilterSnapshot::new().hashtag(tag)]),
        None,
        None,
    );
}

#[given(expr = "I open observation {string} for kind {int} admitted from relay {string}")]
fn open_relay_scoped_observation(w: &mut W, name: String, kind: u16, relay: String) {
    let admitted = BTreeSet::from([RelayUrl::parse(&relay).unwrap()]);
    w.open_observation(
        name,
        Live::fixed(vec![FilterSnapshot::new().kind(kind)]),
        Some(admitted),
        None,
    );
}

#[when(expr = "I open live-filter observation {string} for kinds {string}")]
fn open_live_filter_observation(w: &mut W, name: String, kinds: String) {
    let filter_value = Value::new(vec![FilterSnapshot::new().kinds(parse_kinds(&kinds))]);
    let live = filter_value.live();
    w.open_observation(name, live, None, Some(filter_value));
}

#[when(expr = "live filter for {string} updates to kinds {string}")]
async fn update_live_filter(w: &mut W, name: String, kinds: String) {
    let target = vec![FilterSnapshot::new().kinds(parse_kinds(&kinds))];
    let delivered = w
        .obs(&name)
        .handle
        .as_ref()
        .expect("observation is open")
        .delivered();
    let mut changes = delivered.changes();
    w.obs(&name)
        .live_filters
        .as_ref()
        .expect("observation has a live filter")
        .set(target.clone())
        .unwrap();
    tokio::time::timeout(TIMEOUT, async {
        while delivered.snapshot().as_deref() != Some(target.as_slice()) {
            changes.changed().await.expect("delivered stays open");
        }
    })
    .await
    .expect("live refilter did not deliver in time");
}

#[when(expr = "I close observation {string}")]
fn close_observation(w: &mut W, name: String) {
    w.obs(&name)
        .handle
        .as_ref()
        .expect("observation is open")
        .close();
}

#[when(expr = "I drop observation {string}")]
fn drop_observation(w: &mut W, name: String) {
    w.obs_mut(&name).handle.take();
}

// ---------- Event Arrivals & Actions ----------

#[when(expr = "a new kind-1 note {string} arrives at time {int}")]
async fn new_note_arrives(w: &mut W, label: String, at: u64) {
    let event = W::build_signed("alice", KIND_TEXT_NOTE, at, vec![], &label).await;
    w.named.insert(label, Arc::clone(&event));
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[when(expr = "{word}'s kind-{int} event {string} arrives at time {int}")]
async fn authors_kind_event_arrives(w: &mut W, author: String, kind: u16, label: String, at: u64) {
    let event = W::build_signed(&author, kind, at, vec![], &label).await;
    w.named.insert(label, Arc::clone(&event));
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[when(expr = "{word}'s kind-1 note {string} arrives at time {int} from relay {string}")]
async fn note_arrives_from_relay(w: &mut W, author: String, label: String, at: u64, relay: String) {
    let event = W::build_signed(&author, KIND_TEXT_NOTE, at, vec![], &label).await;
    let relay = RelayUrl::parse(&relay).unwrap();
    w.named.insert(label, Arc::clone(&event));
    w.harness()
        .accept(record_of(event, BTreeSet::from([relay])));
}

#[when(expr = "{word}'s local kind-1 note {string} arrives at time {int} with no confirmed relays")]
async fn local_note_arrives(w: &mut W, author: String, label: String, at: u64) {
    let event = W::build_signed(&author, KIND_TEXT_NOTE, at, vec![], &label).await;
    w.named.insert(label, Arc::clone(&event));
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[when(expr = "prepared event {string} arrives")]
fn prepared_event_arrives(w: &mut W, label: String) {
    let event = w.named_event(&label);
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[when(expr = "{string} arrives again from relay {string}")]
fn existing_event_arrives_from_relay(w: &mut W, label: String, relay: String) {
    let event = w.named_event(&label);
    let relay = RelayUrl::parse(&relay).unwrap();
    w.harness()
        .accept(record_of(event, BTreeSet::from([relay])));
}

#[when(expr = "the signed copy of {string} arrives from relay {string}")]
fn signed_copy_arrives(w: &mut W, label: String, relay: String) {
    let event = w.named_event(&label);
    let relay = RelayUrl::parse(&relay).unwrap();
    w.harness()
        .accept(record_of(event, BTreeSet::from([relay])));
}

#[when(expr = "publishing intentions for {string} are set to {string}")]
fn set_intentions(w: &mut W, label: String, relays: String) {
    let id = w.named_id(&label);
    w.harness().intend(id, parse_relays(&relays));
}

#[when(expr = "publishing intentions for {string} are cleared")]
fn clear_intentions(w: &mut W, label: String) {
    let id = w.named_id(&label);
    w.harness().intend(id, BTreeSet::new());
}

#[when(expr = "{word} publishes a kind-5 deletion targeting {string} at time {int}")]
async fn publish_deletion(w: &mut W, author: String, target: String, at: u64) {
    let target_id = w.named_id(&target);
    let event = W::build_signed(
        &author,
        KIND_EVENT_DELETION,
        at,
        vec![Tag::parse(["e", &target_id.to_hex()]).unwrap()],
        "delete",
    )
    .await;
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[when(expr = "{string}'s expiration deadline passes without further input")]
async fn expiration_deadline_passes(w: &mut W, label: String) {
    let id = w.named_id(&label);
    let targets: Vec<(HeldMap, Arc<tokio::sync::Notify>)> = w
        .observations
        .values()
        .map(|obs| (Arc::clone(&obs.held), Arc::clone(&obs.notify)))
        .collect();
    tokio::time::timeout(TIMEOUT, async {
        for (held, notify) in &targets {
            while held.lock().unwrap().contains_key(&id) {
                notify.notified().await;
            }
        }
    })
    .await
    .expect("expiration removal did not reach all holding observations");
}

#[when(expr = "I run a one-shot query for kind {int} with limit {int}")]
fn run_one_shot_query(w: &mut W, kind: u16, limit: usize) {
    let filter = FilterSnapshot::new().kind(kind).limit(limit);
    w.last_query = w.harness().observations.query(&[filter], None).unwrap();
}

#[when(expr = "{word} publishes kind-{int} event {string} at time {int} with hashtags {string}")]
async fn publish_tagged_event(
    w: &mut W,
    author: String,
    kind: u16,
    label: String,
    at: u64,
    tags_csv: String,
) {
    let tags = parse_csv(&tags_csv)
        .into_iter()
        .map(|t| Tag::parse(["t", &t]).unwrap())
        .collect();
    let event = W::build_signed(&author, kind, at, tags, &label).await;
    w.named.insert(label, Arc::clone(&event));
    w.harness().accept(record_of(event, BTreeSet::new()));
}

#[when(expr = "I record the values revision of mapped observation {string}")]
fn record_mapped_revision(w: &mut W, name: String) {
    let rev = w.mapped_entry(&name).values.revision();
    w.mapped_entry_mut(&name).saved_revision = Some(rev);
}

// ---------- Assertions ----------

#[then(expr = "observation {string} has received {int} change")]
#[then(expr = "observation {string} has received {int} changes")]
#[then(expr = "observation {string} still has received {int} changes")]
fn assert_change_count(w: &mut W, name: String, expected: usize) {
    let actual = w.obs(&name).changes.lock().unwrap().len();
    assert_eq!(actual, expected, "change count for observation {name:?}");
}

#[then(expr = "observation {string}'s last change added {int} events and removed {int} events")]
fn assert_last_change_counts(w: &mut W, name: String, added: usize, removed: usize) {
    let changes = w.obs(&name).changes.lock().unwrap();
    let last = changes.last().expect("expected at least one change");
    assert_eq!(last.added_or_updated.len(), added);
    assert_eq!(last.removed.len(), removed);
}

#[then(expr = "observation {string}'s last change added only {string} and removed nothing")]
fn assert_last_change_added_only(w: &mut W, name: String, label: String) {
    let id = w.named_id(&label);
    let changes = w.obs(&name).changes.lock().unwrap();
    let last = changes.last().expect("expected at least one change");
    let added: Vec<EventId> = last.added_or_updated.iter().map(|e| e.id).collect();
    let removed: Vec<EventId> = last.removed.iter().copied().collect();
    assert_eq!(added, vec![id]);
    assert!(removed.is_empty(), "expected no removals, got {removed:?}");
}

#[then(expr = "observation {string}'s last change added nothing and removed only {string}")]
fn assert_last_change_removed_only(w: &mut W, name: String, label: String) {
    let id = w.named_id(&label);
    let changes = w.obs(&name).changes.lock().unwrap();
    let last = changes.last().expect("expected at least one change");
    assert!(last.added_or_updated.is_empty());
    let removed: Vec<EventId> = last.removed.iter().copied().collect();
    assert_eq!(removed, vec![id]);
}

#[then(expr = "observation {string}'s last change added only {string} and removed only {string}")]
fn assert_last_change_replaced(
    w: &mut W,
    name: String,
    added_label: String,
    removed_label: String,
) {
    let added_id = w.named_id(&added_label);
    let removed_id = w.named_id(&removed_label);
    let changes = w.obs(&name).changes.lock().unwrap();
    let last = changes.last().expect("expected at least one change");
    let added: Vec<EventId> = last.added_or_updated.iter().map(|e| e.id).collect();
    let removed: Vec<EventId> = last.removed.iter().copied().collect();
    assert_eq!(added, vec![added_id]);
    assert_eq!(removed, vec![removed_id]);
}

#[then(expr = "observation {string}'s last change added only {string} and removed {string}")]
fn assert_last_change_added_and_removed_set(
    w: &mut W,
    name: String,
    added_label: String,
    removed_csv: String,
) {
    let added_id = w.named_id(&added_label);
    let expected_removed: BTreeSet<EventId> = parse_csv(&removed_csv)
        .iter()
        .map(|label| w.named_id(label))
        .collect();
    let changes = w.obs(&name).changes.lock().unwrap();
    let last = changes.last().expect("expected at least one change");
    let added: Vec<EventId> = last.added_or_updated.iter().map(|e| e.id).collect();
    let removed: BTreeSet<EventId> = last.removed.iter().copied().collect();
    assert_eq!(added, vec![added_id]);
    assert_eq!(removed, expected_removed);
}

#[then(expr = "observation {string} holds {int} events")]
fn assert_held_count(w: &mut W, name: String, expected: usize) {
    assert_eq!(w.obs(&name).held.lock().unwrap().len(), expected);
}

#[then(expr = "observation {string} holds {int} events including {string}")]
fn assert_held_count_including(w: &mut W, name: String, expected: usize, label: String) {
    let id = w.named_id(&label);
    let held = w.obs(&name).held.lock().unwrap();
    assert_eq!(held.len(), expected);
    assert!(held.contains_key(&id));
}

#[then(expr = "observation {string} holds nothing")]
fn assert_holds_nothing(w: &mut W, name: String) {
    assert!(w.obs(&name).held.lock().unwrap().is_empty());
}

#[then(expr = "observation {string} holds {string}")]
fn assert_holds_exact_set(w: &mut W, name: String, labels_csv: String) {
    let expected: BTreeSet<EventId> = parse_csv(&labels_csv)
        .iter()
        .map(|label| w.named_id(label))
        .collect();
    let actual: BTreeSet<EventId> = w.obs(&name).held.lock().unwrap().keys().copied().collect();
    assert_eq!(actual, expected);
}

#[then(expr = "observation {string} holds {string} without a signature")]
fn assert_holds_unsigned(w: &mut W, name: String, label: String) {
    let id = w.named_id(&label);
    let held = w.obs(&name).held.lock().unwrap();
    let event = held.get(&id).expect("event should be held");
    assert!(event.sig.is_none());
}

#[then(expr = "observation {string} holds {string} with a signature")]
fn assert_holds_signed(w: &mut W, name: String, label: String) {
    let id = w.named_id(&label);
    let held = w.obs(&name).held.lock().unwrap();
    let event = held.get(&id).expect("event should be held");
    assert!(event.sig.is_some());
}

#[then(expr = "the one-shot query returns events in order {string}")]
fn assert_query_order(w: &mut W, labels_csv: String) {
    let expected: Vec<EventId> = parse_csv(&labels_csv)
        .iter()
        .map(|label| w.named_id(label))
        .collect();
    let actual: Vec<EventId> = w.last_query.iter().map(|event| event.id).collect();
    assert_eq!(actual, expected);
}

#[then(expr = "the open observation count is {int}")]
fn assert_open_count(w: &mut W, expected: usize) {
    assert_eq!(w.harness().observations.open(), expected);
}

#[then(expr = "mapped observation {string} values are {string}")]
fn assert_mapped_values(w: &mut W, name: String, expected_csv: String) {
    let expected: BTreeSet<String> = parse_csv(&expected_csv).into_iter().collect();
    assert_eq!(*w.mapped_entry(&name).values.snapshot(), expected);
}

#[then(expr = "mapped observation {string} values revision is unchanged")]
fn assert_mapped_revision_unchanged(w: &mut W, name: String) {
    let entry = w.mapped_entry(&name);
    let saved = entry
        .saved_revision
        .expect("record values revision before checking");
    assert_eq!(entry.values.revision(), saved);
}

#[then(
    expr = "mapped observation {string} seen for {string} has {int} events with newest {int} and oldest {int}"
)]
#[then(
    expr = "mapped observation {string} seen for {string} has {int} event with newest {int} and oldest {int}"
)]
fn assert_mapped_seen(
    w: &mut W,
    name: String,
    value: String,
    events: usize,
    newest: u64,
    oldest: u64,
) {
    let seen = w.mapped_entry(&name).seen.snapshot();
    assert_eq!(
        seen.get(&value),
        Some(&Seen {
            events,
            newest: Timestamp::from_secs(newest),
            oldest: Timestamp::from_secs(oldest),
        })
    );
}

#[then(expr = "mapped observation {string} ordered by {word} is {string}")]
fn assert_mapped_order(w: &mut W, name: String, by: String, expected_csv: String) {
    let order = match by.as_str() {
        "Count" => By::Count,
        "Newest" => By::Newest,
        "Oldest" => By::Oldest,
        other => panic!("unknown By ordering {other:?}"),
    };
    let seen = w.mapped_entry(&name).seen.snapshot();
    let actual: Vec<String> = order.order(&seen).into_iter().map(|(v, _)| v).collect();
    assert_eq!(actual, parse_csv(&expected_csv));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
