use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::{World, given, then, when};
use fava::{Fava, Filter, LiveQuery, SubscribeBuilder, Subscription};
use fava_event_builder::{Draft, EventBuilder};
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_feed::{Feed, FeedChanges};
use fava_live::Live;
use fava_primitives::{
    Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, PublicKey, RelayUrl, Tag, Timestamp,
};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay_pools::FavaRelayPools;
use fava_test_support::TestAccount;
use fava_transport_mock::{MockRelay, MockTransport, Sent};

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

fn relay_url(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

fn parse_csv(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_u64s(text: &str) -> Vec<u64> {
    parse_csv(text)
        .into_iter()
        .map(|part| part.parse::<u64>().expect("valid u64"))
        .collect()
}

fn parse_u16s(text: &str) -> Vec<u16> {
    parse_csv(text)
        .into_iter()
        .map(|part| part.parse::<u16>().expect("valid u16"))
        .collect()
}

fn page_requests(transport: &MockTransport) -> Vec<(RelayUrl, String, Vec<FilterSnapshot>)> {
    transport
        .reqs()
        .into_iter()
        .filter(|(.., filters)| filters.iter().all(|filter| filter.until.is_some()))
        .collect()
}

fn event_times(events: &[Arc<Event>]) -> Vec<u64> {
    events
        .iter()
        .map(|event| event.created_at.as_secs())
        .collect()
}

fn has_no_duplicates(events: &[Arc<Event>]) -> bool {
    let mut seen: BTreeSet<EventId> = BTreeSet::new();
    events.iter().all(|event| seen.insert(event.id))
}

async fn eventually(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..400 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("did not happen: {what}");
}

#[derive(World)]
struct W {
    fava: Fava,
    transport: MockTransport,
    accounts: BTreeMap<String, TestAccount>,
    stored_notes: BTreeMap<(String, u64), Event>,
    feed: Option<Feed>,
    events: Option<Live<Vec<Arc<Event>>>>,
    shared_filter: Option<Filter>,
    head_req_ids: Vec<String>,
    peer_subs: Vec<Subscription>,
    changes: Option<FeedChanges>,
    mirror: Vec<Arc<Event>>,
}

impl fmt::Debug for W {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("W").finish_non_exhaustive()
    }
}

impl Default for W {
    fn default() -> Self {
        let transport = MockTransport::new();
        let fava = Fava::builder(
            MemoryStore::default(),
            Arc::new(EventStore::new(MemoryStoreBackend::new(
                NonZeroUsize::new(1000).unwrap(),
            ))),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .build()
        .unwrap();
        let mut accounts = BTreeMap::new();
        accounts.insert("alice".to_owned(), TestAccount::new("alice"));
        accounts.insert("bob".to_owned(), TestAccount::new("bob"));
        Self {
            fava,
            transport,
            accounts,
            stored_notes: BTreeMap::new(),
            feed: None,
            events: None,
            shared_filter: None,
            head_req_ids: Vec::new(),
            peer_subs: Vec::new(),
            changes: None,
            mirror: Vec::new(),
        }
    }
}

impl W {
    fn account(&self, name: &str) -> &TestAccount {
        self.accounts
            .get(name)
            .unwrap_or_else(|| panic!("unknown account {name}"))
    }

    fn pubkey(&self, name: &str) -> PublicKey {
        self.account(name).public_key()
    }

    fn relay(&self, name: &str) -> MockRelay {
        self.transport.relay(&relay_url(name))
    }

    fn subscribe_on(&self, relay: &str, filter: Filter) -> SubscribeBuilder {
        self.fava
            .subscribe(filter)
            .only_on_relays([relay_url(relay)])
    }

    fn feed(&self) -> &Feed {
        self.feed.as_ref().expect("open a feed first")
    }

    fn events(&self) -> &Live<Vec<Arc<Event>>> {
        self.events.as_ref().expect("open a feed first")
    }

    async fn make_event(&self, author: &str, kind: u16, time: u64, content: &str) -> Event {
        let account = self.account(author);
        let mut draft = EventBuilder::new()
            .kind(kind)
            .set_content(content)
            .created_at(Timestamp::from_secs(time));
        if (30_000..40_000).contains(&kind) {
            draft = draft.tag(Tag::parse(["d", "article"]).unwrap());
        }
        account
            .sign(draft.finalize(account.public_key()).unwrap())
            .await
    }

    fn record_open_head_reqs(&mut self) {
        self.head_req_ids = self
            .transport
            .sent()
            .into_iter()
            .filter_map(|sent| match sent {
                Sent::Req { id, filters, .. }
                    if filters.iter().all(|filter| filter.until.is_none()) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .collect();
    }

    async fn publish_discovery(&self, relays: &[String], at: u64) {
        let alice = self.account("alice");
        let mut draft = EventBuilder::new()
            .kind(30_000)
            .created_at(Timestamp::from_secs(at))
            .tag(Tag::parse(["d", "sources"]).unwrap());
        for relay in relays {
            draft = draft.tag(Tag::parse(["r".to_owned(), relay_url(relay).to_string()]).unwrap());
        }
        let event = alice
            .sign(draft.finalize(alice.public_key()).unwrap())
            .await;
        self.relay("discovery").push(event).await;
    }

    fn discovery_query(&self) -> LiveQuery<RelayUrl> {
        self.subscribe_on(
            "discovery",
            Filter::new()
                .authors(self.pubkey("alice"))
                .kinds(30_000)
                .identifier("sources"),
        )
        .flat_map(|event| {
            event
                .tags
                .iter()
                .filter_map(|tag| match tag.as_slice() {
                    [name, relay, ..] if name == "r" => RelayUrl::parse(relay).ok(),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    }

    async fn sync_mirror(&mut self, expected_times: &[u64]) {
        let changes = self.changes.as_mut().expect("attach delta listener first");
        let events = self.events.as_ref().expect("open a feed first");
        for _ in 0..400 {
            while let Ok(batch) =
                tokio::time::timeout(Duration::from_millis(5), changes.next()).await
            {
                for change in batch {
                    change.apply(&mut self.mirror);
                }
            }
            let current = events.snapshot();
            let ptrs_match = self.mirror.len() == current.len()
                && self
                    .mirror
                    .iter()
                    .zip(current.iter())
                    .all(|(left, right)| Arc::ptr_eq(left, right));
            if ptrs_match && event_times(&self.mirror) == expected_times {
                return;
            }
        }
        panic!(
            "delta mirror did not match expected times {expected_times:?}; mirror={:?}, feed={:?}",
            event_times(&self.mirror),
            event_times(&events.snapshot()),
        );
    }
}

#[given(expr = "relay {string} stores notes by {word} at times {string}")]
async fn relay_stores_notes(w: &mut W, relay: String, author: String, times: String) {
    let mut batch = Vec::new();
    for time in parse_u64s(&times) {
        let note = w
            .account(&author)
            .note(&format!("{author} note on {relay} at {time}"), time)
            .await;
        w.stored_notes.insert((relay.clone(), time), note.clone());
        batch.push(note);
    }
    w.relay(&relay).store(batch);
}

#[given(expr = "relay {string} stores the same note at time {int} from relay {string}")]
fn relay_stores_duplicate_note(w: &mut W, relay: String, time: u64, origin: String) {
    let note = w
        .stored_notes
        .get(&(origin.clone(), time))
        .unwrap_or_else(|| panic!("no note stored on {origin} at {time}"))
        .clone();
    w.relay(&relay).store([note]);
}

#[given(
    expr = "relay {string} stores a kind {int} event by {word} at time {int} with content {string}"
)]
async fn relay_stores_kind_event(
    w: &mut W,
    relay: String,
    kind: u16,
    author: String,
    time: u64,
    content: String,
) {
    let event = w.make_event(&author, kind, time, &content).await;
    w.relay(&relay).store([event]);
}

#[given(
    expr = "another subscription over {word}'s notes on relay {string} with limit {int} has answered EOSE"
)]
async fn another_sub_answered_eose(w: &mut W, author: String, relay: String, limit: usize) {
    let sub = w
        .subscribe_on(
            &relay,
            Filter::new()
                .authors(w.pubkey(&author))
                .kinds(1)
                .limit(limit),
        )
        .start();
    eventually("peer subscription answered EOSE", || {
        let reqs = sub.requests().snapshot();
        !reqs.is_empty() && reqs.iter().all(|req| req.progress.snapshot().eose)
    })
    .await;
    w.peer_subs.push(sub);
}

#[given(expr = "discovery relay selects relays {string} at time {int}")]
async fn discovery_selects_given(w: &mut W, relays: String, time: u64) {
    w.publish_discovery(&parse_csv(&relays), time).await;
}

#[when(expr = "discovery relay selects relays {string} at time {int}")]
async fn discovery_selects_when(w: &mut W, relays: String, time: u64) {
    w.publish_discovery(&parse_csv(&relays), time).await;
}

#[when(expr = "a feed opens over {word}'s notes on relays {string}")]
fn open_feed_notes(w: &mut W, author: String, relays: String) {
    let pubkey = w.pubkey(&author);
    let builders: Vec<_> = parse_csv(&relays)
        .into_iter()
        .map(|relay| w.subscribe_on(&relay, Filter::new().authors(pubkey).kinds(1)))
        .collect();
    let feed = Feed::new(builders);
    w.events = Some(feed.events());
    w.feed = Some(feed);
}

#[when(expr = "a feed opens over {word}'s notes on relays {string} with limit {int}")]
fn open_feed_notes_with_limit(w: &mut W, author: String, relays: String, limit: usize) {
    let pubkey = w.pubkey(&author);
    let builders: Vec<_> = parse_csv(&relays)
        .into_iter()
        .map(|relay| w.subscribe_on(&relay, Filter::new().authors(pubkey).kinds(1).limit(limit)))
        .collect();
    let feed = Feed::new(builders);
    w.events = Some(feed.events());
    w.feed = Some(feed);
}

#[when(expr = "a feed opens over {word}'s kinds {string} on relays {string}")]
fn open_feed_kinds(w: &mut W, author: String, kinds: String, relays: String) {
    let pubkey = w.pubkey(&author);
    let kinds = parse_u16s(&kinds);
    let builders: Vec<_> = parse_csv(&relays)
        .into_iter()
        .map(|relay| w.subscribe_on(&relay, Filter::new().authors(pubkey).kinds(kinds.clone())))
        .collect();
    let feed = Feed::new(builders);
    w.events = Some(feed.events());
    w.feed = Some(feed);
}

#[when(expr = "a feed opens over {word}'s kinds {string} on relays {string} with limit {int}")]
fn open_feed_kinds_with_limit(
    w: &mut W,
    author: String,
    kinds: String,
    relays: String,
    limit: usize,
) {
    let pubkey = w.pubkey(&author);
    let kinds = parse_u16s(&kinds);
    let builders: Vec<_> = parse_csv(&relays)
        .into_iter()
        .map(|relay| {
            w.subscribe_on(
                &relay,
                Filter::new()
                    .authors(pubkey)
                    .kinds(kinds.clone())
                    .limit(limit),
            )
        })
        .collect();
    let feed = Feed::new(builders);
    w.events = Some(feed.events());
    w.feed = Some(feed);
}

#[when(
    expr = "a feed opens with a shared filter for {word}'s kinds {string} on relay {string} with limit {int}"
)]
fn open_feed_shared_kinds(w: &mut W, author: String, kinds: String, relay: String, limit: usize) {
    let filter = Filter::new()
        .authors(w.pubkey(&author))
        .kinds(parse_u16s(&kinds))
        .limit(limit);
    let feed = Feed::new([w.subscribe_on(&relay, filter.clone())]);
    w.shared_filter = Some(filter);
    w.events = Some(feed.events());
    w.feed = Some(feed);
}

#[when(expr = "a feed opens with a shared filter for authors {string} on relay {string}")]
fn open_feed_shared_authors(w: &mut W, authors: String, relay: String) {
    let pubkeys: Vec<_> = parse_csv(&authors)
        .into_iter()
        .map(|name| w.pubkey(&name))
        .collect();
    let filter = Filter::new().authors(pubkeys).kinds(1);
    let feed = Feed::new([w.subscribe_on(&relay, filter.clone())]);
    w.shared_filter = Some(filter);
    w.events = Some(feed.events());
    w.feed = Some(feed);
}

#[when(expr = "a reactive feed opens from discovery with limit {int} per source")]
fn open_reactive_feed(w: &mut W, limit: usize) {
    let keys = w.discovery_query();
    let fava = w.fava.clone();
    let alice = w.pubkey("alice");
    let feed = Feed::new(keys.subscriptions(move |relay| {
        fava.subscribe(Filter::new().authors(alice).kinds(1).limit(limit))
            .only_on_relays([relay.clone()])
    }));
    w.events = Some(feed.events());
    w.feed = Some(feed);
}

#[when("a positional delta listener is attached to the feed")]
fn attach_delta_listener(w: &mut W) {
    w.changes = Some(w.feed().changes());
}

#[when("all feed heads answer EOSE")]
async fn heads_answer_eose(w: &mut W) {
    let relays = w.feed().relays();
    eventually("all feed heads answer EOSE", || {
        let rows = relays.snapshot();
        !rows.is_empty() && rows.iter().all(|row| row.head_answered)
    })
    .await;
    w.record_open_head_reqs();
}

#[when(expr = "relay {string} pushes a live note by {word} at time {int}")]
async fn relay_pushes_live_note(w: &mut W, relay: String, author: String, time: u64) {
    let note = w
        .account(&author)
        .note(&format!("{author} live note at {time}"), time)
        .await;
    w.stored_notes.insert((relay.clone(), time), note.clone());
    w.relay(&relay).push(note).await;
}

#[when(
    expr = "relay {string} pushes a kind {int} event by {word} at time {int} with content {string}"
)]
async fn relay_pushes_kind_event(
    w: &mut W,
    relay: String,
    kind: u16,
    author: String,
    time: u64,
    content: String,
) {
    let event = w.make_event(&author, kind, time, &content).await;
    w.relay(&relay).push(event).await;
}

