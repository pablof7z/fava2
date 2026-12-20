use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventRank, EventWithRelays};
use fava_event_store::StoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE,
    PublicKey, RelayUrl, SingleLetterTag, Tag, Timestamp,
};
use fava_test_support::TestAccount;

const KIND_LONG_FORM: u16 = 30023;

/// Isolated temporary directory for a single scenario's SQLite database and WAL sidecars.
struct TempDbDir {
    dir: PathBuf,
}

impl TempDbDir {
    fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fava-event-store-sqlite-bdd-{}-{nanos}-{id}",
            std::process::id(),
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir for sqlite bdd");
        Self { dir }
    }

    fn db_path(&self) -> PathBuf {
        self.dir.join("cache.sqlite")
    }
}

impl Drop for TempDbDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl std::fmt::Debug for TempDbDir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TempDbDir").field("dir", &self.dir).finish()
    }
}

/// Scenario world holding the file-backed SQLite store, named events, and last read results.
///
/// `backend` is declared before `temp_dir` so Rust drops the SQLite connections before removing
/// the temporary directory.
#[derive(Default, World)]
struct W {
    backend: Option<SqliteStoreBackend>,
    temp_dir: Option<TempDbDir>,
    accounts: BTreeMap<String, TestAccount>,
    events: BTreeMap<String, Event>,
    signed_versions: BTreeMap<String, Event>,
    last_read: Vec<EventWithRelays>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("temp_dir", &self.temp_dir)
            .field("events", &self.events.keys().collect::<Vec<_>>())
            .field("last_read_len", &self.last_read.len())
            .finish()
    }
}

impl W {
    fn backend(&self) -> &SqliteStoreBackend {
        self.backend.as_ref().expect("open the SQLite store first")
    }

    fn account(&mut self, name: &str) -> &TestAccount {
        self.accounts
            .entry(name.to_owned())
            .or_insert_with(|| TestAccount::new(name))
    }

    fn pubkey(&mut self, name: &str) -> PublicKey {
        self.account(name).public_key()
    }

    fn event(&self, label: &str) -> &Event {
        self.events
            .get(label)
            .unwrap_or_else(|| panic!("unknown event label {label}"))
    }

    fn resolve(&mut self, text: &str) -> String {
        let mut resolved = String::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let end = start + rest[start..].find('}').expect("unclosed {");
            resolved.push_str(&rest[..start]);
            let name = &rest[start + 1..end];
            resolved.push_str(&self.pubkey(name).to_hex());
            rest = &rest[end + 1..];
        }
        resolved.push_str(rest);
        resolved
    }

    fn table_tags(&mut self, step: &Step) -> Vec<Tag> {
        step.table
            .as_ref()
            .expect("the step needs a table")
            .rows
            .iter()
            .map(|row| {
                let [cell] = row.as_slice() else {
                    panic!("a tag table has one JSON array per row");
                };
                let values: Vec<String> =
                    serde_json::from_str(&self.resolve(cell)).expect("a tag is a JSON array");
                Tag::parse(values).expect("valid tag")
            })
            .collect()
    }

    fn expected_ids(&self, csv: &str) -> BTreeSet<EventId> {
        csv.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|label| self.event(label).id)
            .collect()
    }
}

fn parse_relays(csv: &str) -> BTreeSet<RelayUrl> {
    csv.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|url| RelayUrl::parse(url).expect("valid relay URL"))
        .collect()
}

fn record_ids(records: &[EventWithRelays]) -> BTreeSet<EventId> {
    records.iter().map(EventWithRelays::id).collect()
}

fn find_returned<'a>(w: &'a W, label: &str) -> &'a EventWithRelays {
    let id = w.event(label).id;
    w.last_read
        .iter()
        .find(|record| record.id() == id)
        .unwrap_or_else(|| panic!("expected event {label} ({id}) in last read"))
}

async fn build_signed(
    w: &mut W,
    author: &str,
    kind: u16,
    created_at: u64,
    content: String,
    tags: Vec<Tag>,
) -> Event {
    let account = w.account(author);
    let unsigned = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(created_at))
        .set_content(content)
        .add_tags(tags)
        .finalize(account.public_key())
        .expect("finalize event");
    account.sign(unsigned).await
}

