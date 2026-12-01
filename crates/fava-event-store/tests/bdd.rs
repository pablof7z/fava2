mod support;

use cucumber::{World, given, then, when};
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventRank, EventWithRelays};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE,
    PublicKey, RelayUrl, SingleLetterTag, Tag, Tags, Timestamp, compute_id, is_ephemeral,
};
use fava_test_support::TestAccount;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, mpsc};
use std::time::Duration;
use support::{Gated, gated};

const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug)]
struct FailingError;

impl std::fmt::Display for FailingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("simulated backend IO failure")
    }
}

impl std::error::Error for FailingError {}

#[derive(Clone)]
struct FailingBackend;

impl StoreBackend for FailingBackend {
    type Error = FailingError;

    fn write(&self, _change: &EventChange) -> Result<(), Self::Error> {
        Err(FailingError)
    }

    fn stop(
        &self,
        _stopped: &Event,
        _restored: Option<&EventWithRelays>,
        _unmark: &[DeletionTarget],
    ) -> Result<(), Self::Error> {
        Err(FailingError)
    }

    fn read(&self, _filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        Err(FailingError)
    }

    fn latest(&self, _coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        Err(FailingError)
    }

    fn is_deleted(&self, _id: &EventId, _author: &PublicKey) -> Result<bool, Self::Error> {
        Err(FailingError)
    }

    fn count(&self) -> Result<u64, Self::Error> {
        Err(FailingError)
    }
}

struct GatedFixture {
    backend: SqliteStoreBackend,
    cache: EventStore<Gated>,
    started: mpsc::Receiver<()>,
    permit: mpsc::SyncSender<()>,
    done: mpsc::Receiver<()>,
    queued: usize,
}

impl GatedFixture {
    fn new() -> Self {
        let (backend, cache, started, permit, done) = gated(32);
        Self {
            backend,
            cache,
            started,
            permit,
            done,
            queued: 0,
        }
    }

    fn submit_write(&mut self, change: &EventChange) {
        let reaches_backend = change
            .event
            .as_ref()
            .is_some_and(|record| !is_ephemeral(record.event.kind))
            || !change.deletes.is_empty()
            || !change.mark_deleted.is_empty();
        self.cache.write(change);
        if reaches_backend {
            if self.queued == 0 {
                self.started
                    .recv_timeout(TIMEOUT)
                    .expect("the physical writer did not reach the gate");
            }
            self.queued += 1;
        }
    }

    fn submit_stop(
        &mut self,
        stopped: &Event,
        restored: Option<&EventWithRelays>,
        unmark: &[DeletionTarget],
    ) {
        self.cache.stop(stopped, restored, unmark);
        if self.queued == 0 {
            self.started
                .recv_timeout(TIMEOUT)
                .expect("the physical writer did not reach the gate");
        }
        self.queued += 1;
    }

    fn flush_all(&mut self) {
        while self.queued > 0 {
            self.permit.send(()).unwrap();
            self.done
                .recv_timeout(TIMEOUT)
                .expect("the physical writer did not finish");
            self.queued -= 1;
        }
        while self.started.try_recv().is_ok() {}
    }
}

impl Drop for GatedFixture {
    fn drop(&mut self) {
        self.flush_all();
    }
}

enum CacheHarness {
    Sqlite {
        backend: SqliteStoreBackend,
        cache: EventStore<SqliteStoreBackend>,
    },
    Gated(GatedFixture),
    Failing(EventStore<FailingBackend>),
}

impl CacheHarness {
    fn cache(&self) -> &dyn EventCache {
        match self {
            Self::Sqlite { cache, .. } => cache,
            Self::Gated(fixture) => &fixture.cache,
            Self::Failing(cache) => cache,
        }
    }

    fn backend(&self) -> &SqliteStoreBackend {
        match self {
            Self::Sqlite { backend, .. } => backend,
            Self::Gated(fixture) => &fixture.backend,
            Self::Failing(_) => panic!("failing backend has no SQLite store"),
        }
    }

    fn write(&mut self, change: &EventChange) {
        match self {
            Self::Sqlite { cache, .. } => cache.write(change),
            Self::Gated(fixture) => fixture.submit_write(change),
            Self::Failing(cache) => cache.write(change),
        }
    }

