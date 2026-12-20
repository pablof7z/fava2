use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava::{Fava, Filter, Publishable, Subscription, ValueSubscription};
use fava_event_builder::{BuildError, EventBuilder, EventBuilderExt};
use fava_follows::{FavaFollows, FollowList, followed_keys};
use fava_primitives::{
    Event, EventId, KIND_CONTACT_LIST, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag, Timestamp,
    matches_filter,
};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Default)]
struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

impl PublicationStore for MemoryStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        let mut records = self.0.lock().unwrap();
        records.retain(|record| record.id != publication.id);
        records.push(publication.clone());
        Ok(())
    }
}

#[derive(Default, World)]
struct W {
    // Pure FollowList / followed_keys state
    list: FollowList,
    existing: Option<Event>,
    finalized: Option<Result<Event, BuildError>>,

    // Live Fava runtime state
    transport: Option<MockTransport>,
    fava: Option<Fava>,
    follow_sub: Option<ValueSubscription<PublicKey>>,
    note_sub: Option<Subscription>,
    selected_notes: Arc<Mutex<BTreeMap<EventId, String>>>,
    latest_published_list: Option<Event>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").finish_non_exhaustive()
    }
}

fn account(name: &str) -> TestAccount {
    TestAccount::new(name)
}

fn key(name: &str) -> PublicKey {
    account(name).public_key()
}

fn resolve(text: &str) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed {");
        resolved.push_str(&rest[..start]);
        let name = &rest[start + 1..end];
        resolved.push_str(&key(name).to_hex());
        rest = &rest[end + 1..];
    }
    resolved.push_str(rest);
    resolved
}

fn parse_tag(cell: &str) -> Tag {
    let values: Vec<String> = serde_json::from_str(&resolve(cell)).expect("a tag is a JSON array");
    Tag::parse(values).expect("valid tag")
}

fn table_tags(step: &Step) -> Vec<Tag> {
    step.table
        .as_ref()
        .expect("the step needs a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("a tag table has one JSON array per row");
            };
            parse_tag(cell)
        })
        .collect()
}

fn table_rows(step: &Step) -> Vec<Vec<String>> {
    table_tags(step)
        .into_iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect()
}

fn parse_csv(csv: &str) -> Vec<&str> {
    if csv.trim().is_empty() {
        Vec::new()
    } else {
        csv.split(',').map(str::trim).collect()
    }
}

fn finalized_event(w: &W) -> &Event {
    w.finalized
        .as_ref()
        .expect("finalize the follow list first")
        .as_ref()
        .expect("finalizing should have succeeded")
}

fn fava(w: &W) -> &Fava {
    w.fava.as_ref().expect("initialize the fava runtime first")
}

