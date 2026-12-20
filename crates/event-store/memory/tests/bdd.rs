use cucumber::{World, given, then, when};
use fava_event_model::{DeletionTarget, EventChange, EventRank, EventWithRelays};
use fava_event_store::StoreBackend;
use fava_event_store_memory::MemoryStoreBackend;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE,
    RelayUrl, SingleLetterTag, Tag, Tags, Timestamp, compute_id,
};
use fava_test_support::TestAccount;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Arc;

#[derive(Default, World)]
struct W {
    backend: Option<MemoryStoreBackend>,
    clone: Option<MemoryStoreBackend>,
    events: BTreeMap<String, EventWithRelays>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").field("events", &self.events).finish()
    }
}

impl W {
    fn backend(&self) -> &MemoryStoreBackend {
        self.backend
            .as_ref()
            .expect("initialize a memory backend first")
    }

    fn clone_handle(&self) -> &MemoryStoreBackend {
        self.clone
            .as_ref()
            .expect("initialize a cloned memory backend first")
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

fn parse_labels(csv: &str) -> Vec<&str> {
    csv.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect()
}

fn coordinate_for(author: &str, kind: u16) -> Coordinate {
    Coordinate {
        kind,
        public_key: TestAccount::new(author).public_key(),
        identifier: String::new(),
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

async fn signed_event(
    author: &str,
    kind: u16,
    content: &str,
    created_at: u64,
    tags: Vec<Tag>,
    relays: BTreeSet<RelayUrl>,
) -> EventWithRelays {
    let account = TestAccount::new(author);
    let unsigned = unsigned_event(author, kind, content, created_at, tags, relays.clone());
    let signed = account.sign(unsigned.event.as_ref().clone()).await;
    EventWithRelays {
        event: Arc::new(signed),
        relays,
    }
}

fn event_change(record: &EventWithRelays) -> EventChange {
    EventChange {
        event: Some(record.clone()),
        ..Default::default()
    }
}

fn record_ids(records: &[EventWithRelays]) -> BTreeSet<EventId> {
    records.iter().map(EventWithRelays::id).collect()
}

#[given(expr = "a memory backend with capacity {int}")]
fn memory_backend_with_capacity(w: &mut W, capacity: usize) {
    w.backend = Some(MemoryStoreBackend::new(
        NonZeroUsize::new(capacity).expect("capacity must be non-zero"),
    ));
}

#[given(expr = "a memory backend with capacity {int} and a cloned handle")]
fn memory_backend_with_clone(w: &mut W, capacity: usize) {
    let backend =
        MemoryStoreBackend::new(NonZeroUsize::new(capacity).expect("capacity must be non-zero"));
    w.clone = Some(backend.clone());
    w.backend = Some(backend);
}

#[when(expr = "the backend writes note {word} by {word} at time {int}")]
async fn backend_writes_note(w: &mut W, label: String, author: String, at: u64) {
    let note = signed_event(&author, KIND_TEXT_NOTE, &label, at, vec![], BTreeSet::new()).await;
    w.backend().write(&[event_change(&note)]).unwrap();
    w.events.insert(label, note);
}

#[when(expr = "the clone writes note {word} by {word} at time {int}")]
async fn clone_writes_note(w: &mut W, label: String, author: String, at: u64) {
    let note = signed_event(&author, KIND_TEXT_NOTE, &label, at, vec![], BTreeSet::new()).await;
    w.clone_handle().write(&[event_change(&note)]).unwrap();
    w.events.insert(label, note);
}

#[when(expr = "the backend writes note {word} by {word} at time {int} tagged {string} = {string}")]
async fn backend_writes_tagged_note(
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
    w.backend().write(&[event_change(&note)]).unwrap();
    w.events.insert(label, note);
}

#[when(expr = "the backend writes profile {word} by {word} at time {int}")]
async fn backend_writes_profile(w: &mut W, label: String, author: String, at: u64) {
    let profile = signed_event(&author, KIND_METADATA, &label, at, vec![], BTreeSet::new()).await;
    w.backend().write(&[event_change(&profile)]).unwrap();
    w.events.insert(label, profile);
}

#[when(expr = "the backend writes superseded profile {word} by {word} at time {int}")]
async fn backend_writes_superseded_profile(w: &mut W, label: String, author: String, at: u64) {
    let profile = signed_event(&author, KIND_METADATA, &label, at, vec![], BTreeSet::new()).await;
    w.backend()
        .write(&[EventChange {
            event: Some(profile.clone()),
            superseded: true,
            ..Default::default()
        }])
        .unwrap();
    w.events.insert(label, profile);
}

#[when(
    expr = "the backend writes an unsigned copy of note {word} by {word} at time {int} from relay {string}"
)]
fn backend_writes_unsigned_note(w: &mut W, label: String, author: String, at: u64, relay: String) {
    let note = unsigned_event(
        &author,
        KIND_TEXT_NOTE,
        &label,
        at,
        vec![],
        parse_relays(&relay),
    );
    w.backend().write(&[event_change(&note)]).unwrap();
    w.events.insert(label, note);
}

#[when(
    expr = "the backend writes a signed copy of note {word} by {word} at time {int} from relay {string}"
)]
async fn backend_writes_signed_note(
    w: &mut W,
    label: String,
    author: String,
    at: u64,
    relay: String,
) {
    let note = signed_event(
        &author,
        KIND_TEXT_NOTE,
        &label,
        at,
        vec![],
        parse_relays(&relay),
    )
    .await;
    w.backend().write(&[event_change(&note)]).unwrap();
    w.events.insert(label, note);
}