    fn stop(
        &mut self,
        stopped: &Event,
        restored: Option<&EventWithRelays>,
        unmark: &[DeletionTarget],
    ) {
        match self {
            Self::Sqlite { cache, .. } => cache.stop(stopped, restored, unmark),
            Self::Gated(fixture) => fixture.submit_stop(stopped, restored, unmark),
            Self::Failing(cache) => cache.stop(stopped, restored, unmark),
        }
    }

    fn flush_all(&mut self) {
        if let Self::Gated(fixture) = self {
            fixture.flush_all();
        }
    }
}

#[derive(Default, World)]
struct W {
    harness: Option<CacheHarness>,
    events: BTreeMap<String, EventWithRelays>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").field("events", &self.events).finish()
    }
}

impl W {
    fn harness(&self) -> &CacheHarness {
        self.harness
            .as_ref()
            .expect("initialize a cache harness first")
    }

    fn harness_mut(&mut self) -> &mut CacheHarness {
        self.harness
            .as_mut()
            .expect("initialize a cache harness first")
    }

    fn event(&self, label: &str) -> &EventWithRelays {
        self.events
            .get(label)
            .unwrap_or_else(|| panic!("unknown event label {label}"))
    }
}

fn parse_relays(csv: &str) -> BTreeSet<RelayUrl> {
    csv.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|url| RelayUrl::parse(url).expect("valid relay URL"))
        .collect()
}

fn coordinate_for(author: &str, kind: u16) -> Coordinate {
    Coordinate {
        kind,
        public_key: TestAccount::new(author).public_key(),
        identifier: String::new(),
    }
}

async fn signed_event(
    author: &str,
    kind: u16,
    content: &str,
    created_at: u64,
    tags: Vec<Tag>,
    relays: BTreeSet<RelayUrl>,
) -> EventWithRelays {
    let account = TestAccount::new(author);
    let pubkey = account.public_key();
    let created_at = Timestamp::from_secs(created_at);
    let tags = Tags::from_list(tags);
    let id = compute_id(&pubkey, &created_at, kind, &tags, content);
    let unsigned = Event {
        id,
        pubkey,
        created_at,
        kind,
        tags,
        content: content.to_owned(),
        sig: None,
    };
    let signed = account.sign(unsigned).await;
    EventWithRelays {
        event: Arc::new(signed),
        relays,
    }
}

fn unsigned_event(
    author: &str,
    kind: u16,
    content: &str,
    created_at: u64,
    tags: Vec<Tag>,
    relays: BTreeSet<RelayUrl>,
) -> EventWithRelays {
    let pubkey = TestAccount::new(author).public_key();
    let created_at = Timestamp::from_secs(created_at);
    let tags = Tags::from_list(tags);
    let id = compute_id(&pubkey, &created_at, kind, &tags, content);
    EventWithRelays {
        event: Arc::new(Event {
            id,
            pubkey,
            created_at,
            kind,
            tags,
            content: content.to_owned(),
            sig: None,
        }),
        relays,
    }
}

fn event_change(record: &EventWithRelays) -> EventChange {
    EventChange {
        event: Some(record.clone()),
        ..Default::default()
    }
}

#[given("physical writes are blocked")]
fn block_writes(w: &mut W) {
    w.harness = Some(CacheHarness::Gated(GatedFixture::new()));
}

#[given("a gated cache")]
fn gated_cache(w: &mut W) {
    w.harness = Some(CacheHarness::Gated(GatedFixture::new()));
}

#[given("a cache")]
fn plain_cache(w: &mut W) {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let cache = EventStore::new(backend.clone());
    w.harness = Some(CacheHarness::Sqlite { backend, cache });
}

#[given("a cache whose physical backend fails all reads")]
fn failing_cache(w: &mut W) {
    w.harness = Some(CacheHarness::Failing(EventStore::new(FailingBackend)));
}

#[given(expr = "a gated cache holding persisted note {word} by {word} at time {int}")]
async fn gated_cache_with_note(w: &mut W, label: String, author: String, at: u64) {
    let mut fixture = GatedFixture::new();
    let note = signed_event(&author, KIND_TEXT_NOTE, &label, at, vec![], BTreeSet::new()).await;
    fixture.submit_write(&event_change(&note));
    fixture.flush_all();
    w.events.insert(label, note);
    w.harness = Some(CacheHarness::Gated(fixture));
}