#[when(expr = "{word} deletes the note at time {int}")]
async fn author_deletes_note(w: &mut W, author: String, time: u64) {
    let target = w
        .events()
        .snapshot()
        .iter()
        .find(|event| event.created_at.as_secs() == time)
        .cloned()
        .unwrap_or_else(|| panic!("no event in feed at time {time}"));
    let account = w.account(&author);
    let deletion = account
        .sign(
            EventBuilder::new()
                .kind(KIND_EVENT_DELETION)
                .tag(Tag::parse(["e".to_owned(), target.id.to_hex()]).unwrap())
                .created_at(Timestamp::from_secs(time + 1000))
                .finalize(account.public_key())
                .unwrap(),
        )
        .await;
    w.fava
        .publish(deletion)
        .only_on_relays([relay_url("a")])
        .start()
        .expect("deletion publication succeeds");
}

#[when(expr = "the feed loads {int} older event(s)")]
fn feed_loads_older(w: &mut W, count: usize) {
    w.feed().load_older(count);
}

#[when(expr = "row at time {int} appears with page size {int}")]
fn row_appears(w: &mut W, time: u64, page_size: usize) {
    w.feed().row_appeared(Timestamp::from_secs(time), page_size);
}

#[when(expr = "the shared filter kinds are changed to {string}")]
fn change_shared_kinds(w: &mut W, kinds: String) {
    w.shared_filter
        .as_ref()
        .expect("open feed with shared filter first")
        .kinds(parse_u16s(&kinds));
}

