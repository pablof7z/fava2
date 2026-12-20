use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{CacheError, EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_events::FavaEvents;
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE,
    PublicKey, RelayUrl, Signature, Tag, Timestamp,
};
use fava_test_support::TestAccount;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(5);

struct GatedCache {
    cache: Arc<dyn EventCache>,
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl EventCache for GatedCache {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        self.cache.query(filters, admitted)
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
        let _ = self.entered.send(());
        let _ = self.release.lock().unwrap().recv();
        self.cache.latest(coordinate)
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError> {
        self.cache.is_deleted(id, author)
    }

    fn count(&self) -> Result<u64, CacheError> {
        self.cache.count()
    }

    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.cache.set_intended_relays(id, relays);
    }

    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
        self.cache.intended_relays(id)
    }

    fn write(&self, change: &[EventChange]) {
        self.cache.write(change);
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.cache.stop(stopped, unmark);
    }

    fn flush(&self) {
        self.cache.flush();
    }
}

#[derive(Default, World)]
struct W {
    owner: Option<FavaEvents>,
    changes: Option<mpsc::Receiver<EventChange>>,
    on_change_ids: Arc<Mutex<Vec<EventId>>>,

    // Existing deletion_authorship.feature state
    events: Option<[EventWithRelays; 3]>,
    emitted: Vec<EventChange>,

    // Expanded BDD scenario state
    named: HashMap<String, Event>,
    batch_changes: Vec<EventChange>,
    all_changes: Vec<EventChange>,
    continuations: HashMap<String, (Option<Arc<Event>>, bool)>,
    last_expiry: Option<EventChange>,
    gate_entered: Option<mpsc::Receiver<()>>,
    gate_release: Option<mpsc::Sender<()>>,
    accept_returned_before_release: bool,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("emitted", &self.emitted)
            .field("batch_changes", &self.batch_changes)
            .finish()
    }
}

impl W {
    fn owner(&self) -> &FavaEvents {
        self.owner.as_ref().expect("start fava-events first")
    }

    fn event(&self, index: usize) -> &EventWithRelays {
        &self.events.as_ref().unwrap()[index]
    }

    fn submit(&self, index: usize) {
        self.owner().accept(self.event(index).clone());
    }

    fn receive(&self) -> EventChange {
        self.changes
            .as_ref()
            .unwrap()
            .recv_timeout(TIMEOUT)
            .expect("fava-events did not deliver the expected change")
    }

    fn collect_through(&mut self, id: EventId) {
        loop {
            let change = self.receive();
            let reached = change.event.as_ref().is_some_and(|event| event.id() == id);
            self.emitted.push(change);
            if reached {
                return;
            }
        }
    }

    fn emitted(&self, index: usize) -> bool {
        self.emitted.iter().any(|change| {
            change
                .event
                .as_ref()
                .is_some_and(|event| event.id() == self.event(index).id())
        })
    }

    fn start_with_cache(&mut self, cache: Arc<dyn EventCache>) {
        let owner = FavaEvents::new(cache);
        let (sender, receiver) = mpsc::channel();
        let on_change_ids = Arc::clone(&self.on_change_ids);
        owner.on_change(Arc::new(move |change| {
            if let Some(ev) = &change.event {
                on_change_ids.lock().unwrap().push(ev.id());
            }
            let _ = sender.send(change);
        }));
        self.owner = Some(owner);
        self.changes = Some(receiver);
    }

    fn settle_and_drain(&mut self) {
        let (done, settled) = mpsc::channel();
        (self.owner().input().settled)(Box::new(move || {
            let _ = done.send(());
        }));
        settled
            .recv_timeout(TIMEOUT)
            .expect("fava-events worker did not settle");
        self.batch_changes.clear();
        let receiver = self.changes.as_ref().unwrap();
        while let Ok(change) = receiver.try_recv() {
            self.all_changes.push(change.clone());
            self.batch_changes.push(change);
        }
    }

    fn named_event(&self, label: &str) -> &Event {
        self.named
            .get(label)
            .unwrap_or_else(|| panic!("unknown event label `{label}`"))
    }
}

fn with_relays(event: Event) -> EventWithRelays {
    EventWithRelays {
        event: Arc::new(event),
        relays: Default::default(),
    }
}

fn shown_by(event: Event, relay: &str) -> EventWithRelays {
    EventWithRelays {
        event: Arc::new(event),
        relays: BTreeSet::from([RelayUrl::parse(relay).unwrap()]),
    }
}