fn write_event(w: &W, event: Event, relays: BTreeSet<RelayUrl>, superseded: bool) {
    w.backend()
        .write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(event),
                relays,
            }),
            superseded,
            ..Default::default()
        }])
        .expect("write event to sqlite backend");
}

#[given("an open file-backed SQLite store")]
fn open_file_backed_store(w: &mut W) {
    let temp_dir = TempDbDir::new();
    let backend = SqliteStoreBackend::open(temp_dir.db_path()).expect("open sqlite backend");
    w.backend = Some(backend);
    w.temp_dir = Some(temp_dir);
}

#[when("the SQLite store is reopened")]
fn reopen_store(w: &mut W) {
    w.backend = None;
    let path = w
        .temp_dir
        .as_ref()
        .expect("open the SQLite store first")
        .db_path();
    w.backend = Some(SqliteStoreBackend::open(path).expect("reopen sqlite backend"));
}

#[when(
    expr = "signed note {string} by {word} at creation time {int} with content {string} and relays {string} and tags is written"
)]
async fn write_signed_note_with_relays_and_tags(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
    relays: String,
    step: &Step,
) {
    let tags = w.table_tags(step);
    let event = build_signed(w, &author, KIND_TEXT_NOTE, seconds, content, tags).await;
    w.events.insert(label, event.clone());
    write_event(w, event, parse_relays(&relays), false);
}

#[when(
    expr = "signed note {string} by {word} at creation time {int} with content {string} is written"
)]
async fn write_signed_note(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
) {
    let event = build_signed(w, &author, KIND_TEXT_NOTE, seconds, content, Vec::new()).await;
    w.events.insert(label, event.clone());
    write_event(w, event, BTreeSet::new(), false);
}

#[when(
    expr = "signed note {string} by {word} at creation time {int} with content {string} and tags is written"
)]
async fn write_signed_note_with_tags(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
    step: &Step,
) {
    let tags = w.table_tags(step);
    let event = build_signed(w, &author, KIND_TEXT_NOTE, seconds, content, tags).await;
    w.events.insert(label, event.clone());
    write_event(w, event, BTreeSet::new(), false);
}

#[when(
    expr = "signed profile {string} by {word} at creation time {int} with content {string} and tags is written"
)]
async fn write_signed_profile_with_tags(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
    step: &Step,
) {
    let tags = w.table_tags(step);
    let event = build_signed(w, &author, KIND_METADATA, seconds, content, tags).await;
    w.events.insert(label, event.clone());
    write_event(w, event, BTreeSet::new(), false);
}

#[when(
    expr = "signed note {string} by {word} at creation time {int} with content {string} and hashtag {string} is written"
)]
async fn write_signed_note_with_hashtag(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
    hashtag: String,
) {
    let event = build_signed(
        w,
        &author,
        KIND_TEXT_NOTE,
        seconds,
        content,
        vec![Tag::hashtag(hashtag)],
    )
    .await;
    w.events.insert(label, event.clone());
    write_event(w, event, BTreeSet::new(), false);
}

#[when(
    expr = "signed note {string} by {word} at creation time {int} with content {string} and relays {string} is written"
)]
async fn write_signed_note_with_relays(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
    relays: String,
) {
    let event = build_signed(w, &author, KIND_TEXT_NOTE, seconds, content, Vec::new()).await;
    w.events.insert(label, event.clone());
    write_event(w, event, parse_relays(&relays), false);
}

#[when(
    expr = "unsigned note {string} by {word} at creation time {int} with content {string} and relays {string} is written"
)]
async fn write_unsigned_note_with_relays(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
    relays: String,
) {
    let signed = build_signed(w, &author, KIND_TEXT_NOTE, seconds, content, Vec::new()).await;
    let mut unsigned = signed.clone();
    unsigned.sig = None;
    w.signed_versions.insert(label.clone(), signed);
    w.events.insert(label, unsigned.clone());
    write_event(w, unsigned, parse_relays(&relays), false);
}