#[when(
    expr = "the backend writes deletion {word} by {word} at time {int} marking note {word} by {word} deleted"
)]
async fn backend_writes_id_deletion(
    w: &mut W,
    del_label: String,
    author: String,
    at: u64,
    target_label: String,
    target_author: String,
) {
    let target = signed_event(
        &target_author,
        KIND_TEXT_NOTE,
        &target_label,
        1,
        vec![],
        BTreeSet::new(),
    )
    .await;
    let deleter = signed_event(
        &author,
        KIND_EVENT_DELETION,
        &del_label,
        at,
        vec![Tag::event(target.id())],
        BTreeSet::new(),
    )
    .await;
    w.backend()
        .write(&[EventChange {
            event: Some(deleter.clone()),
            mark_deleted: vec![DeletionTarget::Id {
                id: target.id(),
                author: TestAccount::new(&author).public_key(),
            }],
            ..Default::default()
        }])
        .unwrap();
    w.events.insert(target_label, target);
    w.events.insert(del_label, deleter);
}

#[allow(clippy::too_many_arguments)]
#[when(
    expr = "the backend writes deletion {word} by {word} at time {int} deleting {word} and marking {word} deleted for {word} and {word}'s kind {int} coordinate at cutoff {int}"
)]
async fn backend_writes_delete_and_markers(
    w: &mut W,
    del_label: String,
    author: String,
    at: u64,
    deleted_label: String,
    marked_label: String,
    marker_author: String,
    coord_author: String,
    kind: u16,
    cutoff: u64,
) {
    let deleted_id = w.event(&deleted_label).id();
    let marked_id = w.event(&marked_label).id();
    let coordinate = coordinate_for(&coord_author, kind);
    let deleter = signed_event(
        &author,
        KIND_EVENT_DELETION,
        &del_label,
        at,
        vec![Tag::event(marked_id), Tag::coordinate(&coordinate, None)],
        BTreeSet::new(),
    )
    .await;
    w.backend()
        .write(&[EventChange {
            event: Some(deleter.clone()),
            deletes: vec![deleted_id],
            mark_deleted: vec![
                DeletionTarget::Id {
                    id: marked_id,
                    author: TestAccount::new(&marker_author).public_key(),
                },
                DeletionTarget::Coordinate {
                    coordinate,
                    before: Timestamp::from_secs(cutoff),
                },
            ],
            ..Default::default()
        }])
        .unwrap();
    w.events.insert(del_label, deleter);
}

#[allow(clippy::too_many_arguments)]
#[when(
    expr = "the backend writes deletion {word} by {word} at time {int} marking {word} deleted for {word} and {word}'s kind {int} coordinate at cutoff {int}"
)]
async fn backend_writes_markers_only(
    w: &mut W,
    del_label: String,
    author: String,
    at: u64,
    marked_label: String,
    marker_author: String,
    coord_author: String,
    kind: u16,
    cutoff: u64,
) {
    let marked_id = w.event(&marked_label).id();
    let coordinate = coordinate_for(&coord_author, kind);
    let deleter = signed_event(
        &author,
        KIND_EVENT_DELETION,
        &del_label,
        at,
        vec![Tag::event(marked_id), Tag::coordinate(&coordinate, None)],
        BTreeSet::new(),
    )
    .await;
    w.backend()
        .write(&[EventChange {
            event: Some(deleter.clone()),
            mark_deleted: vec![
                DeletionTarget::Id {
                    id: marked_id,
                    author: TestAccount::new(&marker_author).public_key(),
                },
                DeletionTarget::Coordinate {
                    coordinate,
                    before: Timestamp::from_secs(cutoff),
                },
            ],
            ..Default::default()
        }])
        .unwrap();
    w.events.insert(del_label, deleter);
}

