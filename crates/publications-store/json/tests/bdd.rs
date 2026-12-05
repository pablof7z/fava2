use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_primitives::{KIND_TEXT_NOTE, RelayUrl, Timestamp};
use fava_publications::{
    PublicationId, PublicationRecord, PublicationStore, RelayAnswer, StoreFailure,
};
use fava_publications_store_json::JsonPublicationStore;
use fava_test_support::TestAccount;

/// Disposable temporary directory cleaned up when the scenario world drops.
#[derive(Debug)]
struct TempDir(PathBuf);

impl TempDir {
    fn unique() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before unix epoch")
            .as_nanos();
        let seq = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "fava-publications-store-json-bdd-{}-{nanos}-{seq}",
            std::process::id()
        ));
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Scenario state for `fava-publications-store-json` BDD tests.
#[derive(Debug, Default, World)]
struct W {
    dir: Option<TempDir>,
    store: Option<JsonPublicationStore>,
    next_id: u128,
    records: BTreeMap<String, PublicationRecord>,
    authors: BTreeMap<String, String>,
    last_save: Option<Result<(), StoreFailure>>,
    loaded: Option<Result<Vec<PublicationRecord>, StoreFailure>>,
}

impl W {
    fn directory(&self) -> &PathBuf {
        &self.dir.as_ref().expect("initialize store directory").0
    }

    fn store(&self) -> &JsonPublicationStore {
        self.store.as_ref().expect("initialize store")
    }

    fn allocate_id(&mut self) -> PublicationId {
        self.next_id += 1;
        serde_json::from_str(&format!("\"{:032x}\"", self.next_id))
            .expect("32 lowercase hex digits parse as PublicationId")
    }

    fn record_mut(&mut self, label: &str) -> &mut PublicationRecord {
        self.records
            .get_mut(label)
            .unwrap_or_else(|| panic!("unknown publication {label:?}"))
    }

    fn record(&self, label: &str) -> &PublicationRecord {
        self.records
            .get(label)
            .unwrap_or_else(|| panic!("unknown publication {label:?}"))
    }

    fn loaded_records(&self) -> &[PublicationRecord] {
        self.loaded
            .as_ref()
            .expect("load publications first")
            .as_ref()
            .expect("loading should have succeeded")
    }

    fn loaded_by_label(&self, label: &str) -> &PublicationRecord {
        let id = self.record(label).id;
        self.loaded_records()
            .iter()
            .find(|record| record.id == id)
            .unwrap_or_else(|| panic!("loaded records missing publication {label:?} ({id})"))
    }
}

fn parse_relay(url: &str) -> RelayUrl {
    RelayUrl::parse(url).unwrap_or_else(|err| panic!("valid relay URL {url:?}: {err}"))
}

fn single_column_relays(step: &Step) -> BTreeSet<RelayUrl> {
    step.table
        .as_ref()
        .expect("step needs a relay table")
        .rows
        .iter()
        .map(|row| {
            let [url] = row.as_slice() else {
                panic!("expected one relay URL per row");
            };
            parse_relay(url)
        })
        .collect()
}