#[when(expr = "the shared filter authors are changed to {string}")]
fn change_shared_authors(w: &mut W, authors: String) {
    let pubkeys: Vec<_> = parse_csv(&authors)
        .into_iter()
        .map(|name| w.pubkey(&name))
        .collect();
    w.shared_filter
        .as_ref()
        .expect("open feed with shared filter first")
        .authors(pubkeys);
}

#[then(expr = "the feed eventually has events at times {string}")]
async fn feed_has_times(w: &mut W, times: String) {
    let expected = parse_u64s(&times);
    let events = w.events().clone();
    eventually(&format!("feed events at times {expected:?}"), || {
        event_times(&events.snapshot()) == expected
    })
    .await;
}

#[then("the feed has no duplicate event ids")]
fn feed_no_duplicates(w: &mut W) {
    assert!(has_no_duplicates(&w.events().snapshot()));
}

#[then(expr = "the feed event at time {int} has content {string}")]
fn feed_event_content(w: &mut W, time: u64, content: String) {
    let event = w
        .events()
        .snapshot()
        .iter()
        .find(|event| event.created_at.as_secs() == time)
        .cloned()
        .unwrap_or_else(|| panic!("no event in feed at time {time}"));
    assert_eq!(event.content, content);
}

#[then(expr = "the feed boundary is eventually {int}")]
async fn feed_boundary_is(w: &mut W, time: u64) {
    let boundary = w.feed().boundary();
    let expected = Some(Timestamp::from_secs(time));
    eventually(&format!("feed boundary {time}"), || {
        *boundary.snapshot() == expected
    })
    .await;
}