#[when(expr = "the backend reads note {word} by ID")]
fn backend_reads_note_by_id(w: &mut W, label: String) {
    let expected = w.event(&label).clone();
    let found = w
        .backend()
        .read(&[FilterSnapshot::new().id(expected.id())])
        .unwrap();
    assert_eq!(found, vec![expected]);
}

#[when(expr = "the clone reads note {word} by ID")]
fn clone_reads_note_by_id(w: &mut W, label: String) {
    let expected = w.event(&label).clone();
    let found = w
        .clone_handle()
        .read(&[FilterSnapshot::new().id(expected.id())])
        .unwrap();
    assert_eq!(found, vec![expected]);
}

#[when(
    expr = "the backend stops {word} unmarking {word} for {word} and {word}'s kind {int} coordinate at cutoff {int}"
)]
fn backend_stops_with_id_and_coord_unmark(
    w: &mut W,
    stopped_label: String,
    marked_label: String,
    marker_author: String,
    coord_author: String,
    kind: u16,
    cutoff: u64,
) {
    let stopped = w.event(&stopped_label).event.as_ref().clone();
    let marked_id = w.event(&marked_label).id();
    let unmark = vec![
        DeletionTarget::Id {
            id: marked_id,
            author: TestAccount::new(&marker_author).public_key(),
        },
        DeletionTarget::Coordinate {
            coordinate: coordinate_for(&coord_author, kind),
            before: Timestamp::from_secs(cutoff),
        },
    ];
    w.backend().stop(&stopped, &unmark).unwrap();
}

#[when(expr = "the backend stops {word} unmarking {word}'s kind {int} coordinate at cutoff {int}")]
fn backend_stops_with_coord_unmark(
    w: &mut W,
    stopped_label: String,
    coord_author: String,
    kind: u16,
    cutoff: u64,
) {
    let stopped = w.event(&stopped_label).event.as_ref().clone();
    let unmark = vec![DeletionTarget::Coordinate {
        coordinate: coordinate_for(&coord_author, kind),
        before: Timestamp::from_secs(cutoff),
    }];
    w.backend().stop(&stopped, &unmark).unwrap();
}

#[when(expr = "the backend stops {word}")]
fn backend_stops(w: &mut W, stopped_label: String) {
    let stopped = w.event(&stopped_label).event.as_ref().clone();
    w.backend().stop(&stopped, &[]).unwrap();
}

#[then(expr = "reading by ID for {word} returns empty")]
fn reading_id_returns_empty(w: &mut W, label: String) {
    let id = w.event(&label).id();
    assert!(
        w.backend()
            .read(&[FilterSnapshot::new().id(id)])
            .unwrap()
            .is_empty()
    );
}

#[then(expr = "reading by ID for {word} returns only {word}")]
fn reading_id_returns_only(w: &mut W, query_label: String, expected_label: String) {
    let id = w.event(&query_label).id();
    let expected = w.event(&expected_label).clone();
    assert_eq!(
        w.backend().read(&[FilterSnapshot::new().id(id)]).unwrap(),
        vec![expected]
    );
}

#[then(expr = "the backend count is {int}")]
fn backend_count_is(w: &mut W, expected: u64) {
    assert_eq!(w.backend().count().unwrap(), expected);
}

#[then(expr = "the clone count is {int}")]
fn clone_count_is(w: &mut W, expected: u64) {
    assert_eq!(w.clone_handle().count().unwrap(), expected);
}

#[then(expr = "is_deleted for {word} and {word} is true")]
fn is_deleted_true(w: &mut W, label: String, author: String) {
    let id = w.event(&label).id();
    let pubkey = TestAccount::new(&author).public_key();
    assert!(w.backend().is_deleted(&id, &pubkey).unwrap());
}