fn json_files_in(dir: &PathBuf) -> Vec<PathBuf> {
    if !dir.exists() {
        return Vec::new();
    }
    fs::read_dir(dir)
        .expect("read store directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect()
}

fn build_record(
    w: &mut W,
    label: &str,
    author: &str,
    session: &str,
    relay: &str,
    stopped: bool,
) -> PublicationRecord {
    let author_account = TestAccount::new(author);
    let session_account = TestAccount::new(session);
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content(label)
        .created_at(Timestamp::from_secs(1_000))
        .finalize(author_account.public_key())
        .expect("valid unsigned event");
    let id = w.allocate_id();
    let record = PublicationRecord {
        id,
        event: Arc::new(event),
        session: Some(session_account.public_key()),
        targets: BTreeSet::from([parse_relay(relay)]),
        answers: BTreeMap::new(),
        gave_up: BTreeSet::new(),
        routing_finished: false,
        stopped,
    };
    w.authors.insert(label.to_owned(), author.to_owned());
    w.records.insert(label.to_owned(), record.clone());
    record
}

#[given("a JSON publication store pointed at a directory that does not exist")]
#[given("a JSON publication store in a fresh directory")]
fn fresh_store(w: &mut W) {
    let dir = TempDir::unique();
    assert!(!dir.0.exists(), "fresh temp directory must not exist yet");
    let store = JsonPublicationStore::new(&dir.0);
    w.dir = Some(dir);
    w.store = Some(store);
}

#[given(expr = "an empty store directory containing a non-JSON file {string}")]
fn directory_with_non_json(w: &mut W, filename: String) {
    let dir = TempDir::unique();
    fs::create_dir_all(&dir.0).expect("create empty store directory");
    fs::write(dir.0.join(filename), b"ignored non-json content").expect("write non-json file");
    let store = JsonPublicationStore::new(&dir.0);
    w.dir = Some(dir);
    w.store = Some(store);
}

#[when("publications are loaded from the store")]
fn load_publications(w: &mut W) {
    w.loaded = Some(w.store().load());
}

#[when("a fresh JSON publication store opens the same directory and loads publications")]
fn reopen_and_load(w: &mut W) {
    let reopened = JsonPublicationStore::new(w.directory());
    w.loaded = Some(reopened.load());
    w.store = Some(reopened);
}

#[when(
    expr = "an unfinished publication {string} authored by {word} with session {word} targeting {string} is saved"
)]
fn save_unfinished_publication(
    w: &mut W,
    label: String,
    author: String,
    session: String,
    relay: String,
) {
    let record = build_record(w, &label, &author, &session, &relay, false);
    assert!(!record.is_terminal());
    w.last_save = Some(w.store().save(&record));
    w.last_save
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("saving unfinished record should succeed");
}

#[when(
    expr = "a stopped publication {string} authored by {word} with session {word} targeting {string} is saved"
)]
fn save_stopped_publication(
    w: &mut W,
    label: String,
    author: String,
    session: String,
    relay: String,
) {
    let record = build_record(w, &label, &author, &session, &relay, true);
    assert!(record.is_terminal());
    w.last_save = Some(w.store().save(&record));
}

#[when(
    expr = "publication {string} is updated with a signature, additional target {string}, routing finished, and an accepted answer {string} from {string}"
)]
async fn update_publication_progress(
    w: &mut W,
    label: String,
    extra_target: String,
    message: String,
    answered_relay: String,
) {
    let author_name = w
        .authors
        .get(&label)
        .unwrap_or_else(|| panic!("unknown author for {label:?}"))
        .clone();
    let unsigned = (*w.record(&label).event).clone();
    let signed = TestAccount::new(&author_name).sign(unsigned).await;
    let record = w.record_mut(&label);
    record.event = Arc::new(signed);
    record.targets.insert(parse_relay(&extra_target));
    record.routing_finished = true;
    record.answers.insert(
        parse_relay(&answered_relay),
        RelayAnswer::Accepted { message },
    );
}

#[when(expr = "publication {string} is saved again")]
fn save_publication_again(w: &mut W, label: String) {
    let record = w.record(&label).clone();
    w.last_save = Some(w.store().save(&record));
    w.last_save
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("re-saving record should succeed");
}

#[when(expr = "publication {string} is marked stopped and saved")]
fn mark_stopped_and_save(w: &mut W, label: String) {
    let record = w.record_mut(&label);
    record.stopped = true;
    assert!(record.is_terminal());
    let record = record.clone();
    w.last_save = Some(w.store().save(&record));
    w.last_save
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("saving stopped record should succeed");
}