#[then(expr = "the page requests sent are to relays {string}")]
fn page_requests_to_relays(w: &mut W, relays: String) {
    let expected: Vec<RelayUrl> = parse_csv(&relays)
        .into_iter()
        .map(|name| relay_url(&name))
        .collect();
    let actual: Vec<RelayUrl> = page_requests(&w.transport)
        .into_iter()
        .map(|(relay, ..)| relay)
        .collect();
    assert_eq!(actual, expected);
}

#[then("all head REQs are still open")]
fn head_reqs_still_open(w: &mut W) {
    assert!(!w.head_req_ids.is_empty(), "recorded head REQs");
    assert!(
        w.head_req_ids.iter().all(|id| !w.transport.closed(id)),
        "head REQs must remain open when paging"
    );
}

#[then("no page requests have been sent after waiting")]
async fn no_page_requests_sent(w: &mut W) {
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        page_requests(&w.transport).is_empty(),
        "expected no page requests"
    );
}

#[then(expr = "the delta mirror eventually matches the feed at times {string}")]
async fn delta_mirror_matches(w: &mut W, times: String) {
    let expected = parse_u64s(&times);
    w.sync_mirror(&expected).await;
}

#[then("the delta mirror has no duplicate event ids")]
fn delta_mirror_no_duplicates(w: &mut W) {
    assert!(has_no_duplicates(&w.mirror));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