#[given(
    expr = "a gated cache with persisted profile {word} at time {int}, profile {word} at time {int}, and a deletion event {word} at time {int} marking {word} and {word}'s kind {int} coordinate at cutoff {int}"
)]
#[allow(clippy::too_many_arguments)]
async fn gated_cache_with_persisted_stop_fixture(
    w: &mut W,
    v1_label: String,
    v1_at: u64,
    v2_label: String,
    v2_at: u64,
    del_label: String,
    del_at: u64,
    marked_label: String,
    author: String,
    kind: u16,
    cutoff: u64,
) {
    let mut fixture = GatedFixture::new();
    let v1 = signed_event(&author, kind, &v1_label, v1_at, vec![], BTreeSet::new()).await;
    let v2 = signed_event(&author, kind, &v2_label, v2_at, vec![], BTreeSet::new()).await;
    let coordinate = coordinate_for(&author, kind);
    let deleter = signed_event(
        &author,
        KIND_EVENT_DELETION,
        &del_label,
        del_at,
        vec![Tag::event(v1.id()), Tag::coordinate(&coordinate, None)],
        BTreeSet::new(),
    )
    .await;

    fixture.submit_write(&event_change(&v1));
    fixture.flush_all();
    fixture.submit_write(&event_change(&v2));
    fixture.flush_all();

    let marked_id = if marked_label == v1_label {
        v1.id()
    } else {
        panic!("expected marked label to name {v1_label}, got {marked_label}");
    };
    fixture.submit_write(&EventChange {
        event: Some(deleter.clone()),
        mark_deleted: vec![
            DeletionTarget::Id {
                id: marked_id,
                author: TestAccount::new(&author).public_key(),
            },
            DeletionTarget::Coordinate {
                coordinate,
                before: Timestamp::from_secs(cutoff),
            },
        ],
        ..Default::default()
    });
    fixture.flush_all();

    w.events.insert(v1_label, v1);
    w.events.insert(v2_label, v2);
    w.events.insert(del_label, deleter);
    w.harness = Some(CacheHarness::Gated(fixture));
}

#[given(expr = "a cache storing {int} notes by {word} with creation times {int} through {int}")]
async fn cache_storing_many_notes(w: &mut W, count: u64, author: String, start: u64, end: u64) {
    assert_eq!(end - start + 1, count);
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let cache = EventStore::new(backend.clone());
    for at in start..=end {
        let note = unsigned_event(
            &author,
            KIND_TEXT_NOTE,
            &format!("note-{at}"),
            at,
            vec![],
            BTreeSet::new(),
        );
        cache.write(&event_change(&note));
    }
    w.harness = Some(CacheHarness::Sqlite { backend, cache });
}

#[given(
    expr = "a cache whose backend directly holds expired note {word} at time {int} expiring at {int}, live note {word} at time {int}, and older live note {word} at time {int}"
)]
#[allow(clippy::too_many_arguments)]
async fn backend_holds_expired_and_live_notes(
    w: &mut W,
    expired_label: String,
    expired_at: u64,
    expiration: u64,
    live_label: String,
    live_at: u64,
    older_label: String,
    older_at: u64,
) {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let cache = EventStore::new(backend.clone());
    let lapsed = signed_event(
        "alice",
        KIND_TEXT_NOTE,
        &expired_label,
        expired_at,
        vec![Tag::expiration(Timestamp::from_secs(expiration))],
        BTreeSet::new(),
    )
    .await;
    let live = signed_event(
        "alice",
        KIND_TEXT_NOTE,
        &live_label,
        live_at,
        vec![],
        BTreeSet::new(),
    )
    .await;
    let older = signed_event(
        "alice",
        KIND_TEXT_NOTE,
        &older_label,
        older_at,
        vec![],
        BTreeSet::new(),
    )
    .await;
    for record in [&lapsed, &live, &older] {
        backend.write(&event_change(record)).unwrap();
    }
    w.events.insert(expired_label, lapsed);
    w.events.insert(live_label, live);
    w.events.insert(older_label, older);
    w.harness = Some(CacheHarness::Sqlite { backend, cache });
}

#[when("the cache accepts event A")]
async fn accept_event_a(w: &mut W) {
    let event = EventWithRelays {
        event: Arc::new(TestAccount::new("alice").note("event A", 1).await),
        relays: Default::default(),
    };
    w.harness_mut().write(&event_change(&event));
    w.events.insert("A".to_owned(), event);
}