#[when(expr = "publication {string} receives a refused answer {string} from {string} and is saved")]
fn refuse_and_save(w: &mut W, label: String, message: String, relay: String) {
    let record = w.record_mut(&label);
    record
        .answers
        .insert(parse_relay(&relay), RelayAnswer::Refused { message });
    assert!(record.is_terminal());
    let record = record.clone();
    w.last_save = Some(w.store().save(&record));
    w.last_save
        .as_ref()
        .unwrap()
        .as_ref()
        .expect("saving completed record should succeed");
}

#[then("the last save succeeded")]
fn last_save_succeeded(w: &mut W) {
    let result = w.last_save.as_ref().expect("save first");
    assert!(result.is_ok(), "expected save Ok, got {result:?}");
}

#[then(expr = "loading succeeds with {int} publication")]
#[then(expr = "loading succeeds with {int} publications")]
fn loading_count(w: &mut W, expected: usize) {
    assert_eq!(w.loaded_records().len(), expected);
}

#[then("the store directory still does not exist")]
fn directory_does_not_exist(w: &mut W) {
    assert!(
        !w.directory().exists(),
        "directory {:?} should not exist",
        w.directory()
    );
}

#[then(expr = "a JSON file exists for publication {string} in the store directory")]
fn json_file_exists(w: &mut W, label: String) {
    let id = w.record(&label).id;
    let path = w.directory().join(format!("{id}.json"));
    assert!(path.exists(), "expected JSON file {path:?} to exist");
}

#[then(expr = "no JSON file exists for publication {string} in the store directory")]
fn json_file_absent(w: &mut W, label: String) {
    let id = w.record(&label).id;
    let path = w.directory().join(format!("{id}.json"));
    assert!(!path.exists(), "expected JSON file {path:?} to be removed");
}

#[then(expr = "the store directory contains {int} JSON file")]
#[then(expr = "the store directory contains {int} JSON files")]
fn json_file_count(w: &mut W, expected: usize) {
    let files = json_files_in(w.directory());
    assert_eq!(files.len(), expected, "found JSON files: {files:?}");
}

#[then(
    expr = "the loaded publication {string} is {word}, authored by {word}, has session {word}, routing {word}, not stopped, and targets"
)]
fn assert_loaded_publication(
    w: &mut W,
    label: String,
    signed_state: String,
    author: String,
    session: String,
    routing_state: String,
    step: &Step,
) {
    let expected_signed = match signed_state.as_str() {
        "signed" => true,
        "unsigned" => false,
        other => panic!("expected signed or unsigned, got {other:?}"),
    };
    let expected_routing_finished = match routing_state.as_str() {
        "finished" => true,
        "unfinished" => false,
        other => panic!("expected finished or unfinished, got {other:?}"),
    };
    let expected_record = w.record(&label).clone();
    let actual = w.loaded_by_label(&label);

    assert_eq!(actual, &expected_record);
    assert_eq!(actual.event.content, label);
    assert_eq!(actual.event.sig.is_some(), expected_signed);
    assert_eq!(actual.event.pubkey, TestAccount::new(&author).public_key());
    assert_eq!(
        actual.session,
        Some(TestAccount::new(&session).public_key())
    );
    assert_eq!(actual.routing_finished, expected_routing_finished);
    assert!(!actual.stopped);
    assert_eq!(actual.targets, single_column_relays(step));
}

#[then(expr = "the loaded publication {string} has relay answers")]
fn assert_loaded_answers(w: &mut W, label: String, step: &Step) {
    let mut expected = BTreeMap::new();
    for row in &step
        .table
        .as_ref()
        .expect("step needs an answers table")
        .rows
    {
        let [url, verdict, message] = row.as_slice() else {
            panic!("answers table rows must be | relay | accepted/refused | message |");
        };
        let answer = match verdict.as_str() {
            "accepted" => RelayAnswer::Accepted {
                message: message.clone(),
            },
            "refused" => RelayAnswer::Refused {
                message: message.clone(),
            },
            other => panic!("unknown answer verdict {other:?}"),
        };
        expected.insert(parse_relay(url), answer);
    }
    let actual = w.loaded_by_label(&label);
    assert_eq!(actual.answers, expected);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