#[when(expr = "the same event {string} is written again with relays {string}")]
fn write_same_event_again(w: &mut W, label: String, relays: String) {
    let event = w.event(&label).clone();
    write_event(w, event, parse_relays(&relays), false);
}

#[when(expr = "the signed version of {string} is written with relays {string}")]
fn write_signed_version(w: &mut W, label: String, relays: String) {
    let signed = w
        .signed_versions
        .get(&label)
        .unwrap_or_else(|| panic!("missing signed version for {label}"))
        .clone();
    write_event(w, signed, parse_relays(&relays), false);
}

#[when(expr = "the unsigned version of {string} is written again with relays {string}")]
fn write_unsigned_version_again(w: &mut W, label: String, relays: String) {
    let mut event = w.event(&label).clone();
    event.sig = None;
    write_event(w, event, parse_relays(&relays), false);
}

#[when(
    expr = "signed profile {string} by {word} at creation time {int} with content {string} is written"
)]
async fn write_signed_profile(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    content: String,
) {
    let event = build_signed(w, &author, KIND_METADATA, seconds, content, Vec::new()).await;
    w.events.insert(label, event.clone());
    write_event(w, event, BTreeSet::new(), false);
}

#[when(
    expr = "signed article {string} by {word} with identifier {string} at creation time {int} is written"
)]
async fn write_signed_article(
    w: &mut W,
    label: String,
    author: String,
    identifier: String,
    seconds: u64,
) {
    let event = build_signed(
        w,
        &author,
        KIND_LONG_FORM,
        seconds,
        format!("article:{identifier}:{seconds}"),
        vec![Tag::identifier(identifier)],
    )
    .await;
    w.events.insert(label, event.clone());
    write_event(w, event, BTreeSet::new(), false);
}

#[when(
    expr = "superseded signed article {string} by {word} with identifier {string} at creation time {int} is written"
)]
async fn write_superseded_article(
    w: &mut W,
    label: String,
    author: String,
    identifier: String,
    seconds: u64,
) {
    let event = build_signed(
        w,
        &author,
        KIND_LONG_FORM,
        seconds,
        format!("article:{identifier}:{seconds}"),
        vec![Tag::identifier(identifier)],
    )
    .await;
    w.events.insert(label, event.clone());
    write_event(w, event, BTreeSet::new(), true);
}

#[when(expr = "a change hard-deletes {string}")]
fn hard_delete_event(w: &mut W, label: String) {
    let id = w.event(&label).id;
    w.backend()
        .write(&[EventChange {
            deletes: vec![id],
            ..Default::default()
        }])
        .expect("hard delete event");
}

#[when(
    expr = "a deletion change removes {string}, marks {string} deleted for {word}, and sets profile deletion cutoff {int} for {word}"
)]
fn deletion_change_with_markers(
    w: &mut W,
    remove_label: String,
    mark_label: String,
    mark_author: String,
    cutoff: u64,
    coord_author: String,
) {
    let remove_id = w.event(&remove_label).id;
    let mark_id = w.event(&mark_label).id;
    let mark_pk = w.pubkey(&mark_author);
    let coord_pk = w.pubkey(&coord_author);
    let coordinate = Coordinate::new(KIND_METADATA, coord_pk);
    w.backend()
        .write(&[EventChange {
            deletes: vec![remove_id],
            mark_deleted: vec![
                DeletionTarget::Id {
                    id: mark_id,
                    author: mark_pk,
                },
                DeletionTarget::Coordinate {
                    coordinate,
                    before: Timestamp::from_secs(cutoff),
                },
            ],
            ..Default::default()
        }])
        .expect("write deletion change");
}

#[when(expr = "a marker-only change sets profile deletion cutoff {int} for {word}")]
fn marker_only_profile_cutoff(w: &mut W, cutoff: u64, author: String) {
    let pk = w.pubkey(&author);
    let coordinate = Coordinate::new(KIND_METADATA, pk);
    w.backend()
        .write(&[EventChange {
            mark_deleted: vec![DeletionTarget::Coordinate {
                coordinate,
                before: Timestamp::from_secs(cutoff),
            }],
            ..Default::default()
        }])
        .expect("write marker-only change");
}