fn init_fava(w: &mut W) {
    let transport = MockTransport::new();
    let instance = Fava::builder(
        MemoryStore::default(),
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(NonZeroUsize::new(1000).unwrap()),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap();
    w.transport = Some(transport);
    w.fava = Some(instance);
    w.selected_notes = Arc::new(Mutex::new(BTreeMap::new()));
}

// ---------------------------------------------------------------------------
// FollowList & followed_keys steps
// ---------------------------------------------------------------------------

#[given("an empty follow list")]
fn empty_follow_list(w: &mut W) {
    w.list = FollowList::new();
}

#[given(
    expr = "an existing event of kind {int} by {word} at creation time {int} with content {string} and tags"
)]
fn existing_event_with_content_and_tags(
    w: &mut W,
    kind: u16,
    author: String,
    seconds: u64,
    content: String,
    step: &Step,
) {
    let event = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .add_tags(table_tags(step))
        .created_at(Timestamp::from_secs(seconds))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[when("a follow list starts from that event")]
fn follow_list_from_event(w: &mut W) {
    let event = w.existing.as_ref().expect("define an existing event first");
    w.list = FollowList::from(event);
}

#[when(expr = "the follow list follows {word}")]
fn follow_key(w: &mut W, target: String) {
    w.list = std::mem::take(&mut w.list).follow(key(&target));
}

#[when(expr = "the follow list unfollows {word}")]
fn unfollow_key(w: &mut W, target: String) {
    w.list = std::mem::take(&mut w.list).unfollow(key(&target));
}

#[when(expr = "the follow list creation time is set to {int}")]
fn set_created_at(w: &mut W, seconds: u64) {
    w.list = std::mem::take(&mut w.list).created_at(Timestamp::from_secs(seconds));
}

#[when(expr = "the follow list is finalized for {word}")]
fn finalize_follow_list(w: &mut W, author: String) {
    w.finalized = Some(EventBuilder::from(w.list.clone()).finalize(key(&author)));
}

#[then("finalizing succeeds")]
fn finalizing_succeeds(w: &mut W) {
    let result = w
        .finalized
        .as_ref()
        .expect("finalize the follow list first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then(expr = "the finalized event has kind {int}")]
fn finalized_kind(w: &mut W, kind: u16) {
    assert_eq!(finalized_event(w).kind, kind);
}

#[then(expr = "the finalized event has creation time {int}")]
fn finalized_created_at(w: &mut W, seconds: u64) {
    assert_eq!(finalized_event(w).created_at, Timestamp::from_secs(seconds));
}

#[then("the finalized event has a different id and creation time from the existing event")]
fn finalized_fresh_metadata(w: &mut W) {
    let existing = w.existing.as_ref().expect("define an existing event first");
    let event = finalized_event(w);
    assert_ne!(event.id, existing.id);
    assert_ne!(event.created_at, existing.created_at);
}

#[then("the finalized event has empty content")]
fn finalized_empty_content(w: &mut W) {
    assert_eq!(finalized_event(w).content, "");
}

#[then(expr = "the finalized event has content {string}")]
fn finalized_content(w: &mut W, expected: String) {
    assert_eq!(finalized_event(w).content, expected);
}

#[then("the finalized event's tags are")]
fn finalized_tags(w: &mut W, step: &Step) {
    let actual: Vec<Vec<String>> = finalized_event(w)
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    assert_eq!(actual, table_rows(step));
}

#[then(expr = "reading followed keys from the existing event returns {string}")]
fn read_followed_keys_existing(w: &mut W, expected_csv: String) {
    let event = w.existing.as_ref().expect("define an existing event first");
    let expected: Vec<PublicKey> = parse_csv(&expected_csv).into_iter().map(key).collect();
    assert_eq!(followed_keys(event), expected);
}

#[then(expr = "reading followed keys from the finalized event returns {string}")]
fn read_followed_keys_finalized(w: &mut W, expected_csv: String) {
    let expected: Vec<PublicKey> = parse_csv(&expected_csv).into_iter().map(key).collect();
    assert_eq!(followed_keys(finalized_event(w)), expected);
}

// ---------------------------------------------------------------------------
// Reactive fava.follows & Filter composition steps
// ---------------------------------------------------------------------------

#[given("an offline fava runtime")]
fn offline_fava(w: &mut W) {
    init_fava(w);
}

#[given(expr = "a fava runtime with mock relay {string}")]
fn fava_with_mock_relay(w: &mut W, relay: String) {
    init_fava(w);
    let url = RelayUrl::parse(&relay).unwrap();
    w.transport.as_ref().unwrap().relay(&url).store([]);
}

#[given("signed kind-1 notes are cached")]
async fn cache_signed_notes(w: &mut W, step: &Step) {
    let rows = &step.table.as_ref().expect("notes table required").rows;
    for row in rows.iter().skip(1) {
        let note = account(&row[0])
            .note(&row[1], row[2].parse::<u64>().unwrap())
            .await;
        fava(w)
            .publish(Publishable::Event(Arc::new(note)))
            .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
            .start()
            .ok();
    }
}

#[given(expr = "mock relay {string} stores signed kind-1 notes")]
async fn mock_relay_stores_notes(w: &mut W, relay: String, step: &Step) {
    let url = RelayUrl::parse(&relay).unwrap();
    let rows = &step.table.as_ref().expect("notes table required").rows;
    let mut events = Vec::new();
    for row in rows.iter().skip(1) {
        events.push(
            account(&row[0])
                .note(&row[1], row[2].parse::<u64>().unwrap())
                .await,
        );
    }
    w.transport.as_ref().unwrap().relay(&url).store(events);
}

#[when(expr = "{word} logs in")]
fn log_in_account(w: &mut W, name: String) {
    fava(w).log_in(account(&name).signer());
}

#[when("the current account logs out")]
fn log_out_account(w: &mut W) {
    fava(w).log_out();
}

#[when(expr = "{word} publishes a kind {int} event tagging {word}")]
fn publish_non_contact_event(w: &mut W, _author: String, kind: u16, target: String) {
    let draft = EventBuilder::new()
        .kind(kind)
        .tag(Tag::public_key(key(&target)));
    fava(w)
        .publish(draft)
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
}

#[when(
    expr = "{word} publishes a new follow list following {string} with malformed tag {string} at creation time {int}"
)]
fn publish_follow_list_with_malformed_tag(
    w: &mut W,
    author: String,
    targets_csv: String,
    raw_tag: String,
    seconds: u64,
) {
    let mut list = FollowList::new().created_at(Timestamp::from_secs(seconds));
    for target in parse_csv(&targets_csv) {
        list = list.follow(key(target));
    }
    list = list.tag(parse_tag(&raw_tag));
    let built = EventBuilder::from(list.clone())
        .finalize(key(&author))
        .unwrap();
    fava(w)
        .publish(list)
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
    w.latest_published_list = Some(built);
}

#[when(expr = "{word} publishes a new follow list following {string} at creation time {int}")]
fn publish_new_follow_list(w: &mut W, author: String, targets_csv: String, seconds: u64) {
    let mut list = FollowList::new().created_at(Timestamp::from_secs(seconds));
    for target in parse_csv(&targets_csv) {
        list = list.follow(key(target));
    }
    let built = EventBuilder::from(list.clone())
        .finalize(key(&author))
        .unwrap();
    fava(w)
        .publish(list)
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
    w.latest_published_list = Some(built);
}

#[when(
    expr = "{word} edits her latest follow list to unfollow {word} and follow {word} at creation time {int} and publishes it"
)]
fn edit_and_publish_follow_list(
    w: &mut W,
    author: String,
    remove_target: String,
    add_target: String,
    seconds: u64,
) {
    let base = w
        .latest_published_list
        .as_ref()
        .expect("publish a follow list first");
    let edited = FollowList::from(base)
        .unfollow(key(&remove_target))
        .follow(key(&add_target))
        .created_at(Timestamp::from_secs(seconds));
    let built = EventBuilder::from(edited.clone())
        .finalize(key(&author))
        .unwrap();
    fava(w)
        .publish(edited)
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
    w.latest_published_list = Some(built);
}