fn parse_relay_set(csv: &str) -> BTreeSet<RelayUrl> {
    csv.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|url| RelayUrl::parse(url).unwrap())
        .collect()
}

fn account(name: &str) -> TestAccount {
    TestAccount::new(&name.to_lowercase())
}

async fn sign_builder(acc: &TestAccount, builder: EventBuilder) -> Event {
    acc.sign(builder.finalize(acc.public_key()).unwrap()).await
}

// ============================================================================
// Existing deletion_authorship.feature steps (preserved verbatim)
// ============================================================================

#[given("event 1 belongs to Alice and event 2 belongs to Bob")]
async fn authorship(w: &mut W) {
    let alice = TestAccount::new("alice");
    let first = with_relays(alice.note("event 1", 1).await);
    let second = with_relays(TestAccount::new("bob").note("event 2", 1).await);
    let deletion = alice
        .sign(
            EventBuilder::new()
                .kind(KIND_EVENT_DELETION)
                .add_tags([Tag::event(first.id()), Tag::event(second.id())])
                .created_at(Timestamp::from_secs(2))
                .finalize(alice.public_key())
                .unwrap(),
        )
        .await;
    let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(
        SqliteStoreBackend::open(":memory:").unwrap(),
    ));
    w.start_with_cache(cache);
    w.events = Some([first, second, with_relays(deletion)]);
}

#[given("Alice's deletion naming both events has been processed")]
fn deletion_processed(w: &mut W) {
    w.submit(2);
    w.receive();
}

#[when("event 1 arrives")]
fn first_arrives(w: &mut W) {
    w.submit(0);
}

#[when("event 2 arrives")]
fn second_arrives(w: &mut W) {
    w.submit(1);
    w.collect_through(w.event(1).id());
}

#[when("event 1 and event 2 arrive")]
fn both_arrive(w: &mut W) {
    first_arrives(w);
    second_arrives(w);
}

#[when("Alice's deletion naming both events arrives")]
fn deletion_arrives(w: &mut W) {
    w.emitted.clear();
    w.submit(2);
    let change = w.receive();
    w.emitted.push(change);
}

#[then("event 2 is emitted")]
fn second_emitted(w: &mut W) {
    assert!(w.emitted(1), "Bob's event was not emitted");
}

#[then("processing event 1 produces no output")]
fn first_silent(w: &mut W) {
    assert_eq!(
        w.emitted.len(),
        1,
        "only Bob's arrival should emit a change"
    );
    let id = w.event(0).id();
    assert!(w.emitted.iter().all(|change| {
        change.event.as_ref().is_none_or(|event| event.id() != id)
            && !change.replaces.contains(&id)
            && !change.deletes.contains(&id)
    }));
}

#[then("both events are emitted")]
fn both_emitted(w: &mut W) {
    assert!(w.emitted(0), "Alice's event was not emitted");
    second_emitted(w);
}

#[then("a removal for event 1 is emitted")]
fn first_removed(w: &mut W) {
    assert!(
        w.emitted
            .iter()
            .any(|change| change.deletes.contains(&w.event(0).id())),
        "Alice's event was not reported deleted"
    );
}

#[then("no removal for event 2 is emitted")]
fn second_not_removed(w: &mut W) {
    assert!(
        w.emitted
            .iter()
            .all(|change| !change.deletes.contains(&w.event(1).id())),
        "Bob's event was reported deleted by Alice"
    );
}

// ============================================================================
// Common setup and synchronization steps
// ============================================================================

#[given("fava-events is running")]
fn running(w: &mut W) {
    let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(
        SqliteStoreBackend::open(":memory:").unwrap(),
    ));
    w.start_with_cache(cache);
}

#[given("fava-events is running behind a gated cache")]
fn running_behind_gated_cache(w: &mut W) {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let cache: Arc<dyn EventCache> = Arc::new(GatedCache {
        cache: Arc::new(EventStore::new(
            SqliteStoreBackend::open(":memory:").unwrap(),
        )),
        entered: entered_tx,
        release: Mutex::new(release_rx),
    });
    w.gate_entered = Some(entered_rx);
    w.gate_release = Some(release_tx);
    w.start_with_cache(cache);
}

#[when("fava-events finishes processing")]
fn finishes_processing(w: &mut W) {
    w.settle_and_drain();
}