#[when(expr = "the cache accepts profile {word} by {word} at time {int}")]
async fn accept_profile(w: &mut W, label: String, author: String, at: u64) {
    let profile = signed_event(&author, KIND_METADATA, &label, at, vec![], BTreeSet::new()).await;
    w.harness_mut().write(&event_change(&profile));
    w.events.insert(label, profile);
}

#[when(expr = "the cache accepts superseded profile {word} by {word} at time {int}")]
async fn accept_superseded_profile(w: &mut W, label: String, author: String, at: u64) {
    let profile = signed_event(&author, KIND_METADATA, &label, at, vec![], BTreeSet::new()).await;
    w.harness_mut().write(&EventChange {
        event: Some(profile.clone()),
        superseded: true,
        ..Default::default()
    });
    w.events.insert(label, profile);
}

#[when(
    expr = "the cache accepts a deletion removing profile {word} and marking {word} deleted for {word}"
)]
async fn accept_deletion_for_profile(
    w: &mut W,
    removed_label: String,
    marked_label: String,
    author: String,
) {
    let removed_id = w.event(&removed_label).id();
    let marked_id = w.event(&marked_label).id();
    let deleter = signed_event(
        &author,
        KIND_EVENT_DELETION,
        "delete-profile",
        10,
        vec![Tag::event(marked_id)],
        BTreeSet::new(),
    )
    .await;
    w.harness_mut().write(&EventChange {
        event: Some(deleter),
        deletes: vec![removed_id],
        mark_deleted: vec![DeletionTarget::Id {
            id: marked_id,
            author: TestAccount::new(&author).public_key(),
        }],
        ..Default::default()
    });
}

#[when(
    expr = "the cache stops deletion {word} unmarking {word} and {word}'s kind {int} coordinate at cutoff {int} while writes are blocked"
)]
fn stop_deletion_blocked(
    w: &mut W,
    del_label: String,
    marked_label: String,
    author: String,
    kind: u16,
    cutoff: u64,
) {
    let deleter = w.event(&del_label).event.as_ref().clone();
    let marked_id = w.event(&marked_label).id();
    let unmark = vec![
        DeletionTarget::Id {
            id: marked_id,
            author: TestAccount::new(&author).public_key(),
        },
        DeletionTarget::Coordinate {
            coordinate: coordinate_for(&author, kind),
            before: Timestamp::from_secs(cutoff),
        },
    ];
    w.harness_mut().stop(&deleter, None, &unmark);
}

#[when(expr = "the cache stops profile {word} restoring {word} while writes are blocked")]
fn stop_profile_restoring_blocked(w: &mut W, stopped_label: String, restored_label: String) {
    let stopped = w.event(&stopped_label).event.as_ref().clone();
    let restored = w.event(&restored_label).clone();
    w.harness_mut().stop(&stopped, Some(&restored), &[]);
}

#[when(expr = "the cache stops profile {word} without restoring a version")]
fn stop_profile_without_restoring(w: &mut W, stopped_label: String) {
    let stopped = w.event(&stopped_label).event.as_ref().clone();
    w.harness_mut().stop(&stopped, None, &[]);
}

#[when(
    expr = "the cache receives a change with ephemeral kind {int} event {word} at time {int} and deletes {word}"
)]
async fn receive_ephemeral_with_delete(
    w: &mut W,
    kind: u16,
    ephemeral_label: String,
    at: u64,
    deleted_label: String,
) {
    let ephemeral =
        signed_event("alice", kind, &ephemeral_label, at, vec![], BTreeSet::new()).await;
    let deleted_id = w.event(&deleted_label).id();
    w.harness_mut().write(&EventChange {
        event: Some(ephemeral.clone()),
        deletes: vec![deleted_id],
        ..Default::default()
    });
    w.events.insert(ephemeral_label, ephemeral);
}

#[when(expr = "the cache accepts ephemeral kind {int} event {word} at time {int}")]
async fn accept_ephemeral_event(w: &mut W, kind: u16, label: String, at: u64) {
    let ephemeral = signed_event("alice", kind, &label, at, vec![], BTreeSet::new()).await;
    w.harness_mut().write(&event_change(&ephemeral));
    w.events.insert(label, ephemeral);
}

#[when("all queued physical writes finish")]
fn finish_all_writes(w: &mut W) {
    w.harness_mut().flush_all();
}