#[when(
    expr = "mock relay {string} pushes a newer signed kind-3 follow list by {word} following {string} at creation time {int}"
)]
async fn mock_relay_pushes_outside_follow_list(
    w: &mut W,
    relay: String,
    author: String,
    targets_csv: String,
    seconds: u64,
) {
    let url = RelayUrl::parse(&relay).unwrap();
    let signer = account(&author);
    let mut list = FollowList::new().created_at(Timestamp::from_secs(seconds));
    for target in parse_csv(&targets_csv) {
        list = list.follow(key(target));
    }
    let unsigned = EventBuilder::from(list)
        .finalize(signer.public_key())
        .unwrap();
    let signed = signer.sign(unsigned).await;
    assert_eq!(signed.kind, KIND_CONTACT_LIST);
    let transport = w.transport.as_ref().unwrap();
    let req_ready = tokio::time::timeout(TIMEOUT, async {
        while !transport.reqs().iter().any(|(req_url, _, filters)| {
            req_url == &url && filters.iter().any(|filter| matches_filter(&signed, filter))
        }) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert!(
        req_ready.is_ok(),
        "timed out waiting for {url} to receive a matching kind-3 REQ"
    );
    transport.relay(&url).push(signed).await;
}

#[when(expr = "we observe follows of {string}")]
fn observe_follows_of_authors(w: &mut W, authors_csv: String) {
    let authors: Vec<PublicKey> = parse_csv(&authors_csv).into_iter().map(key).collect();
    w.follow_sub = Some(fava(w).follows(authors).start());
}

#[when("we observe follows of the current account")]
fn observe_follows_of_current(w: &mut W) {
    let current = fava(w).current_pubkey();
    w.follow_sub = Some(fava(w).follows(current).start());
}

#[when("we subscribe to kind-1 notes authored by the current account's follows")]
fn subscribe_notes_of_current_follows_offline(w: &mut W) {
    let f = fava(w);
    let selected = Arc::clone(&w.selected_notes);
    selected.lock().unwrap().clear();
    let filter = Filter::new()
        .kinds(KIND_TEXT_NOTE)
        .authors(f.follows(f.current_pubkey()));
    w.note_sub = Some(
        f.subscribe(filter)
            .use_relays(false)
            .on_change(move |change| {
                let mut map = selected.lock().unwrap();
                for id in change.removed.iter() {
                    map.remove(id);
                }
                for event in change.added_or_updated.iter() {
                    map.insert(event.id, event.content.clone());
                }
            })
            .start(),
    );
}

#[when(
    expr = "we subscribe to kind-1 notes authored by the current account's follows on relay {string}"
)]
fn subscribe_notes_of_current_follows_on_relay(w: &mut W, relay: String) {
    let f = fava(w);
    let url = RelayUrl::parse(&relay).unwrap();
    let selected = Arc::clone(&w.selected_notes);
    selected.lock().unwrap().clear();
    let filter = Filter::new()
        .kinds(KIND_TEXT_NOTE)
        .authors(f.follows(f.current_pubkey()));
    w.note_sub = Some(
        f.subscribe(filter)
            .on_relays([url])
            .on_change(move |change| {
                let mut map = selected.lock().unwrap();
                for id in change.removed.iter() {
                    map.remove(id);
                }
                for event in change.added_or_updated.iter() {
                    map.insert(event.id, event.content.clone());
                }
            })
            .start(),
    );
}