// ============================================================================
// User Story 1: Verify-once ingest & signature comparison
// ============================================================================

#[given(expr = "relay {string} has delivered {word}'s valid note {string}")]
async fn relay_has_delivered_note(w: &mut W, relay: String, who: String, label: String) {
    let acc = account(&who);
    let event = acc.note(&label, 10).await;
    w.named.insert(label, event.clone());
    w.owner().accept(shown_by(event, &relay));
    w.settle_and_drain();
}

#[when(expr = "relay {string} sends {word}'s note {string} with a bad signature")]
async fn relay_sends_bad_sig(w: &mut W, relay: String, who: String, label: String) {
    let acc = account(&who);
    let mut event = acc.note(&label, 10).await;
    event.sig = Some(Signature::from_byte_array([7; 64]));
    w.named.insert(label, event.clone());
    w.owner().accept(shown_by(event, &relay));
}

#[when(expr = "relay {string} sends {word}'s note {string} with a mismatched id")]
async fn relay_sends_bad_id(w: &mut W, relay: String, who: String, label: String) {
    let acc = account(&who);
    let mut event = acc.note(&label, 10).await;
    event.id = EventId::from_byte_array([9; 32]);
    w.named.insert(label, event.clone());
    w.owner().accept(shown_by(event, &relay));
}

#[when(expr = "relay {string} sends {word}'s valid note {string}")]
async fn relay_sends_valid_note(w: &mut W, relay: String, who: String, label: String) {
    let acc = account(&who);
    let event = acc.note(&label, 10).await;
    w.named.insert(label, event.clone());
    w.owner().accept(shown_by(event, &relay));
}

#[when(
    expr = "relay {string} sends a copy of {string} with matching signature and altered content {string}"
)]
fn relay_sends_matching_sig_altered_content(
    w: &mut W,
    relay: String,
    label: String,
    altered: String,
) {
    let mut copy = w.named_event(&label).clone();
    copy.content = altered;
    w.owner().accept(shown_by(copy, &relay));
}

#[when(expr = "relay {string} sends a copy of {string} with matching signature")]
fn relay_sends_matching_sig(w: &mut W, relay: String, label: String) {
    let copy = w.named_event(&label).clone();
    w.owner().accept(shown_by(copy, &relay));
}

#[when(expr = "relay {string} sends a copy of {string} with a different signature")]
fn relay_sends_different_sig(w: &mut W, relay: String, label: String) {
    let mut copy = w.named_event(&label).clone();
    copy.sig = Some(Signature::from_byte_array([5; 64]));
    w.owner().accept(shown_by(copy, &relay));
}

#[when(expr = "{word}'s unsigned local note {string} arrives without relays")]
async fn unsigned_local_note_arrives(w: &mut W, who: String, label: String) {
    let acc = account(&who);
    let unsigned = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content(&label)
        .created_at(Timestamp::from_secs(10))
        .finalize(acc.public_key())
        .unwrap();
    assert!(unsigned.sig.is_none());
    let signed = acc.sign(unsigned.clone()).await;
    assert_eq!(signed.id, unsigned.id);
    w.named.insert(label, signed);
    w.owner().accept_local(with_relays(unsigned));
}

#[when(expr = "relay {string} sends the signed copy of {string}")]
fn relay_sends_signed_copy(w: &mut W, relay: String, label: String) {
    let signed = w.named_event(&label).clone();
    assert!(signed.sig.is_some());
    w.owner().accept(shown_by(signed, &relay));
}

#[then(expr = "{string} was neither emitted nor stored")]
fn neither_emitted_nor_stored(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    assert!(
        w.batch_changes
            .iter()
            .all(|change| change.event.as_ref().is_none_or(|ev| ev.id() != id)),
        "{label} should not have been emitted"
    );
    assert!(
        w.owner()
            .query(&[FilterSnapshot::new().id(id)], None)
            .unwrap()
            .is_empty(),
        "{label} should not have been stored"
    );
}

#[then(expr = "{string} was emitted and is queryable with relays {string}")]
fn emitted_and_queryable_with_relays(w: &mut W, label: String, relays_csv: String) {
    let id = w.named_event(&label).id;
    let expected = parse_relay_set(&relays_csv);
    assert!(
        w.batch_changes
            .iter()
            .any(|change| change.event.as_ref().is_some_and(|ev| ev.id() == id)),
        "{label} was not emitted"
    );
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(results.len(), 1, "expected 1 stored event for {label}");
    assert_eq!(results[0].relays, expected);
}