#[when(
    expr = "the cache accepts an unsigned copy of note {word} by {word} at time {int} from relay {string}"
)]
fn accept_unsigned_note_from_relay(
    w: &mut W,
    label: String,
    author: String,
    at: u64,
    relay: String,
) {
    let unsigned = unsigned_event(
        &author,
        KIND_TEXT_NOTE,
        &label,
        at,
        vec![],
        parse_relays(&relay),
    );
    w.harness_mut().write(&event_change(&unsigned));
    w.events.insert(label, unsigned);
}

#[when(
    expr = "the cache accepts a signed copy of note {word} by {word} at time {int} from relay {string}"
)]
async fn accept_signed_note_from_relay(
    w: &mut W,
    label: String,
    author: String,
    at: u64,
    relay: String,
) {
    let signed = signed_event(
        &author,
        KIND_TEXT_NOTE,
        &label,
        at,
        vec![],
        parse_relays(&relay),
    )
    .await;
    w.harness_mut().write(&event_change(&signed));
    w.events.insert(label, signed);
}

#[when(expr = "the cache hard-deletes {word}")]
fn hard_delete_event(w: &mut W, label: String) {
    let id = w.event(&label).id();
    w.harness_mut().write(&EventChange {
        deletes: vec![id],
        ..Default::default()
    });
}

#[when(
    expr = "the cache accepts a coordinate deletion cutoff at time {int} removing {word} for {word}'s kind {int} coordinate"
)]
async fn accept_coordinate_deletion_cutoff(
    w: &mut W,
    at: u64,
    removed_label: String,
    author: String,
    kind: u16,
) {
    let coordinate = coordinate_for(&author, kind);
    let removed_id = w.event(&removed_label).id();
    let deleter = signed_event(
        &author,
        KIND_EVENT_DELETION,
        "coord-delete",
        at,
        vec![Tag::coordinate(&coordinate, None)],
        BTreeSet::new(),
    )
    .await;
    w.harness_mut().write(&EventChange {
        event: Some(deleter),
        deletes: vec![removed_id],
        mark_deleted: vec![DeletionTarget::Coordinate {
            coordinate,
            before: Timestamp::from_secs(at),
        }],
        ..Default::default()
    });
}

#[when(expr = "the cache accepts note {word} by {word} at time {int} tagged {string} = {string}")]
async fn accept_tagged_note(
    w: &mut W,
    label: String,
    author: String,
    at: u64,
    tag_name: String,
    tag_value: String,
) {
    let note = signed_event(
        &author,
        KIND_TEXT_NOTE,
        &label,
        at,
        vec![Tag::custom(tag_name, [tag_value])],
        BTreeSet::new(),
    )
    .await;
    w.harness_mut().write(&event_change(&note));
    w.events.insert(label, note);
}

#[when(expr = "the cache accepts note {word} by {word} at time {int} with no confirmed relays")]
async fn accept_note_no_relays(w: &mut W, label: String, author: String, at: u64) {
    let note = signed_event(&author, KIND_TEXT_NOTE, &label, at, vec![], BTreeSet::new()).await;
    w.harness_mut().write(&event_change(&note));
    w.events.insert(label, note);
}

#[when(expr = "intended relays for {word} are set to {string}")]
fn set_intended_relays(w: &mut W, label: String, relays: String) {
    let id = w.event(&label).id();
    w.harness()
        .cache()
        .set_intended_relays(id, parse_relays(&relays));
}

#[when(expr = "intended relays for {word} are cleared")]
fn clear_intended_relays(w: &mut W, label: String) {
    let id = w.event(&label).id();
    w.harness().cache().set_intended_relays(id, BTreeSet::new());
}

#[when(expr = "the cache confirms note {word} on relay {string}")]
fn confirm_note_on_relay(w: &mut W, label: String, relay: String) {
    let mut confirmed = w.event(&label).clone();
    confirmed.relays.extend(parse_relays(&relay));
    w.harness_mut().write(&event_change(&confirmed));
    w.events.insert(label, confirmed);
}

#[when("the cache is reopened on the same physical backend")]
fn reopen_cache_on_same_backend(w: &mut W) {
    let backend = w.harness().backend().clone();
    let cache = EventStore::new(backend.clone());
    w.harness = Some(CacheHarness::Sqlite { backend, cache });
}