#[when(
    expr = "signed deletion event {string} by {word} at creation time {int} marks {string} deleted and sets profile deletion cutoff {int}"
)]
async fn write_deletion_event_with_markers(
    w: &mut W,
    label: String,
    author: String,
    seconds: u64,
    target_label: String,
    cutoff: u64,
) {
    let target_id = w.event(&target_label).id;
    let pk = w.pubkey(&author);
    let coordinate = Coordinate::new(KIND_METADATA, pk);
    let deletion = build_signed(
        w,
        &author,
        KIND_EVENT_DELETION,
        seconds,
        String::new(),
        vec![Tag::event(target_id), Tag::coordinate(&coordinate, None)],
    )
    .await;
    w.events.insert(label, deletion.clone());
    w.backend()
        .write(&[EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(deletion),
                relays: BTreeSet::new(),
            }),
            mark_deleted: vec![
                DeletionTarget::Id {
                    id: target_id,
                    author: pk,
                },
                DeletionTarget::Coordinate {
                    coordinate,
                    before: Timestamp::from_secs(cutoff),
                },
            ],
            ..Default::default()
        }])
        .expect("write deletion event with markers");
}

#[when(expr = "stopping {string} attempts to unmark profile deletion cutoff {int} for {word}")]
fn stop_with_mismatched_cutoff(w: &mut W, label: String, cutoff: u64, author: String) {
    let stopped = w.event(&label).clone();
    let pk = w.pubkey(&author);
    let target = DeletionTarget::Coordinate {
        coordinate: Coordinate::new(KIND_METADATA, pk),
        before: Timestamp::from_secs(cutoff),
    };
    w.backend().stop(&stopped, &[target]).expect("stop event");
}

#[when(
    expr = "stopping {string} unmarks {string} for {word} and profile deletion cutoff {int} for {word}"
)]
fn stop_with_matching_markers(
    w: &mut W,
    label: String,
    target_label: String,
    target_author: String,
    cutoff: u64,
    coord_author: String,
) {
    let stopped = w.event(&label).clone();
    let target_id = w.event(&target_label).id;
    let target_pk = w.pubkey(&target_author);
    let coord_pk = w.pubkey(&coord_author);
    let unmark = [
        DeletionTarget::Id {
            id: target_id,
            author: target_pk,
        },
        DeletionTarget::Coordinate {
            coordinate: Coordinate::new(KIND_METADATA, coord_pk),
            before: Timestamp::from_secs(cutoff),
        },
    ];
    w.backend()
        .stop(&stopped, &unmark)
        .expect("stop event with matching markers");
}

#[when(expr = "stopping {string}")]
fn stop_event(w: &mut W, stopped_label: String) {
    let stopped = w.event(&stopped_label).clone();
    w.backend().stop(&stopped, &[]).expect("stop event");
}

#[then(expr = "reading by id {string} returns {int} event")]
fn read_by_id_count_singular(w: &mut W, label: String, expected: usize) {
    let id = w.event(&label).id;
    w.last_read = w
        .backend()
        .read(&[FilterSnapshot::new().id(id)])
        .expect("read by id");
    assert_eq!(w.last_read.len(), expected);
}

#[then(expr = "reading by id {string} returns {int} events")]
fn read_by_id_count_plural(w: &mut W, label: String, expected: usize) {
    read_by_id_count_singular(w, label, expected);
}

#[then(expr = "the returned event {string} has content {string}")]
fn returned_event_content(w: &mut W, label: String, expected: String) {
    assert_eq!(find_returned(w, &label).event.content, expected);
}

#[then(expr = "the returned event {string} is signed")]
fn returned_event_is_signed(w: &mut W, label: String) {
    let record = find_returned(w, &label);
    assert!(record.event.sig.is_some(), "expected signed event");
    if let Some(expected_signed) = w.signed_versions.get(&label) {
        assert_eq!(record.event.sig, expected_signed.sig);
    }
}