#[then(expr = "the latest change for {string} carries content {string} and relay {string}")]
fn latest_change_carries_content_and_relay(
    w: &mut W,
    label: String,
    content: String,
    relay: String,
) {
    let id = w.named_event(&label).id;
    let expected_relay = RelayUrl::parse(&relay).unwrap();
    let change = w
        .batch_changes
        .iter()
        .rev()
        .find(|change| change.event.as_ref().is_some_and(|ev| ev.id() == id))
        .unwrap_or_else(|| panic!("no emitted change found for {label}"));
    let ev = change.event.as_ref().unwrap();
    assert_eq!(ev.event.content, content);
    assert!(ev.relays.contains(&expected_relay));
}

#[then(expr = "querying {string} by id returns content {string} with relays {string}")]
fn query_by_id_content_and_relays(w: &mut W, label: String, content: String, relays_csv: String) {
    let id = w.named_event(&label).id;
    let expected = parse_relay_set(&relays_csv);
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(results.len(), 1, "expected 1 stored event for {label}");
    assert_eq!(results[0].event.content, content);
    assert_eq!(results[0].relays, expected);
}

#[then("no new change was emitted")]
fn no_new_change_emitted(w: &mut W) {
    assert!(
        w.batch_changes.is_empty(),
        "expected no changes, got {:?}",
        w.batch_changes
    );
}

#[then(expr = "{string} was emitted without a signature")]
fn emitted_without_sig(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let ev = w
        .batch_changes
        .iter()
        .find_map(|change| change.event.as_ref().filter(|ev| ev.id() == id))
        .unwrap_or_else(|| panic!("{label} was not emitted"));
    assert!(ev.event.sig.is_none());
}

#[then(expr = "querying {string} by id returns an unsigned event with no relays")]
fn query_returns_unsigned_no_relays(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(results.len(), 1);
    assert!(results[0].event.sig.is_none());
    assert!(results[0].relays.is_empty());
}

#[then(expr = "{string} was emitted with a signature and relay {string}")]
fn emitted_with_sig_and_relay(w: &mut W, label: String, relay: String) {
    let id = w.named_event(&label).id;
    let expected_relay = RelayUrl::parse(&relay).unwrap();
    let ev = w
        .batch_changes
        .iter()
        .find_map(|change| change.event.as_ref().filter(|ev| ev.id() == id))
        .unwrap_or_else(|| panic!("{label} was not emitted"));
    assert!(ev.event.sig.is_some());
    assert!(ev.relays.contains(&expected_relay));
}

#[then(expr = "querying {string} by id returns a signed event with relays {string}")]
fn query_returns_signed_with_relays(w: &mut W, label: String, relays_csv: String) {
    let id = w.named_event(&label).id;
    let expected = parse_relay_set(&relays_csv);
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(results.len(), 1);
    assert!(results[0].event.sig.is_some());
    assert_eq!(results[0].relays, expected);
}

#[then(expr = "looking up {string} via event lookup returns the live signed copy")]
fn lookup_returns_live_signed(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let live = w
        .owner()
        .event(&id)
        .expect("live signed event should be interned");
    assert!(live.sig.is_some());
    let queried = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert!(Arc::ptr_eq(&live, &queried[0].event));
}

// ============================================================================
// User Story 2: Relay merging, live copies, stop & intended relays
// ============================================================================

#[given(expr = "{word}'s local note {string} without relays has been processed")]
async fn local_note_processed(w: &mut W, who: String, label: String) {
    let acc = account(&who);
    let event = acc.note(&label, 10).await;
    w.named.insert(label, event.clone());
    w.owner().accept(with_relays(event));
    w.settle_and_drain();
}

#[when(expr = "publication of {string} is stopped")]
fn stop_publication(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    w.owner().stop_callback()(id);
}

#[when(expr = "intended relays for {string} are updated to {string}")]
fn update_intended_relays(w: &mut W, label: String, relays_csv: String) {
    let id = w.named_event(&label).id;
    let relays = parse_relay_set(&relays_csv);
    w.owner().intention_callback()(id, relays);
}