#[then("a matching cache query returns event A")]
fn event_a_readable(w: &mut W) {
    let event = w.event("A");
    assert_eq!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new().id(event.id())], None),
        vec![event.clone()]
    );
}

#[then("the physical backend still lacks event A")]
fn event_a_not_written(w: &mut W) {
    let id = w.event("A").id();
    assert!(
        w.harness()
            .backend()
            .read(&[FilterSnapshot::new().id(id)])
            .unwrap()
            .is_empty()
    );
}

#[then(expr = "querying the cache for kind {int} returns empty")]
fn query_kind_empty(w: &mut W, kind: u16) {
    assert!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new().kind(kind)], None)
            .is_empty()
    );
}

#[then(expr = "querying the cache for kind {int} returns only {word}")]
fn query_kind_returns_only(w: &mut W, kind: u16, label: String) {
    let expected = w.event(&label).clone();
    assert_eq!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new().kind(kind)], None),
        vec![expected]
    );
}

#[then(expr = "querying the cache by ID for {word} returns empty")]
fn query_id_empty(w: &mut W, label: String) {
    let id = w.event(&label).id();
    assert!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new().id(id)], None)
            .is_empty()
    );
}

#[then(expr = "querying the cache by ID for {word} returns only {word}")]
fn query_id_returns_only(w: &mut W, query_label: String, expected_label: String) {
    let id = w.event(&query_label).id();
    let expected = w.event(&expected_label).clone();
    assert_eq!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new().id(id)], None),
        vec![expected]
    );
}

#[then(expr = "latest for {word}'s kind {int} coordinate names {word}")]
fn latest_names(w: &mut W, author: String, kind: u16, label: String) {
    let coordinate = coordinate_for(&author, kind);
    let expected = EventRank::of(&w.event(&label).event);
    assert_eq!(
        w.harness().cache().latest(&coordinate).unwrap().latest,
        Some(expected)
    );
}

#[then(expr = "latest for {word}'s kind {int} coordinate names {word} with no deletion cutoff")]
fn latest_names_no_cutoff(w: &mut W, author: String, kind: u16, label: String) {
    let coordinate = coordinate_for(&author, kind);
    let state = w.harness().cache().latest(&coordinate).unwrap();
    assert_eq!(state.latest, Some(EventRank::of(&w.event(&label).event)));
    assert_eq!(state.deleted_before, None);
}

#[then(expr = "is_deleted for {word} and {word} is {word}")]
fn is_deleted_equals(w: &mut W, label: String, author: String, expected: String) {
    let expected: bool = expected.parse().expect("boolean true or false");
    let id = w.event(&label).id();
    let author = TestAccount::new(&author).public_key();
    assert_eq!(w.harness().cache().is_deleted(&id, &author), Some(expected));
}

#[then(
    expr = "the physical backend still lacks {word} and the deletion marker for {word} and {word}"
)]
fn backend_lacks_event_and_marker(w: &mut W, label: String, marked_label: String, author: String) {
    let id = w.event(&label).id();
    let marked_id = w.event(&marked_label).id();
    let author = TestAccount::new(&author).public_key();
    assert!(
        w.harness()
            .backend()
            .read(&[FilterSnapshot::new().id(id)])
            .unwrap()
            .is_empty()
    );
    assert!(
        !w.harness()
            .backend()
            .is_deleted(&marked_id, &author)
            .unwrap()
    );
}

#[then(expr = "versions for {word}'s kind {int} coordinate contain only {word}")]
fn versions_are_single(w: &mut W, author: String, kind: u16, label: String) {
    let coordinate = coordinate_for(&author, kind);
    assert_eq!(
        w.harness().cache().versions(&coordinate).unwrap(),
        vec![w.event(&label).clone()]
    );
}

#[then(
    expr = "the physical backend still names {word} as latest for {word}'s kind {int} coordinate with deletion cutoff {int}"
)]
fn backend_latest_and_cutoff(w: &mut W, label: String, author: String, kind: u16, cutoff: u64) {
    let coordinate = coordinate_for(&author, kind);
    let state = w.harness().backend().latest(&coordinate).unwrap();
    assert_eq!(state.latest, Some(EventRank::of(&w.event(&label).event)));
    assert_eq!(state.deleted_before, Some(Timestamp::from_secs(cutoff)));
}