#[then(expr = "is_deleted for {word} and {word} is false")]
fn is_deleted_false(w: &mut W, label: String, author: String) {
    let id = w.event(&label).id();
    let pubkey = TestAccount::new(&author).public_key();
    assert!(!w.backend().is_deleted(&id, &pubkey).unwrap());
}

#[allow(clippy::too_many_arguments)]
#[then(
    regex = r#"^reading notes by (\w+) tagged "([^"]+)" = "([^"]+)" from time (\d+) to (\d+) with limit (\d+) returns set ([A-Za-z0-9_, ]+)$"#
)]
fn read_notes_by_author_tag_time_limit(
    w: &mut W,
    author: String,
    tag_name: String,
    tag_value: String,
    since: u64,
    until: u64,
    limit: usize,
    expected_csv: String,
) {
    let letter = SingleLetterTag::from_char(
        tag_name
            .chars()
            .next()
            .expect("tag name must be a single letter"),
    )
    .expect("valid single-letter tag");
    let filter = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .author(TestAccount::new(&author).public_key())
        .custom_tag(letter, tag_value)
        .since(Timestamp::from_secs(since))
        .until(Timestamp::from_secs(until))
        .limit(limit);
    let actual = record_ids(&w.backend().read(&[filter]).unwrap());
    let expected: BTreeSet<EventId> = parse_labels(&expected_csv)
        .into_iter()
        .map(|label| w.event(label).id())
        .collect();
    assert_eq!(actual, expected);
}

#[then(expr = "reading with limit {int} returns empty")]
fn reading_with_limit_returns_empty(w: &mut W, limit: usize) {
    assert!(
        w.backend()
            .read(&[FilterSnapshot::new().limit(limit)])
            .unwrap()
            .is_empty()
    );
}

#[then(
    regex = r#"^reading the union of kind (\d+) and note (\w+) by ID returns set ([A-Za-z0-9_, ]+)$"#
)]
fn reading_union_kind_and_id(w: &mut W, kind: u16, id_label: String, expected_csv: String) {
    let id = w.event(&id_label).id();
    let actual = record_ids(
        &w.backend()
            .read(&[
                FilterSnapshot::new().kind(kind),
                FilterSnapshot::new().id(id),
            ])
            .unwrap(),
    );
    let expected: BTreeSet<EventId> = parse_labels(&expected_csv)
        .into_iter()
        .map(|label| w.event(label).id())
        .collect();
    assert_eq!(actual, expected);
}

#[then(
    expr = "reading by ID for {word} returns one signed event at time {int} with relays {string}"
)]
fn reading_merged_signed_event(w: &mut W, label: String, at: u64, relays_csv: String) {
    let id = w.event(&label).id();
    let records = w.backend().read(&[FilterSnapshot::new().id(id)]).unwrap();
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(record.id(), id);
    assert!(record.event.sig.is_some(), "expected signed event");
    assert_eq!(record.event.created_at, Timestamp::from_secs(at));
    assert_eq!(record.relays, parse_relays(&relays_csv));
}

#[then(expr = "latest for {word}'s kind {int} coordinate is {word} with no deletion cutoff")]
fn latest_is_with_no_cutoff(w: &mut W, author: String, kind: u16, expected_label: String) {
    let state = w.backend().latest(&coordinate_for(&author, kind)).unwrap();
    assert_eq!(
        state.latest,
        Some(EventRank::of(&w.event(&expected_label).event))
    );
    assert_eq!(state.deleted_before, None);
}

#[then(
    expr = "latest for {word}'s kind {int} coordinate has no latest event and no deletion cutoff"
)]
fn latest_is_empty_with_no_cutoff(w: &mut W, author: String, kind: u16) {
    let state = w.backend().latest(&coordinate_for(&author, kind)).unwrap();
    assert_eq!(state.latest, None);
    assert_eq!(state.deleted_before, None);
}

#[then(expr = "latest for {word}'s kind {int} coordinate is {word} with deletion cutoff {int}")]
fn latest_is_with_cutoff(
    w: &mut W,
    author: String,
    kind: u16,
    expected_label: String,
    cutoff: u64,
) {
    let state = w.backend().latest(&coordinate_for(&author, kind)).unwrap();
    assert_eq!(
        state.latest,
        Some(EventRank::of(&w.event(&expected_label).event))
    );
    assert_eq!(state.deleted_before, Some(Timestamp::from_secs(cutoff)));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