#[then(expr = "delivery, query, and event lookup for {string} share the same live event instance")]
fn shared_live_event_instance(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let delivered: Vec<Arc<Event>> = w
        .all_changes
        .iter()
        .filter_map(|change| {
            change
                .event
                .as_ref()
                .filter(|ev| ev.id() == id)
                .map(|ev| Arc::clone(&ev.event))
        })
        .collect();
    assert!(
        delivered.len() >= 2,
        "expected at least two deliveries for {label}"
    );
    let first = &delivered[0];
    for copy in &delivered[1..] {
        assert!(Arc::ptr_eq(first, copy), "deliveries did not share Arc");
    }
    let queried = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(queried.len(), 1);
    assert!(
        Arc::ptr_eq(first, &queried[0].event),
        "query did not share Arc"
    );
    let looked_up = w.owner().event(&id).expect("event should be live");
    assert!(
        Arc::ptr_eq(first, &looked_up),
        "event(id) did not share Arc"
    );
}

#[then(expr = "a removal for {string} was emitted")]
fn removal_emitted(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    assert!(
        w.batch_changes
            .iter()
            .any(|change| change.deletes.contains(&id)),
        "expected removal for {label}"
    );
}

#[then(expr = "querying {string} by id returns nothing")]
fn query_by_id_returns_nothing(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    assert!(
        w.owner()
            .query(&[FilterSnapshot::new().id(id)], None)
            .unwrap()
            .is_empty(),
        "expected no query result for {label}"
    );
}

#[then(
    expr = "querying kind {int} restricted to {string} returns {string} with no confirmed relays"
)]
fn query_kind_restricted_returns_no_confirmed(
    w: &mut W,
    kind: u16,
    relays_csv: String,
    label: String,
) {
    let id = w.named_event(&label).id;
    let admitted = parse_relay_set(&relays_csv);
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().kind(kind)], Some(&admitted))
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id(), id);
    assert!(results[0].relays.is_empty());
}

#[then(expr = "querying kind {int} restricted to {string} returns nothing")]
fn query_kind_restricted_returns_nothing(w: &mut W, kind: u16, relays_csv: String) {
    let admitted = parse_relay_set(&relays_csv);
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().kind(kind)], Some(&admitted))
        .unwrap();
    assert!(results.is_empty());
}

// ============================================================================
// User Story 3: Replaceable and addressable ordering
// ============================================================================

#[given(expr = "{word}'s kind {int} event {string} at timestamp {int} has been processed")]
async fn kind_event_processed(w: &mut W, who: String, kind: u16, label: String, at: u64) {
    let acc = account(&who);
    let event = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(kind)
            .set_content(&label)
            .created_at(Timestamp::from_secs(at)),
    )
    .await;
    w.named.insert(label, event.clone());
    w.owner().accept(with_relays(event));
    w.settle_and_drain();
}

#[when(expr = "{word}'s kind {int} event {string} at timestamp {int} arrives")]
async fn kind_event_arrives(w: &mut W, who: String, kind: u16, label: String, at: u64) {
    let acc = account(&who);
    let event = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(kind)
            .set_content(&label)
            .created_at(Timestamp::from_secs(at)),
    )
    .await;
    w.named.insert(label, event.clone());
    w.owner().accept(with_relays(event));
}

#[given(
    expr = "{word}'s addressable kind {int} event {string} with d tag {string} at timestamp {int} has been processed"
)]
async fn addressable_event_processed(
    w: &mut W,
    who: String,
    kind: u16,
    label: String,
    d_tag: String,
    at: u64,
) {
    let acc = account(&who);
    let event = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(kind)
            .set_content(&label)
            .add_tags([Tag::identifier(&d_tag)])
            .created_at(Timestamp::from_secs(at)),
    )
    .await;
    w.named.insert(label, event.clone());
    w.owner().accept(with_relays(event));
    w.settle_and_drain();
}

#[when(
    expr = "{word}'s addressable kind {int} event {string} with d tag {string} at timestamp {int} arrives"
)]
async fn addressable_event_arrives(
    w: &mut W,
    who: String,
    kind: u16,
    label: String,
    d_tag: String,
    at: u64,
) {
    let acc = account(&who);
    let event = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(kind)
            .set_content(&label)
            .add_tags([Tag::identifier(&d_tag)])
            .created_at(Timestamp::from_secs(at)),
    )
    .await;
    w.named.insert(label, event.clone());
    w.owner().accept(with_relays(event));
}