#[then(expr = "the physical backend still marks {word} deleted for {word}")]
fn backend_marks_deleted(w: &mut W, label: String, author: String) {
    let id = w.event(&label).id();
    let author = TestAccount::new(&author).public_key();
    assert!(w.harness().backend().is_deleted(&id, &author).unwrap());
}

#[then(expr = "the physical backend lacks {word}")]
fn backend_lacks_event(w: &mut W, label: String) {
    let id = w.event(&label).id();
    assert!(
        w.harness()
            .backend()
            .read(&[FilterSnapshot::new().id(id)])
            .unwrap()
            .is_empty()
    );
}

#[then(
    expr = "querying the cache by ID for {word} returns one signed event at time {int} with confirmed relays {string}"
)]
fn query_id_merged_signed_event(w: &mut W, label: String, at: u64, relays: String) {
    let expected = w.event(&label);
    let found = w
        .harness()
        .cache()
        .query(&[FilterSnapshot::new().id(expected.id())], None);
    assert_eq!(found.len(), 1);
    assert!(found[0].event.sig.is_some());
    assert_eq!(found[0].event.sig, expected.event.sig);
    assert_eq!(found[0].event.created_at, Timestamp::from_secs(at));
    assert_eq!(found[0].relays, parse_relays(&relays));
}

fn single_letter(tag_name: &str) -> SingleLetterTag {
    let mut chars = tag_name.chars();
    let letter = chars.next().expect("non-empty tag name");
    assert!(chars.next().is_none(), "expected single-letter tag name");
    SingleLetterTag::from_char(letter).expect("valid single-letter tag")
}

#[then(
    expr = "querying the cache for author {word} and tag {string} = {string} since {int} until {int} returns {word}"
)]
fn query_author_tag_since_until(
    w: &mut W,
    author: String,
    tag_name: String,
    tag_value: String,
    since: u64,
    until: u64,
    expected_label: String,
) {
    let filter = FilterSnapshot::new()
        .author(TestAccount::new(&author).public_key())
        .custom_tag(single_letter(&tag_name), tag_value)
        .since(Timestamp::from_secs(since))
        .until(Timestamp::from_secs(until));
    let expected = w.event(&expected_label).clone();
    assert_eq!(w.harness().cache().query(&[filter], None), vec![expected]);
}

#[then(expr = "querying the cache for tag {string} = {string} returns {word}, {word}")]
fn query_tag_returns_two(
    w: &mut W,
    tag_name: String,
    tag_value: String,
    first_label: String,
    second_label: String,
) {
    let filter = FilterSnapshot::new().custom_tag(single_letter(&tag_name), tag_value);
    let expected = vec![
        w.event(&first_label).clone(),
        w.event(&second_label).clone(),
    ];
    assert_eq!(w.harness().cache().query(&[filter], None), expected);
}

#[then(
    expr = "querying the cache with filters for author {word} since {int} or kind {int} returns {word}, {word}"
)]
fn query_multi_filter_union(
    w: &mut W,
    author: String,
    since: u64,
    kind: u16,
    first_label: String,
    second_label: String,
) {
    let filters = [
        FilterSnapshot::new()
            .author(TestAccount::new(&author).public_key())
            .since(Timestamp::from_secs(since)),
        FilterSnapshot::new().kind(kind),
    ];
    let expected = vec![
        w.event(&first_label).clone(),
        w.event(&second_label).clone(),
    ];
    assert_eq!(w.harness().cache().query(&filters, None), expected);
}

#[then(
    expr = "querying the cache with no explicit limit returns {int} events starting at time {int}"
)]
fn query_default_limit(w: &mut W, count: usize, newest_at: u64) {
    let found = w.harness().cache().query(&[FilterSnapshot::new()], None);
    let times: Vec<u64> = found.iter().map(|r| r.event.created_at.as_secs()).collect();
    let expected: Vec<u64> = (newest_at - count as u64 + 1..=newest_at).rev().collect();
    assert_eq!(times, expected);
}

#[then(
    expr = "querying the cache with explicit limit {int} returns {int} events starting at time {int}"
)]
fn query_explicit_limit_count(w: &mut W, limit: usize, count: usize, newest_at: u64) {
    let found = w
        .harness()
        .cache()
        .query(&[FilterSnapshot::new().limit(limit)], None);
    let times: Vec<u64> = found.iter().map(|r| r.event.created_at.as_secs()).collect();
    let expected: Vec<u64> = (newest_at - count as u64 + 1..=newest_at).rev().collect();
    assert_eq!(times, expected);
}