#[then(expr = "the live follow set becomes {string}")]
async fn assert_live_follow_set(w: &mut W, expected_csv: String) {
    let expected: BTreeSet<PublicKey> = parse_csv(&expected_csv).into_iter().map(key).collect();
    let mut live = w
        .follow_sub
        .as_ref()
        .expect("start observing follows first")
        .live();
    let result = tokio::time::timeout(TIMEOUT, async {
        while *live.snapshot() != expected {
            live.changed().await.unwrap();
        }
    })
    .await;
    assert!(
        result.is_ok(),
        "timed out waiting for follow set {expected:?}, got {:?}",
        *live.snapshot()
    );
}

#[then(expr = "the subscribed note contents become {string}")]
async fn assert_subscribed_note_contents(w: &mut W, expected_csv: String) {
    let expected: BTreeSet<String> = parse_csv(&expected_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let selected = Arc::clone(&w.selected_notes);
    let result = tokio::time::timeout(TIMEOUT, async {
        loop {
            let actual: BTreeSet<String> = selected.lock().unwrap().values().cloned().collect();
            if actual == expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    let actual: BTreeSet<String> = selected.lock().unwrap().values().cloned().collect();
    assert!(
        result.is_ok(),
        "timed out waiting for subscribed note contents {expected:?}, got {actual:?}"
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