#[then(expr = "{string} was emitted replacing {string} and not superseded")]
fn emitted_replacing(w: &mut W, newer: String, older: String) {
    let newer_id = w.named_event(&newer).id;
    let older_id = w.named_event(&older).id;
    let change = w
        .batch_changes
        .iter()
        .find(|change| change.event.as_ref().is_some_and(|ev| ev.id() == newer_id))
        .unwrap_or_else(|| panic!("{newer} was not emitted"));
    assert_eq!(change.replaces, vec![older_id]);
    assert!(!change.superseded);
}

#[then(expr = "{string} was emitted as superseded without replacing anything")]
fn emitted_superseded(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let change = w
        .batch_changes
        .iter()
        .find(|change| change.event.as_ref().is_some_and(|ev| ev.id() == id))
        .unwrap_or_else(|| panic!("{label} was not emitted"));
    assert!(change.superseded);
    assert!(change.replaces.is_empty());
}

#[then(expr = "neither {string} nor {string} replaced the other")]
fn neither_replaced_the_other(w: &mut W, first: String, second: String) {
    for label in [&first, &second] {
        let id = w.named_event(label).id;
        let change = w
            .batch_changes
            .iter()
            .find(|change| change.event.as_ref().is_some_and(|ev| ev.id() == id))
            .unwrap_or_else(|| panic!("{label} was not emitted"));
        assert!(!change.superseded);
        assert!(change.replaces.is_empty());
    }
}

#[then(expr = "a broad query for kind {int} returns only {string}")]
fn broad_query_returns_only(w: &mut W, kind: u16, label: String) {
    let id = w.named_event(&label).id;
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().kind(kind)], None)
        .unwrap();
    let ids: Vec<EventId> = results.into_iter().map(|r| r.id()).collect();
    assert_eq!(ids, vec![id]);
}

#[then(expr = "a broad query for kind {int} returns both {string} and {string}")]
fn broad_query_returns_both(w: &mut W, kind: u16, first: String, second: String) {
    let expected: BTreeSet<EventId> = [w.named_event(&first).id, w.named_event(&second).id].into();
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().kind(kind)], None)
        .unwrap();
    let actual: BTreeSet<EventId> = results.into_iter().map(|r| r.id()).collect();
    assert_eq!(actual, expected);
}

#[then(expr = "querying {string} by id returns {string}")]
fn query_by_id_returns_event(w: &mut W, label: String, expected: String) {
    let id = w.named_event(&label).id;
    let expected_id = w.named_event(&expected).id;
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id(), expected_id);
}

// ============================================================================
// User Story 4: Resolved deletion markers & coordinate cutoffs
// ============================================================================

#[when(
    expr = "{word}'s local kind 5 deletion {string} at timestamp {int} naming {string} and {string} arrives"
)]
async fn local_deletion_naming_two_arrives(
    w: &mut W,
    who: String,
    label: String,
    at: u64,
    first: String,
    second: String,
) {
    let acc = account(&who);
    let first_id = w.named_event(&first).id;
    let second_id = w.named_event(&second).id;
    let deletion = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(KIND_EVENT_DELETION)
            .add_tags([Tag::event(first_id), Tag::event(second_id)])
            .created_at(Timestamp::from_secs(at)),
    )
    .await;
    w.named.insert(label, deletion.clone());
    w.owner().accept(with_relays(deletion));
}

#[when(
    expr = "{word}'s kind 5 coordinate deletion {string} at timestamp {int} for {word}'s kind {int} arrives"
)]
async fn coord_deletion_arrives(
    w: &mut W,
    who: String,
    label: String,
    at: u64,
    target_who: String,
    kind: u16,
) {
    let acc = account(&who);
    let target_pk = account(&target_who).public_key();
    let coordinate = Coordinate::new(kind, target_pk);
    let deletion = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(KIND_EVENT_DELETION)
            .add_tags([Tag::coordinate(&coordinate, None)])
            .created_at(Timestamp::from_secs(at)),
    )
    .await;
    w.named.insert(label, deletion.clone());
    w.owner().accept(with_relays(deletion));
}

#[then(expr = "{string} is queryable by id")]
fn queryable_by_id(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id(), id);
}