#[then(expr = "querying the cache with explicit limit {int} returns only {word}")]
fn query_explicit_limit_only(w: &mut W, limit: usize, label: String) {
    let expected = w.event(&label).clone();
    assert_eq!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new().limit(limit)], None),
        vec![expected]
    );
}

#[then(expr = "the physical backend eventually deletes {word}")]
fn backend_eventually_deletes(w: &mut W, label: String) {
    let id = w.event(&label).id();
    for _ in 0..150 {
        if w.harness()
            .backend()
            .read(&[FilterSnapshot::new().id(id)])
            .unwrap()
            .is_empty()
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("expired event {label} remained in the physical backend");
}

#[then(
    expr = "querying the cache without relay restriction returns {word} with empty confirmed relays"
)]
fn query_unrestricted_empty_confirmed(w: &mut W, label: String) {
    let expected = w.event(&label);
    let found = w.harness().cache().query(&[FilterSnapshot::new()], None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id(), expected.id());
    assert!(found[0].relays.is_empty());
}

#[then("querying the cache restricted to no relays returns empty")]
fn query_restricted_no_relays_empty(w: &mut W) {
    let admitted = BTreeSet::new();
    assert!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new()], Some(&admitted))
            .is_empty()
    );
}

#[then(expr = "querying the cache restricted to relays {string} returns empty")]
fn query_restricted_relays_empty(w: &mut W, relays: String) {
    let admitted = parse_relays(&relays);
    assert!(
        w.harness()
            .cache()
            .query(&[FilterSnapshot::new()], Some(&admitted))
            .is_empty()
    );
}

#[then(
    expr = "querying the cache restricted to relays {string} returns {word} with empty confirmed relays"
)]
fn query_restricted_relays_empty_confirmed(w: &mut W, relays: String, label: String) {
    let admitted = parse_relays(&relays);
    let expected = w.event(&label);
    let found = w
        .harness()
        .cache()
        .query(&[FilterSnapshot::new()], Some(&admitted));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id(), expected.id());
    assert!(found[0].relays.is_empty());
}

#[then(
    expr = "querying the cache restricted to relays {string} returns {word} with confirmed relays {string}"
)]
fn query_restricted_relays_with_confirmed(
    w: &mut W,
    admitted_csv: String,
    label: String,
    confirmed_csv: String,
) {
    let admitted = parse_relays(&admitted_csv);
    let expected = w.event(&label);
    let found = w
        .harness()
        .cache()
        .query(&[FilterSnapshot::new()], Some(&admitted));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id(), expected.id());
    assert_eq!(found[0].relays, parse_relays(&confirmed_csv));
}

#[then(expr = "intended relays for {word} are empty")]
fn intended_relays_empty(w: &mut W, label: String) {
    let id = w.event(&label).id();
    assert!(w.harness().cache().intended_relays(&id).is_empty());
}

#[then(expr = "latest for {word}'s kind {int} coordinate is unavailable")]
fn latest_unavailable(w: &mut W, author: String, kind: u16) {
    let coordinate = coordinate_for(&author, kind);
    assert_eq!(w.harness().cache().latest(&coordinate), None);
}

#[then(expr = "versions for {word}'s kind {int} coordinate are unavailable")]
fn versions_unavailable(w: &mut W, author: String, kind: u16) {
    let coordinate = coordinate_for(&author, kind);
    assert_eq!(w.harness().cache().versions(&coordinate), None);
}

#[then(expr = "is_deleted for a probe event and {word} is unavailable")]
fn is_deleted_unavailable(w: &mut W, author: String) {
    let probe = unsigned_event(&author, KIND_TEXT_NOTE, "probe", 1, vec![], BTreeSet::new());
    let author = TestAccount::new(&author).public_key();
    assert_eq!(w.harness().cache().is_deleted(&probe.id(), &author), None);
}

#[then("peeking total stored events is unavailable")]
fn count_unavailable(w: &mut W) {
    assert_eq!(w.harness().cache().count(), None);
}

#[then(expr = "peeking total stored events returns {int}")]
fn count_equals(w: &mut W, expected: u64) {
    assert_eq!(w.harness().cache().count(), Some(expected));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