#[then(expr = "the returned event {string} has creation time {int}")]
fn returned_event_created_at(w: &mut W, label: String, seconds: u64) {
    assert_eq!(
        find_returned(w, &label).event.created_at,
        Timestamp::from_secs(seconds)
    );
}

#[then(expr = "the returned event {string} has exact ordered tags")]
fn returned_event_tags(w: &mut W, label: String, step: &Step) {
    let expected: Vec<Vec<String>> = w
        .table_tags(step)
        .into_iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    let actual: Vec<Vec<String>> = find_returned(w, &label)
        .event
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    assert_eq!(actual, expected);
}

#[then(expr = "the returned event {string} has confirmed relays {string}")]
fn returned_event_relays(w: &mut W, label: String, relays: String) {
    assert_eq!(find_returned(w, &label).relays, parse_relays(&relays));
}

#[then(expr = "the stored event count is {int}")]
fn stored_event_count(w: &mut W, expected: u64) {
    assert_eq!(w.backend().count().expect("count stored events"), expected);
}

#[then(expr = "reading by id {string} returns exactly {string}")]
fn read_by_id_exact(w: &mut W, label: String, expected: String) {
    let id = w.event(&label).id;
    let records = w
        .backend()
        .read(&[FilterSnapshot::new().id(id)])
        .expect("read by id");
    assert_eq!(record_ids(&records), w.expected_ids(&expected));
}

#[then(
    expr = "reading by author {word} kind {int} since {int} until {int} hashtag {string} returns exactly {string}"
)]
fn read_by_conjunction(
    w: &mut W,
    author: String,
    kind: u16,
    since: u64,
    until: u64,
    hashtag: String,
    expected: String,
) {
    let filter = FilterSnapshot::new()
        .author(w.pubkey(&author))
        .kind(kind)
        .since(Timestamp::from_secs(since))
        .until(Timestamp::from_secs(until))
        .hashtag(hashtag);
    let records = w.backend().read(&[filter]).expect("read conjunction");
    assert_eq!(record_ids(&records), w.expected_ids(&expected));
}

#[then(expr = "reading by custom tag {string} value {string} returns exactly {string}")]
fn read_by_custom_tag(w: &mut W, letter: String, value: String, expected: String) {
    let ch = letter
        .chars()
        .next()
        .expect("single-letter tag must be non-empty");
    let tag = SingleLetterTag::from_char(ch).expect("valid single-letter tag");
    let resolved = w.resolve(&value);
    let records = w
        .backend()
        .read(&[FilterSnapshot::new().custom_tag(tag, resolved)])
        .expect("read custom tag");
    assert_eq!(record_ids(&records), w.expected_ids(&expected));
}

#[then(expr = "reading by union of author {word} and hashtag {string} returns exactly {string}")]
fn read_by_union(w: &mut W, author: String, hashtag: String, expected: String) {
    let filters = [
        FilterSnapshot::new().author(w.pubkey(&author)),
        FilterSnapshot::new().hashtag(hashtag),
    ];
    let records = w.backend().read(&filters).expect("read union");
    assert_eq!(record_ids(&records), w.expected_ids(&expected));
}

#[then(expr = "reading with limit {int} returns exactly {string}")]
fn read_with_limit(w: &mut W, limit: usize, expected: String) {
    let records = w
        .backend()
        .read(&[FilterSnapshot::new().limit(limit)])
        .expect("read with limit");
    assert_eq!(record_ids(&records), w.expected_ids(&expected));
}

#[then(expr = "reading by kind {int} with limit {int} returns exactly {string}")]
fn read_by_kind_with_limit(w: &mut W, kind: u16, limit: usize, expected: String) {
    let records = w
        .backend()
        .read(&[FilterSnapshot::new().kind(kind).limit(limit)])
        .expect("read by kind with limit");
    assert_eq!(record_ids(&records), w.expected_ids(&expected));
}