#[then(
    expr = "the change for {string} deletes only {string} and marks {word}-qualified IDs for {string} and {string}"
)]
fn deletion_change_deletes_and_marks_ids(
    w: &mut W,
    del_label: String,
    deleted_label: String,
    author: String,
    first: String,
    second: String,
) {
    let del_id = w.named_event(&del_label).id;
    let deleted_id = w.named_event(&deleted_label).id;
    let first_id = w.named_event(&first).id;
    let second_id = w.named_event(&second).id;
    let author_pk = account(&author).public_key();
    let change = w
        .batch_changes
        .iter()
        .find(|change| change.event.as_ref().is_some_and(|ev| ev.id() == del_id))
        .unwrap_or_else(|| panic!("no change emitted for {del_label}"));
    assert_eq!(change.deletes, vec![deleted_id]);
    assert_eq!(
        change.mark_deleted.iter().cloned().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            DeletionTarget::Id {
                id: first_id,
                author: author_pk,
            },
            DeletionTarget::Id {
                id: second_id,
                author: author_pk,
            },
        ])
    );
}

#[then(
    expr = "the change for {string} deletes {string} and marks a coordinate cutoff for {word}'s kind {int} at timestamp {int}"
)]
fn coord_deletion_change_deletes_and_marks(
    w: &mut W,
    del_label: String,
    deleted_label: String,
    who: String,
    kind: u16,
    at: u64,
) {
    let del_id = w.named_event(&del_label).id;
    let deleted_id = w.named_event(&deleted_label).id;
    let coordinate = Coordinate::new(kind, account(&who).public_key());
    let change = w
        .batch_changes
        .iter()
        .find(|change| change.event.as_ref().is_some_and(|ev| ev.id() == del_id))
        .unwrap_or_else(|| panic!("no change emitted for {del_label}"));
    assert_eq!(change.deletes, vec![deleted_id]);
    assert_eq!(
        change.mark_deleted,
        vec![DeletionTarget::Coordinate {
            coordinate,
            before: Timestamp::from_secs(at),
        }]
    );
}

#[then(expr = "the change for {string} deletes nothing")]
fn deletion_change_deletes_nothing(w: &mut W, del_label: String) {
    let del_id = w.named_event(&del_label).id;
    let change = w
        .batch_changes
        .iter()
        .find(|change| change.event.as_ref().is_some_and(|ev| ev.id() == del_id))
        .unwrap_or_else(|| panic!("no change emitted for {del_label}"));
    assert!(change.deletes.is_empty());
}

#[then(expr = "{string} was emitted and is queryable by id")]
fn emitted_and_queryable_by_id(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    assert!(
        w.batch_changes
            .iter()
            .any(|change| change.event.as_ref().is_some_and(|ev| ev.id() == id)),
        "{label} was not emitted"
    );
    let results = w
        .owner()
        .query(&[FilterSnapshot::new().id(id)], None)
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id(), id);
}

// ============================================================================
// User Story 5: Automatic NIP-40 expiration
// ============================================================================

#[when(expr = "{word}'s note {string} that expired in the past arrives")]
async fn past_expired_note_arrives(w: &mut W, who: String, label: String) {
    let acc = account(&who);
    let event = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content(&label)
            .add_tags([Tag::expiration(Timestamp::from_secs(1))])
            .created_at(Timestamp::from_secs(1)),
    )
    .await;
    w.named.insert(label, event.clone());
    w.owner().accept(with_relays(event));
}

#[when(expr = "{word}'s note {string} with an imminent NIP-40 expiration arrives")]
async fn imminent_expiring_note_arrives(w: &mut W, who: String, label: String) {
    let acc = account(&who);
    let expires_at = Timestamp::from_secs(Timestamp::now().as_secs() + 1);
    let event = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content(&label)
            .add_tags([Tag::expiration(expires_at)])
            .created_at(Timestamp::now()),
    )
    .await;
    w.named.insert(label, event.clone());
    w.owner().accept(with_relays(event));
}

#[when("its expiration deadline passes without further input")]
fn expiration_deadline_passes(w: &mut W) {
    let change = w
        .changes
        .as_ref()
        .unwrap()
        .recv_timeout(TIMEOUT)
        .expect("automatic expiration removal was not emitted");
    w.all_changes.push(change.clone());
    w.last_expiry = Some(change);
}

#[then(expr = "an automatic removal for {string} was emitted")]
fn automatic_removal_emitted(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let expiry = w
        .last_expiry
        .as_ref()
        .expect("wait for expiration deadline first");
    assert!(expiry.event.is_none());
    assert_eq!(expiry.deletes, vec![id]);
}

// ============================================================================
// User Story 6: Nonblocking submission & post-processing continuation
// ============================================================================

#[when(expr = "{word}'s kind 0 event {string} at timestamp {int} is submitted via accept")]
async fn kind0_submitted_via_accept_gated(w: &mut W, who: String, label: String, at: u64) {
    let acc = account(&who);
    let event = sign_builder(
        &acc,
        EventBuilder::new()
            .kind(KIND_METADATA)
            .set_content(&label)
            .created_at(Timestamp::from_secs(at)),
    )
    .await;
    w.named.insert(label, event.clone());
    let owner = w.owner().clone();
    let (returned_tx, returned_rx) = mpsc::channel();
    let producer = std::thread::spawn(move || {
        owner.accept(with_relays(event));
        let _ = returned_tx.send(());
    });
    w.gate_entered
        .as_ref()
        .unwrap()
        .recv_timeout(TIMEOUT)
        .expect("worker did not enter gated cache");
    returned_rx
        .recv_timeout(TIMEOUT)
        .expect("accept blocked on gated cache");
    producer.join().unwrap();
    w.accept_returned_before_release = true;
}

#[then("accept returned before the cache gate was released")]
fn accept_returned_before_gate_released(w: &mut W) {
    assert!(w.accept_returned_before_release);
}

#[when("the cache gate is released")]
fn release_cache_gate(w: &mut W) {
    w.gate_release
        .as_ref()
        .unwrap()
        .send(())
        .expect("failed to release cache gate");
}

#[when(
    expr = "{word}'s valid note {string} is submitted through input record from relay {string} with a continuation"
)]
async fn valid_note_submitted_via_input_record(
    w: &mut W,
    who: String,
    label: String,
    relay: String,
) {
    let acc = account(&who);
    let event = acc.note(&label, 10).await;
    let id = event.id;
    w.named.insert(label.clone(), event.clone());
    let on_change_ids = Arc::clone(&w.on_change_ids);
    let (done_tx, done_rx) = mpsc::channel();
    (w.owner().input().record)(
        shown_by(event, &relay),
        Some(Box::new(move |handled| {
            let emitted_before = on_change_ids.lock().unwrap().contains(&id);
            let _ = done_tx.send((handled, emitted_before));
        })),
    );
    let outcome = done_rx
        .recv_timeout(TIMEOUT)
        .expect("continuation was not called");
    w.continuations.insert(label, outcome);
    w.settle_and_drain();
}

#[when(
    expr = "{word}'s forged note {string} is submitted through input record from relay {string} with a continuation"
)]
async fn forged_note_submitted_via_input_record(
    w: &mut W,
    who: String,
    label: String,
    relay: String,
) {
    let acc = account(&who);
    let mut event = acc.note(&label, 10).await;
    event.content = "tampered".into();
    let id = event.id;
    w.named.insert(label.clone(), event.clone());
    let on_change_ids = Arc::clone(&w.on_change_ids);
    let (done_tx, done_rx) = mpsc::channel();
    (w.owner().input().record)(
        shown_by(event, &relay),
        Some(Box::new(move |handled| {
            let emitted_before = on_change_ids.lock().unwrap().contains(&id);
            let _ = done_tx.send((handled, emitted_before));
        })),
    );
    let outcome = done_rx
        .recv_timeout(TIMEOUT)
        .expect("continuation was not called");
    w.continuations.insert(label, outcome);
    w.settle_and_drain();
}

#[then(
    expr = "the continuation for {string} received the verified event after on_change emitted it"
)]
fn continuation_received_verified_after_on_change(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let (handled, emitted_before) = w
        .continuations
        .get(&label)
        .unwrap_or_else(|| panic!("no continuation recorded for {label}"));
    let ev = handled
        .as_ref()
        .expect("continuation should receive Some(event)");
    assert_eq!(ev.id, id);
    assert!(
        *emitted_before,
        "on_change should have emitted {label} before its continuation ran"
    );
}

#[then(
    expr = "the continuation for {string} received nothing and on_change emitted nothing for it"
)]
fn continuation_received_none_and_silent(w: &mut W, label: String) {
    let id = w.named_event(&label).id;
    let (handled, emitted_before) = w
        .continuations
        .get(&label)
        .unwrap_or_else(|| panic!("no continuation recorded for {label}"));
    assert!(handled.is_none(), "forged event continuation must be None");
    assert!(!*emitted_before, "forged event must not emit on_change");
    assert!(
        w.batch_changes
            .iter()
            .all(|change| change.event.as_ref().is_none_or(|ev| ev.id() != id))
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