#[then(expr = "reading by hashtag {string} with limit {int} returns exactly {string}")]
fn read_by_hashtag_with_limit(w: &mut W, hashtag: String, limit: usize, expected: String) {
    let records = w
        .backend()
        .read(&[FilterSnapshot::new().hashtag(hashtag).limit(limit)])
        .expect("read by hashtag with limit");
    assert_eq!(record_ids(&records), w.expected_ids(&expected));
}

#[then(expr = "reading with limit {int} returns {int} events")]
fn read_with_limit_count(w: &mut W, limit: usize, expected: usize) {
    let records = w
        .backend()
        .read(&[FilterSnapshot::new().limit(limit)])
        .expect("read with limit");
    assert_eq!(records.len(), expected);
}

#[then(expr = "reading with an empty ids filter returns {int} events")]
fn read_empty_ids_filter(w: &mut W, expected: usize) {
    let mut filter = FilterSnapshot::new();
    filter.ids = Some(BTreeSet::new());
    let records = w.backend().read(&[filter]).expect("read empty ids filter");
    assert_eq!(records.len(), expected);
}

#[then(expr = "reading with an empty hashtag filter returns {int} events")]
fn read_empty_hashtag_filter(w: &mut W, expected: usize) {
    let mut filter = FilterSnapshot::new();
    filter
        .generic_tags
        .insert(SingleLetterTag::LOWERCASE_T, BTreeSet::new());
    let records = w
        .backend()
        .read(&[filter])
        .expect("read empty hashtag filter");
    assert_eq!(records.len(), expected);
}

#[then(expr = "{string} is marked deleted for {word}")]
fn is_marked_deleted(w: &mut W, label: String, author: String) {
    let id = w.event(&label).id;
    let pk = w.pubkey(&author);
    assert!(
        w.backend().is_deleted(&id, &pk).expect("check is_deleted"),
        "expected {label} to be marked deleted for {author}"
    );
}

#[then(expr = "{string} is not marked deleted for {word}")]
fn is_not_marked_deleted(w: &mut W, label: String, author: String) {
    let id = w.event(&label).id;
    let pk = w.pubkey(&author);
    assert!(
        !w.backend().is_deleted(&id, &pk).expect("check is_deleted"),
        "expected {label} not to be marked deleted for {author}"
    );
}

#[then(
    expr = "the latest state for {word} profile has latest event {string} and deletion cutoff {int}"
)]
fn latest_profile_with_cutoff(w: &mut W, author: String, label: String, cutoff: u64) {
    let coordinate = Coordinate::new(KIND_METADATA, w.pubkey(&author));
    let expected = CoordinateState {
        latest: Some(EventRank::of(w.event(&label))),
        deleted_before: Some(Timestamp::from_secs(cutoff)),
    };
    assert_eq!(
        w.backend().latest(&coordinate).expect("read latest"),
        expected
    );
}

#[then(
    expr = "the latest state for {word} profile has latest event {string} and no deletion cutoff"
)]
fn latest_profile_no_cutoff(w: &mut W, author: String, label: String) {
    let coordinate = Coordinate::new(KIND_METADATA, w.pubkey(&author));
    let expected = CoordinateState {
        latest: Some(EventRank::of(w.event(&label))),
        deleted_before: None,
    };
    assert_eq!(
        w.backend().latest(&coordinate).expect("read latest"),
        expected
    );
}

#[then(expr = "the latest state for {word} profile has no latest event and no deletion cutoff")]
fn latest_profile_empty(w: &mut W, author: String) {
    let coordinate = Coordinate::new(KIND_METADATA, w.pubkey(&author));
    assert_eq!(
        w.backend().latest(&coordinate).expect("read latest"),
        CoordinateState::default()
    );
}

#[then(
    expr = "the latest state for {word} article {string} has latest event {string} and no deletion cutoff"
)]
fn latest_article_no_cutoff(w: &mut W, author: String, identifier: String, label: String) {
    let coordinate = Coordinate {
        kind: KIND_LONG_FORM,
        public_key: w.pubkey(&author),
        identifier,
    };
    let expected = CoordinateState {
        latest: Some(EventRank::of(w.event(&label))),
        deleted_before: None,
    };
    assert_eq!(
        w.backend().latest(&coordinate).expect("read latest"),
        expected
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
