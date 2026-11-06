//! The feed's own behavior, against in-process relays that answer REQs from what they store.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Filter};
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{
    Event, EventId, FilterSnapshot, KIND_EVENT_DELETION, RelayUrl, Tag, Timestamp, matches_filter,
};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Transport, TransportConnection, TransportError,
    TransportSession,
};
use fava_test_support::TestAccount;
use tokio::sync::mpsc;

use super::*;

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

/// What the relays were sent.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sent {
    Req {
        relay: RelayUrl,
        id: String,
        filters: Vec<FilterSnapshot>,
    },
    Close {
        relay: RelayUrl,
        id: String,
    },
}

/// One in-process relay: it stores events and answers a REQ with the newest matching ones up to
/// the filter's limit, then EOSE, like a relay does.
#[derive(Default)]
pub(crate) struct FakeRelay {
    stored: Mutex<Vec<Event>>,
    open: Mutex<BTreeMap<String, Vec<FilterSnapshot>>>,
    incoming: Mutex<Option<mpsc::Sender<Result<RelayMessage, TransportError>>>>,
    /// The REQs a silent world received and has not answered.
    held: Mutex<Vec<(String, Vec<FilterSnapshot>)>>,
    /// The most events the relay returns per filter, whatever the limit asked; 0 for no cap.
    cap: AtomicUsize,
    /// Valid events the relay sends after its answer to every REQ, whether or not the REQ asks
    /// for them.
    strays: Mutex<Vec<Event>>,
}

impl FakeRelay {
    /// Answers a REQ: the newest matching events up to each filter's limit, then EOSE.
    async fn answer(&self, subscription_id: String, filters: &[FilterSnapshot]) {
        let incoming = self.incoming.lock().unwrap().clone().expect("connected");
        let cap = match self.cap.load(Ordering::Acquire) {
            0 => usize::MAX,
            cap => cap,
        };
        let mut answer = BTreeMap::new();
        for filter in filters {
            let mut matching: Vec<Event> = self
                .stored
                .lock()
                .unwrap()
                .iter()
                .filter(|event| matches_filter(event, filter))
                .cloned()
                .collect();
            matching.sort_by_key(|event| (Reverse(event.created_at), event.id));
            matching.truncate(filter.limit.unwrap_or(usize::MAX).min(cap));
            answer.extend(matching.into_iter().map(|event| (event.id, event)));
        }
        // Newest first (NIP-01), the order the feed's cursor relies on.
        let mut answer: Vec<Event> = answer.into_values().collect();
        answer.sort_by_key(|event| (Reverse(event.created_at), event.id));
        answer.extend(self.strays.lock().unwrap().iter().cloned());
        for event in answer {
            incoming
                .send(Ok(RelayMessage::Event {
                    subscription_id: subscription_id.clone(),
                    event,
                }))
                .await
                .unwrap();
        }
        incoming
            .send(Ok(RelayMessage::Eose { subscription_id }))
            .await
            .unwrap();
    }

    /// Answers the REQs a silent world held back.
    async fn answer_held(&self) {
        let held = std::mem::take(&mut *self.held.lock().unwrap());
        for (subscription_id, filters) in held {
            self.answer(subscription_id, &filters).await;
        }
    }

    /// History: stored, never pushed.
    pub(crate) fn store(&self, events: impl IntoIterator<Item = Event>) {
        self.stored.lock().unwrap().extend(events);
    }

    /// A new event: stored and pushed to the REQs it matches.
    pub(crate) async fn push(&self, event: Event) {
        self.stored.lock().unwrap().push(event.clone());
        let matching: Vec<String> = self
            .open
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, filters)| filters.iter().any(|filter| matches_filter(&event, filter)))
            .map(|(id, _)| id.clone())
            .collect();
        let incoming = self.incoming.lock().unwrap().clone().expect("connected");
        for subscription_id in matching {
            incoming
                .send(Ok(RelayMessage::Event {
                    subscription_id,
                    event: event.clone(),
                }))
                .await
                .unwrap();
        }
    }
}

#[derive(Default)]
struct World {
    relays: Mutex<BTreeMap<RelayUrl, Arc<FakeRelay>>>,
    sent: Mutex<Vec<Sent>>,
    /// Relays store REQs but answer nothing.
    silent: AtomicBool,
    /// Relays refuse every REQ with `CLOSED`.
    refuse: AtomicBool,
    /// Relays that cannot be connected to.
    offline: Mutex<BTreeSet<RelayUrl>>,
}

impl World {
    fn relay(&self, url: &RelayUrl) -> Arc<FakeRelay> {
        Arc::clone(self.relays.lock().unwrap().entry(url.clone()).or_default())
    }

    fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }

    /// The REQs that ask for a page: the ones with an `until`.
    fn page_requests(&self) -> Vec<(RelayUrl, String, Vec<FilterSnapshot>)> {
        self.sent()
            .into_iter()
            .filter_map(|sent| match sent {
                Sent::Req { relay, id, filters }
                    if filters.iter().all(|filter| filter.until.is_some()) =>
                {
                    Some((relay, id, filters))
                }
                _ => None,
            })
            .collect()
    }

    fn closed(&self, id: &str) -> bool {
        self.sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Close { id: closed, .. } if closed == id))
    }
}

struct WorldTransport(Arc<World>);

impl Transport for WorldTransport {
    fn connect(&self, url: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        if self.0.offline.lock().unwrap().contains(&url) {
            return Box::pin(async { Err(TransportError::new("connection refused")) });
        }
        let (incoming, received) = mpsc::channel(1000);
        *self.0.relay(&url).incoming.lock().unwrap() = Some(incoming);
        let writer = Arc::new(WorldWriter {
            world: Arc::clone(&self.0),
            url,
        });
        Box::pin(async move {
            Ok(TransportSession {
                connection: writer,
                incoming: received,
            })
        })
    }

    fn document(
        &self,
        _: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Ok(None) })
    }
}

struct WorldWriter {
    world: Arc<World>,
    url: RelayUrl,
}

impl TransportConnection for WorldWriter {
    fn close(&self) {}
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let relay = self.world.relay(&self.url);
        let world = Arc::clone(&self.world);
        let url = self.url.clone();
        Box::pin(async move {
            let incoming = relay.incoming.lock().unwrap().clone().expect("connected");
            match message {
                ClientMessage::Req {
                    subscription_id,
                    filters,
                } => {
                    world.sent.lock().unwrap().push(Sent::Req {
                        relay: url,
                        id: subscription_id.clone(),
                        filters: filters.clone(),
                    });
                    relay
                        .open
                        .lock()
                        .unwrap()
                        .insert(subscription_id.clone(), filters.clone());
                    if world.silent.load(Ordering::Acquire) {
                        relay.held.lock().unwrap().push((subscription_id, filters));
                        return Ok(());
                    }
                    if world.refuse.load(Ordering::Acquire) {
                        incoming
                            .send(Ok(RelayMessage::Closed {
                                subscription_id,
                                message: "rate-limited: slow down".to_owned(),
                            }))
                            .await
                            .unwrap();
                        return Ok(());
                    }
                    relay.answer(subscription_id, &filters).await;
                }
                ClientMessage::Close { subscription_id } => {
                    relay.open.lock().unwrap().remove(&subscription_id);
                    world.sent.lock().unwrap().push(Sent::Close {
                        relay: url,
                        id: subscription_id,
                    });
                }
                ClientMessage::Event(_) => {}
            }
            Ok(())
        })
    }
}

/// Subscriptions and queries pinned to one relay.
pub(crate) struct OnRelay {
    fava: Fava,
    relay: RelayUrl,
}

impl OnRelay {
    pub(crate) fn subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder {
        self.fava
            .subscribe(filters)
            .only_on_relays([self.relay.clone()])
    }

    fn query(&self, filters: impl Into<Vec<Filter>>) -> Vec<Arc<Event>> {
        self.fava
            .query(filters)
            .only_on_relays([self.relay.clone()])
            .get()
    }
}

pub(crate) struct Harness {
    fava: Fava,
    world: Arc<World>,
    pub(crate) alice: TestAccount,
}

impl Harness {
    pub(crate) fn new() -> Self {
        let world = Arc::new(World::default());
        let fava = Fava::new(
            MemoryStore::default(),
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            fava_relay_pools::FavaRelayPools::builder(Arc::new(WorldTransport(Arc::clone(&world)))),
            [],
        )
        .unwrap();
        Self {
            fava,
            world,
            alice: TestAccount::new("alice"),
        }
    }

    fn url(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    pub(crate) fn relay(&self, name: &str) -> Arc<FakeRelay> {
        self.world.relay(&Self::url(name))
    }

    /// Reads from one relay only.
    pub(crate) fn on(&self, name: &str) -> OnRelay {
        OnRelay {
            fava: self.fava.clone(),
            relay: Self::url(name),
        }
    }

    pub(crate) fn alice_notes(&self) -> Filter {
        Filter::new().authors(self.alice.public_key())
    }

    fn alice_snapshot(&self) -> FilterSnapshot {
        FilterSnapshot::new().author(self.alice.public_key())
    }

    pub(crate) async fn notes(&self, times: &[u64]) -> Vec<Event> {
        let mut notes = Vec::new();
        for time in times {
            notes.push(
                self.alice
                    .note(&format!("note {} at {time}", notes.len()), *time)
                    .await,
            );
        }
        notes
    }

    async fn deletion(&self, deleted: &Event, at: u64) -> Event {
        self.alice
            .sign(
                EventBuilder::new()
                    .kind(KIND_EVENT_DELETION)
                    .tag(Tag::parse(["e".to_owned(), deleted.id.to_hex()]).unwrap())
                    .created_at(Timestamp::from_secs(at))
                    .finalize(self.alice.public_key())
                    .unwrap(),
            )
            .await
    }
}

fn ids(events: &Live<Vec<Arc<Event>>>) -> Vec<EventId> {
    events.snapshot().iter().map(|event| event.id).collect()
}

fn times(events: &Live<Vec<Arc<Event>>>) -> Vec<u64> {
    events
        .snapshot()
        .iter()
        .map(|event| event.created_at.as_secs())
        .collect()
}

/// Waits for `condition`, which the feed reaches asynchronously, for up to two seconds.
pub(crate) async fn eventually(what: &str, condition: impl Fn() -> bool) {
    for _ in 0..400 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("did not happen: {what}");
}

#[tokio::test]
async fn merges_sources_into_one_list_newest_first_with_each_event_once() {
    let harness = Harness::new();
    let notes = harness.notes(&[10, 20, 25, 30, 30]).await;
    let (ten, twenty, twenty_five, thirty_a, thirty_b) =
        (&notes[0], &notes[1], &notes[2], &notes[3], &notes[4]);
    harness
        .relay("a")
        .store([ten.clone(), twenty.clone(), thirty_a.clone()]);
    harness
        .relay("b")
        .store([twenty.clone(), twenty_five.clone(), thirty_b.clone()]);

    let feed = Feed::new([
        harness.on("a").subscribe(harness.alice_notes()),
        harness.on("b").subscribe(harness.alice_notes()),
    ]);
    let events = feed.events();

    eventually("five events", || events.snapshot().len() == 5).await;
    let mut tied = [thirty_a.id, thirty_b.id];
    tied.sort();
    assert_eq!(
        ids(&events),
        [tied[0], tied[1], twenty_five.id, twenty.id, ten.id],
        "newest first, ties by id, the event on both relays once"
    );
}

#[tokio::test]
async fn follows_live_arrivals_and_removals_without_refilling() {
    let harness = Harness::new();
    let notes = harness.notes(&[10, 20, 30]).await;
    harness.relay("a").store(notes.clone());
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes())]);
    let events = feed.events();
    eventually("backfill", || events.snapshot().len() == 3).await;

    let arrival = harness.alice.note("arrival", 40).await;
    harness.relay("a").push(arrival.clone()).await;
    eventually("arrival first", || {
        ids(&events).first() == Some(&arrival.id)
    })
    .await;

    let deletion = harness.deletion(&notes[1], 50).await;
    harness.relay("a").push(deletion.clone()).await;
    eventually("deleted event gone", || {
        !ids(&events).contains(&notes[1].id)
    })
    .await;
    assert_eq!(
        ids(&events),
        [deletion.id, arrival.id, notes[2].id, notes[0].id],
        "the deletion event is selected too; no older event takes the deleted one's place"
    );
}

/// Relay A holds 110, 108, 106, 104, 102 and relay B 109, 107, 105, 103, 101; each source's head
/// reads three.
async fn two_relays_with_history(harness: &Harness) -> (Feed, Live<Vec<Arc<Event>>>) {
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104, 102]).await);
    harness
        .relay("b")
        .store(harness.notes(&[109, 107, 105, 103, 101]).await);
    let filter = harness.alice_notes().limit(3);
    let feed = Feed::new([
        harness.on("a").subscribe(filter.clone()),
        harness.on("b").subscribe(filter),
    ]);
    let events = feed.events();
    eventually("both heads", || events.snapshot().len() == 6).await;
    head_answered(&feed).await;
    (feed, events)
}

#[tokio::test]
async fn load_older_asks_only_the_relay_at_the_boundary_from_its_own_oldest_event() {
    let harness = Harness::new();
    let (feed, events) = two_relays_with_history(&harness).await;
    let boundary = feed.boundary();
    assert_eq!(times(&events), [110, 109, 108, 107, 106, 105]);
    assert_eq!(*boundary.snapshot(), Some(Timestamp::from_secs(106)));

    feed.load_older(2);

    eventually("relay A's page", || events.snapshot().len() == 8).await;
    assert_eq!(times(&events), [110, 109, 108, 107, 106, 105, 104, 102]);
    assert_eq!(
        *boundary.snapshot(),
        Some(Timestamp::from_secs(105)),
        "relay B is now the newest"
    );
    let base = harness.alice_snapshot();
    let pages: Vec<_> = harness
        .world
        .page_requests()
        .into_iter()
        .map(|(relay, _, filters)| (relay, filters))
        .collect();
    assert_eq!(
        pages,
        [(
            Harness::url("a"),
            vec![base.clone().until(Timestamp::from_secs(106)).limit(3)]
        )],
        "relay A shows 106 as its oldest, relay B 105: only A is asked"
    );

    feed.load_older(2);

    eventually("relay B's page", || events.snapshot().len() == 10).await;
    assert_eq!(
        times(&events),
        [110, 109, 108, 107, 106, 105, 104, 103, 102, 101]
    );
    assert_eq!(*boundary.snapshot(), Some(Timestamp::from_secs(102)));
}

#[tokio::test]
async fn pages_add_up_across_calls() {
    let harness = Harness::new();
    let (feed, events) = two_relays_with_history(&harness).await;

    feed.load_older(1);
    eventually("relay A's page", || events.snapshot().len() == 7).await;
    feed.load_older(1);
    eventually("relay B's page", || events.snapshot().len() == 8).await;
    feed.load_older(1);
    eventually("relay A's again", || events.snapshot().len() == 9).await;
    assert_eq!(
        times(&events),
        [110, 109, 108, 107, 106, 105, 104, 103, 102]
    );
}

#[tokio::test]
async fn a_page_closes_after_eose_and_a_paged_event_can_still_be_deleted() {
    let harness = Harness::new();
    let (feed, events) = two_relays_with_history(&harness).await;
    let heads: Vec<String> = harness
        .world
        .sent()
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Req { id, .. } => Some(id),
            Sent::Close { .. } => None,
        })
        .collect();

    feed.load_older(2);
    eventually("older pages", || events.snapshot().len() == 8).await;

    let pages = harness.world.page_requests();
    assert_eq!(pages.len(), 1);
    for (_, id, _) in &pages {
        eventually("page closed", || harness.world.closed(id)).await;
    }
    assert!(
        heads.iter().all(|id| !harness.world.closed(id)),
        "the sources' own REQs stay open"
    );

    let paged = events
        .snapshot()
        .iter()
        .find(|event| event.created_at.as_secs() == 104)
        .cloned()
        .unwrap();
    harness
        .relay("a")
        .push(harness.deletion(&paged, 200).await)
        .await;
    eventually("paged event deleted", || !ids(&events).contains(&paged.id)).await;
}

#[tokio::test]
async fn a_relay_that_has_not_answered_its_page_is_not_asked_again_and_does_not_hold_the_boundary()
{
    let harness = Harness::new();
    let (feed, events) = two_relays_with_history(&harness).await;
    harness.world.silent.store(true, Ordering::Release);

    feed.load_older(2);
    feed.load_older(2);
    tokio::time::sleep(Duration::from_millis(50)).await;

    let mut asked: Vec<_> = harness
        .world
        .page_requests()
        .into_iter()
        .map(|(relay, ..)| relay)
        .collect();
    asked.sort();
    assert_eq!(
        asked,
        [Harness::url("a"), Harness::url("b")],
        "A once; its unanswered page does not hold the boundary, so the second call asks B"
    );
    assert_eq!(events.snapshot().len(), 6);
    assert_eq!(
        *feed.boundary().snapshot(),
        Some(Timestamp::from_secs(106)),
        "with both pages in flight the boundary is the newest of them, so an app's call waits"
    );
}

#[tokio::test]
async fn a_live_filter_change_stops_the_pages() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness.relay("a").store([bob.note("bob", 107).await]);
    let authors = harness.alice_notes().limit(2);
    let feed = Feed::new([harness.on("a").subscribe(&authors)]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 2).await;
    harness.world.silent.store(true, Ordering::Release);
    feed.load_older(2);
    eventually("page asked", || harness.world.page_requests().len() == 1).await;
    let (_, page, _) = harness.world.page_requests().remove(0);
    assert!(!harness.world.closed(&page), "silent: no EOSE closed it");

    harness.world.silent.store(false, Ordering::Release);
    authors.authors(bob.public_key());

    eventually("page stopped", || harness.world.closed(&page)).await;
    eventually("list follows the new filters", || times(&events) == [107]).await;
}

#[tokio::test]
async fn a_filter_change_keeps_the_head_and_the_loaded_pages() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness
        .relay("a")
        .store([bob.note("b1", 109).await, bob.note("b2", 105).await]);
    // Bob's events are in the cache, held by another reader; the feed does not hold them.
    let _bob_reader = harness
        .on("a")
        .subscribe(Filter::new().authors(bob.public_key()))
        .start();
    let authors = harness.alice_notes().limit(2);
    let feed = Feed::new([harness.on("a").subscribe(&authors)]);
    let events = feed.events();
    eventually("head", || times(&events) == [110, 108]).await;
    head_answered(&feed).await;
    feed.load_older(2);
    eventually("page", || times(&events) == [110, 108, 106, 104]).await;
    let (head, pages) = {
        let source = &feed.inner.sources[0];
        let head = source.heads.lock().unwrap()[0].key;
        (head, source.pages.0.lock().unwrap().pages.len())
    };
    assert_eq!(pages, 1);
    let page_requests = harness.world.page_requests().len();

    // Following bob: his cached event inside the page's window joins, and his newest joins
    // through the head's new REQ. Nothing is emptied or asked of the relay as a page again.
    authors.authors([harness.alice.public_key(), bob.public_key()]);
    eventually("bob joins head and page", || {
        times(&events) == [110, 109, 108, 106, 105, 104]
    })
    .await;
    assert_eq!(harness.world.page_requests().len(), page_requests);
    {
        let source = &feed.inner.sources[0];
        let heads = source.heads.lock().unwrap();
        assert_eq!((heads.len(), heads[0].key), (1, head), "the head stays");
    }
    assert_eq!(feed.inner.sources[0].pages.0.lock().unwrap().pages.len(), 1);

    // Unfollowing alice: her events leave the head and the page.
    authors.authors(bob.public_key());
    eventually("alice leaves", || times(&events) == [109, 105]).await;
    assert_eq!(feed.inner.sources[0].pages.0.lock().unwrap().pages.len(), 1);
}

#[tokio::test]
async fn a_replaced_page_keeps_the_held_events_that_still_match() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness.relay("a").store([
        bob.note("b1", 109).await,
        bob.note("b2", 107).await,
        bob.note("b3", 105).await,
    ]);
    let _bob_reader = harness
        .on("a")
        .subscribe(Filter::new().authors(bob.public_key()))
        .start();
    let authors = harness.alice_notes().limit(2);
    let feed = Feed::new([harness.on("a").subscribe(&authors)]);
    let events = feed.events();
    eventually("head", || times(&events) == [110, 108]).await;
    head_answered(&feed).await;
    feed.load_older(2);
    eventually("page", || times(&events) == [110, 108, 106, 104]).await;

    // The page's window now holds bob's newer notes, which fill its limit of 3 (108, 107, 106).
    // Alice's note at 104 is below them: only the copy restricted to the held ids keeps it.
    authors.authors([harness.alice.public_key(), bob.public_key()]);
    eventually("alice's held note stays", || {
        times(&events) == [110, 109, 108, 107, 106, 104]
    })
    .await;
}

#[tokio::test]
async fn dropping_the_feed_ends_its_relay_demand() {
    let harness = Harness::new();
    harness.relay("a").store(harness.notes(&[10]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes())]);
    let events = feed.events();
    eventually("backfill", || events.snapshot().len() == 1).await;
    drop(feed);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        harness
            .world
            .sent()
            .iter()
            .all(|sent| !matches!(sent, Sent::Close { .. })),
        "the events value still keeps the feed open"
    );

    drop(events);

    eventually("demand closed", || {
        harness
            .world
            .sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Close { .. }))
    })
    .await;
}

#[tokio::test]
async fn a_page_brings_in_events_the_cache_already_holds() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[105, 104, 103, 102, 101]).await);
    // Something else reads everything from the relay, so the cache holds all five.
    let everything = harness.on("a").subscribe(harness.alice_notes()).start();
    let filters = harness.alice_notes();
    eventually("cache filled", || {
        harness.on("a").query(&filters).len() == 5
    })
    .await;
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(3))]);
    let events = feed.events();
    assert_eq!(times(&events), [105, 104, 103]);
    head_answered(&feed).await;

    feed.load_older(2);

    eventually("the page", || events.snapshot().len() == 5).await;
    assert_eq!(times(&events), [105, 104, 103, 102, 101]);
    drop(everything);
}

#[tokio::test]
async fn events_at_the_boundary_second_that_missed_the_previous_page_are_loaded() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 108, 108, 106]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 2).await;
    assert_eq!(times(&events), [110, 108]);
    head_answered(&feed).await;

    feed.load_older(2);

    eventually("both other events of the boundary second", || {
        times(&events) == [110, 108, 108, 108]
    })
    .await;
}

#[tokio::test]
async fn a_page_requested_during_a_filter_change_does_not_outlive_it() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness.relay("a").store([bob.note("bob", 107).await]);
    let authors = harness.alice_notes().limit(2);
    let feed = Feed::new([harness.on("a").subscribe(&authors)]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 2).await;
    head_answered(&feed).await;

    authors.authors(bob.public_key());
    feed.load_older(2);

    eventually("list follows the new filters", || times(&events) == [107]).await;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert_eq!(times(&events), [107], "no page of the old filters stays");
    }
}

#[tokio::test]
async fn a_late_change_from_a_dropped_page_is_ignored() {
    let harness = Harness::new();
    let note = harness.alice.note("late", 100).await;
    let mut state = State::default();
    let key = Key { source: 0, id: 1 };
    state.open(key);
    state.drop_key(key);

    let changed = state.apply(
        key,
        ObservationChange {
            added_or_updated: [Arc::new(note)].into_iter().collect(),
            removed: Default::default(),
        },
    );

    assert!(!changed);
    assert!(state.entries.is_empty(), "no entry nobody can release");
}

#[tokio::test]
async fn each_filter_of_a_source_is_paged_from_its_own_cursor() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106]).await);
    harness.relay("a").store([bob.note("bob", 1100).await]);
    let feed = Feed::new([harness.on("a").subscribe(vec![
        harness.alice_notes().limit(2),
        Filter::new()
            .authors(bob.public_key())
            .since(Timestamp::from_secs(1000)),
    ])]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 3).await;
    head_answered(&feed).await;

    let boundary = feed.boundary();
    assert_eq!(*boundary.snapshot(), Some(Timestamp::from_secs(1100)));

    feed.load_older(2);

    // Bob's filter is at the boundary: it is asked, finds only the event it holds, is asked
    // once more one second below and ends, with no second call. Alice's is then the newest.
    eventually("bob's filter ended", || {
        *boundary.snapshot() == Some(Timestamp::from_secs(108))
    })
    .await;
    assert!(
        harness
            .world
            .page_requests()
            .iter()
            .all(|(_, _, filters)| filters.len() == 1
                && filters[0]
                    .authors
                    .as_ref()
                    .is_some_and(|a| a.contains(&bob.public_key()))),
        "only bob's filter was asked"
    );
    feed.load_older(2);
    eventually("alice's page", || times(&events) == [1100, 110, 108, 106]).await;
    let alice_page = harness
        .world
        .page_requests()
        .into_iter()
        .find(|(_, _, filters)| {
            filters[0]
                .authors
                .as_ref()
                .is_some_and(|a| a.contains(&harness.alice.public_key()))
        })
        .unwrap();
    assert_eq!(
        alice_page.2[0].until,
        Some(Timestamp::from_secs(108)),
        "alice's filter pages from the last event the relay sent on it"
    );
}

#[tokio::test]
async fn a_relay_is_paged_from_what_it_returned_to_the_feed_not_from_older_cached_events() {
    let harness = Harness::new();
    harness.relay("a").store(
        harness
            .notes(&[205, 204, 203, 202, 201, 200, 150, 140, 102, 101])
            .await,
    );
    // An earlier session read last week's notes from the relay: the cache holds them as shown by it.
    let earlier = harness
        .on("a")
        .subscribe(harness.alice_notes().until(Timestamp::from_secs(105)))
        .start();
    let old = harness.alice_notes().until(Timestamp::from_secs(105));
    eventually("cache holds the old notes", || {
        harness.on("a").query(&old).len() == 2
    })
    .await;
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(3))]);
    let events = feed.events();
    eventually("head and its backfill", || {
        times(&events) == [205, 204, 203, 102, 101]
    })
    .await;
    head_answered(&feed).await;

    feed.load_older(3);

    eventually("the notes between", || {
        times(&events) == [205, 204, 203, 202, 201, 200, 102, 101]
    })
    .await;
    // The earlier session's read (also bounded by `until`) is not a page: pages have a limit.
    let pages: Vec<_> = harness
        .world
        .page_requests()
        .into_iter()
        .filter(|(.., filters)| filters[0].limit.is_some())
        .collect();
    assert_eq!(pages.len(), 1);
    assert_eq!(
        pages[0].2,
        vec![
            harness
                .alice_snapshot()
                .until(Timestamp::from_secs(203))
                .limit(3 + 1)
        ],
        "from the oldest event the relay returned to the head, one extra for the one held at 203"
    );
    drop(earlier);
}

#[tokio::test]
async fn a_page_that_repeats_the_previous_one_is_probed_one_second_below_once_then_the_relay_ends()
{
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 2).await;
    head_answered(&feed).await;

    feed.load_older(2);
    eventually("last note", || times(&events) == [110, 108, 106]).await;
    eventually("page done", || {
        harness.world.closed(&harness.world.page_requests()[0].1)
    })
    .await;
    // The relay returns the second 106 again: the same page as the previous one.
    feed.load_older(2);
    eventually("a repeated page", || {
        harness.world.page_requests().len() == 2
    })
    .await;
    eventually("repeated page done", || {
        harness.world.closed(&harness.world.page_requests()[1].1)
    })
    .await;
    feed.load_older(2);
    eventually("the probe", || harness.world.page_requests().len() == 3).await;
    assert_eq!(
        harness.world.page_requests()[2].2,
        vec![
            harness
                .alice_snapshot()
                .until(Timestamp::from_secs(105))
                .limit(2)
        ],
        "one second below the repeated cursor"
    );
    eventually("probe done", || {
        harness.world.closed(&harness.world.page_requests()[2].1)
    })
    .await;
    feed.load_older(2);

    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert_eq!(
            harness.world.page_requests().len(),
            3,
            "end of that relay's history"
        );
    }
}

#[tokio::test]
async fn a_relay_that_caps_the_limit_is_probed_below_the_second_it_cannot_finish() {
    let harness = Harness::new();
    // Three notes at 108, and the relay returns at most two per request.
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 108, 108, 106]).await);
    harness.relay("a").cap.store(2, Ordering::Release);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let events = feed.events();
    eventually("head", || times(&events) == [110, 108]).await;
    head_answered(&feed).await;

    for (calls, wanted) in [
        (1, vec![110, 108, 108]),
        (2, vec![110, 108, 108]),
        (3, vec![110, 108, 108, 106]),
    ] {
        feed.load_older(2);
        eventually("page asked", || {
            harness.world.page_requests().len() == calls
        })
        .await;
        eventually("page done", || {
            harness
                .world
                .closed(&harness.world.page_requests()[calls - 1].1)
        })
        .await;
        eventually("list", || times(&events) == wanted).await;
    }
}

#[tokio::test]
async fn a_refused_page_is_asked_again_by_the_next_call() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let events = feed.events();
    eventually("head", || times(&events) == [110, 108]).await;
    head_answered(&feed).await;
    harness.world.refuse.store(true, Ordering::Release);

    feed.load_older(2);
    eventually("page asked", || harness.world.page_requests().len() == 1).await;
    eventually("page refused", || {
        feed.inner.sources[0]
            .pages
            .0
            .lock()
            .unwrap()
            .pages
            .iter()
            .all(|page| page.done.is_set())
    })
    .await;
    harness.world.refuse.store(false, Ordering::Release);
    feed.load_older(2);

    eventually("the same page is asked again", || {
        harness.world.page_requests().len() == 2
    })
    .await;
    eventually("older events", || times(&events) == [110, 108, 106, 104]).await;
}

#[tokio::test]
async fn only_the_pages_of_a_relay_whose_request_left_are_dropped() {
    let harness = Harness::new();
    let (a, b) = (Harness::url("a"), Harness::url("b"));
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness
        .relay("b")
        .store(harness.notes(&[109, 107, 105, 103]).await);
    let feed = Feed::new([harness
        .fava
        .subscribe(harness.alice_notes().limit(2))
        .only_on_relays([a.clone(), b.clone()])]);
    let events = feed.events();
    eventually("head", || times(&events) == [110, 109, 108, 107]).await;
    head_answered(&feed).await;
    feed.load_older(2);
    eventually("relay a's page", || events.snapshot().len() == 6).await;
    feed.load_older(2);
    eventually("relay b's page", || events.snapshot().len() == 8).await;
    let source = &feed.inner.sources[0];
    let (head, current) = {
        let heads = source.heads.lock().unwrap();
        (heads[0].key, heads[0].subscription.requests().snapshot())
    };
    let page_relays = |source: &OpenSource| -> Vec<RelayUrl> {
        let mut relays: Vec<_> = source
            .pages
            .0
            .lock()
            .unwrap()
            .pages
            .iter()
            .map(|page| page.lane.relay.clone())
            .collect();
        relays.sort();
        relays
    };

    // The requests set again, as a route refresh does: new values, same relays and filters.
    let again: Arc<[RelayRequest]> = current.iter().cloned().collect();
    assert!(
        source
            .pages
            .retain(head, &fava_live::Value::new(again).live())
            .is_empty()
    );
    assert_eq!(page_relays(source), [a.clone(), b.clone()]);

    // Relay b's filters change and relay a's stay: both pages stay (A20).
    let rerouted: Arc<[RelayRequest]> = current
        .iter()
        .cloned()
        .map(|mut request| {
            if request.relay.url() == &b {
                request.filters = Arc::from(vec![harness.alice_snapshot().limit(5)]);
            }
            request
        })
        .collect();
    assert!(
        source
            .pages
            .retain(head, &fava_live::Value::new(rerouted).live())
            .is_empty()
    );
    assert_eq!(page_relays(source), [a.clone(), b.clone()]);

    // Relay b leaves: its page goes.
    let only_a: Arc<[RelayRequest]> = current
        .iter()
        .filter(|request| request.relay.url() == &a)
        .cloned()
        .collect();
    let dropped = source
        .pages
        .retain(head, &fava_live::Value::new(only_a).live());
    assert_eq!(
        dropped
            .iter()
            .map(|page| &page.lane.relay)
            .collect::<Vec<_>>(),
        [&b]
    );
    assert_eq!(page_relays(source), std::slice::from_ref(&a));

    // Relay a leaves: its page goes too.
    let dropped = source.pages.retain(
        head,
        &fava_live::Value::new(Arc::<[RelayRequest]>::from([])).live(),
    );
    assert_eq!(dropped.len(), 1);
    assert!(page_relays(source).is_empty());
}

#[tokio::test]
async fn a_call_before_the_head_answers_is_sent_when_it_does() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness.world.silent.store(true, Ordering::Release);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let events = feed.events();
    eventually("head asked", || {
        !harness.relay("a").held.lock().unwrap().is_empty()
    })
    .await;

    feed.load_older(2);
    harness.world.silent.store(false, Ordering::Release);
    harness.relay("a").answer_held().await;

    eventually("the waiting call went out", || {
        times(&events) == [110, 108, 106, 104]
    })
    .await;
}

#[tokio::test]
async fn a_call_while_a_page_is_in_flight_is_sent_when_it_answers_and_the_latest_count_wins() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104, 102]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let events = feed.events();
    eventually("head", || times(&events) == [110, 108]).await;
    head_answered(&feed).await;
    harness.world.silent.store(true, Ordering::Release);
    feed.load_older(1);
    eventually("page held", || {
        !harness.relay("a").held.lock().unwrap().is_empty()
    })
    .await;

    feed.load_older(5);
    feed.load_older(3);
    harness.world.silent.store(false, Ordering::Release);
    harness.relay("a").answer_held().await;

    eventually("the second page went out", || {
        harness.world.page_requests().len() == 2
    })
    .await;
    assert!(
        // The latest count, 3, plus the events held at the cursor second (0 or 1, depending on
        // whether the first page's events reached the list before it was answered).
        matches!(harness.world.page_requests()[1].2[0].limit, Some(3 | 4)),
        "not the 5 of the replaced call, nor the 1 of the first"
    );
    eventually("loaded", || times(&events) == [110, 108, 106, 104, 102]).await;
}

#[tokio::test]
async fn a_head_is_never_a_late_joiner_of_an_equal_request() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    // Another reader asked the relay for the same filters and has had its EOSE.
    let other = harness
        .on("a")
        .subscribe(harness.alice_notes().limit(2))
        .start();
    eventually("the other reader is answered", || {
        other
            .requests()
            .snapshot()
            .iter()
            .all(|request| request.progress.snapshot().eose)
    })
    .await;
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let events = feed.events();
    head_answered(&feed).await;

    feed.load_older(2);

    eventually("the page", || times(&events) == [110, 108, 106, 104]).await;
}

#[tokio::test]
async fn the_cursor_passes_over_a_last_frame_the_feed_does_not_hold() {
    let harness = Harness::new();
    let mut notes = harness.notes(&[110, 108, 106, 104]).await;
    // The relay's last frame before EOSE is an event the feed rejects: its id does not match.
    notes[2].content = "tampered".into();
    harness.relay("a").store(notes);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(3))]);
    let events = feed.events();
    head_answered(&feed).await;
    eventually("head", || times(&events) == [110, 108]).await;

    feed.load_older(1);

    eventually("page asked", || harness.world.page_requests().len() == 1).await;
    assert_eq!(
        harness.world.page_requests()[0].2[0].until,
        Some(Timestamp::from_secs(108)),
        "from the last frame the feed holds"
    );
}

#[tokio::test]
async fn the_cursor_ignores_a_valid_last_frame_the_request_does_not_select() {
    let harness = Harness::new();
    let relay = harness.relay("a");
    relay.store(harness.notes(&[110, 108, 106, 104]).await);
    // The relay's last frame before EOSE is a valid, kept event by someone the filter does not
    // name, older than everything else.
    let stray = TestAccount::new("bob").note("not asked for", 50).await;
    relay.strays.lock().unwrap().push(stray);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(3))]);
    let events = feed.events();
    head_answered(&feed).await;
    eventually("head", || times(&events) == [110, 108, 106]).await;

    feed.load_older(1);

    eventually("page asked", || harness.world.page_requests().len() == 1).await;
    assert_eq!(
        harness.world.page_requests()[0].2[0].until,
        Some(Timestamp::from_secs(106)),
        "from the oldest event the head selects, not the stray one"
    );
}

#[tokio::test]
async fn a_relay_whose_whole_answer_is_unreadable_reads_as_exhausted() {
    let harness = Harness::new();
    let mut notes = harness.notes(&[110, 108]).await;
    for note in &mut notes {
        note.content = "tampered".into();
    }
    harness.relay("a").store(notes);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    head_answered(&feed).await;

    feed.load_older(2);

    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert!(harness.world.page_requests().is_empty());
    }
}

/// Waits until every source's head request has been answered: `load_older` pages from answers.
async fn head_answered(feed: &Feed) {
    eventually("every head answered", || {
        feed.inner.sources.iter().all(|source| {
            let heads = source.heads.lock().unwrap();
            !heads.is_empty()
                && heads.iter().all(|head| {
                    let requests = head.subscription.requests().snapshot();
                    !requests.is_empty()
                        && requests.iter().all(|request| {
                            request.progress.snapshot().eose
                                && source
                                    .answers
                                    .lock()
                                    .unwrap()
                                    .get(&Lane {
                                        head: head.key,
                                        relay: request.relay.url().clone(),
                                    })
                                    .is_some_and(|answer| answer.resolved)
                        })
                })
        })
    })
    .await;
}

/// The row of the feed's only subscription for relay `name`.
fn row(feed: &Feed, name: &str) -> RelayPaging {
    feed.relays()
        .snapshot()
        .iter()
        .find(|row| row.relay == Harness::url(name))
        .unwrap_or_else(|| panic!("no row for {name}"))
        .clone()
}

#[tokio::test]
async fn relays_show_the_head_the_pages_the_cursor_and_the_end() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106]).await);
    harness.world.silent.store(true, Ordering::Release);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let relays = feed.relays();
    eventually("a row", || relays.snapshot().len() == 1).await;
    eventually("connected", || {
        row(&feed, "a").status == RelayStatus::Loading
    })
    .await;
    assert_eq!(
        row(&feed, "a"),
        RelayPaging {
            subscription: 0,
            relay: Harness::url("a"),
            head_answered: false,
            pages: 0,
            cursor: None,
            status: RelayStatus::Loading,
        }
    );

    harness.world.silent.store(false, Ordering::Release);
    harness.relay("a").answer_held().await;
    eventually("ready", || row(&feed, "a").status == RelayStatus::Ready).await;
    let ready = row(&feed, "a");
    assert!(ready.head_answered);
    assert_eq!(ready.pages, 0);
    assert_eq!(ready.cursor, Some(Timestamp::from_secs(108)));

    feed.load_older(2);
    eventually("one page", || row(&feed, "a").pages == 1).await;
    eventually("ready again", || {
        row(&feed, "a").status == RelayStatus::Ready
    })
    .await;
    assert_eq!(row(&feed, "a").cursor, Some(Timestamp::from_secs(106)));

    // The relay repeats its page, then answers the probe with nothing: the end.
    for _ in 0..2 {
        let asked = harness.world.page_requests().len();
        feed.load_older(2);
        eventually("page asked", || harness.world.page_requests().len() > asked).await;
        let page = harness.world.page_requests().len();
        eventually("page done", || {
            harness
                .world
                .closed(&harness.world.page_requests()[page - 1].1)
        })
        .await;
    }
    eventually("ended", || row(&feed, "a").status == RelayStatus::Ended).await;
    assert_eq!(row(&feed, "a").cursor, None);
    assert_eq!(row(&feed, "a").pages, 3);
}

#[tokio::test]
async fn a_head_that_asked_for_no_stored_events_is_paged_down_from_now() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106]).await);
    let before = Timestamp::now();
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(0))]);
    let events = feed.events();
    head_answered(&feed).await;
    eventually("ready", || row(&feed, "a").status == RelayStatus::Ready).await;
    assert!(
        row(&feed, "a")
            .cursor
            .is_some_and(|cursor| cursor >= before)
    );
    assert!(times(&events).is_empty());

    feed.load_older(2);
    eventually("page", || times(&events) == [110, 108]).await;
    let (_, _, filters) = harness.world.page_requests()[0].clone();
    assert_eq!(filters[0].limit, Some(2));
    assert!(filters[0].until.is_some_and(|until| until >= before));
    eventually("ready again", || {
        row(&feed, "a").cursor == Some(Timestamp::from_secs(108))
    })
    .await;
}

#[tokio::test]
async fn a_relay_that_closes_the_head_or_a_page_shows_its_message() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness.world.refuse.store(true, Ordering::Release);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    let closed = RelayStatus::Closed("rate-limited: slow down".to_owned());
    eventually("head closed", || row(&feed, "a").status == closed).await;
    assert!(!row(&feed, "a").head_answered);

    // A page the relay refuses after a good head shows the message too, and the next call asks it
    // again.
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    let feed = Feed::new([harness.on("a").subscribe(harness.alice_notes().limit(2))]);
    eventually("ready", || row(&feed, "a").status == RelayStatus::Ready).await;
    harness.world.refuse.store(true, Ordering::Release);
    feed.load_older(2);
    eventually("page refused", || row(&feed, "a").status == closed).await;
    assert_eq!(row(&feed, "a").pages, 0);
    harness.world.refuse.store(false, Ordering::Release);
    feed.load_older(2);
    eventually("page loaded", || {
        row(&feed, "a").pages == 1 && row(&feed, "a").status == RelayStatus::Ready
    })
    .await;
}

#[tokio::test]
async fn an_unreachable_relay_is_not_connected_while_the_others_fill_the_feed() {
    let harness = Harness::new();
    harness.relay("a").store(harness.notes(&[110, 108]).await);
    harness
        .world
        .offline
        .lock()
        .unwrap()
        .insert(Harness::url("down"));
    let feed = Feed::new([
        harness.on("a").subscribe(harness.alice_notes()),
        harness.on("down").subscribe(harness.alice_notes()),
    ]);
    let events = feed.events();
    eventually("events", || times(&events) == [110, 108]).await;
    eventually("rows", || feed.relays().snapshot().len() == 2).await;
    let rows = feed.relays().snapshot();
    assert_eq!(rows[0].subscription, 0);
    assert_eq!(rows[1].subscription, 1);
    assert_eq!(rows[1].status, RelayStatus::NotConnected);
    eventually("a ready", || row(&feed, "a").status == RelayStatus::Ready).await;
}

#[tokio::test]
async fn callbacks_on_the_builder_run_beside_the_feeds_on_heads_and_pages() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (first, second) = (Arc::clone(&seen), Arc::clone(&seen));
    let builder = harness
        .on("a")
        .subscribe(harness.alice_notes().limit(2))
        .on_event_seen(move |event, relay| first.lock().unwrap().push((1, event.id, relay.clone())))
        .on_event_seen(move |event, relay| {
            second.lock().unwrap().push((2, event.id, relay.clone()))
        });
    let feed = Feed::new([builder]);
    let events = feed.events();
    eventually("head", || times(&events) == [110, 108]).await;
    head_answered(&feed).await;
    feed.load_older(2);
    eventually("page", || times(&events) == [110, 108, 106, 104]).await;
    let seen = seen.lock().unwrap();
    for id in ids(&events) {
        for hook in [1, 2] {
            assert!(
                seen.iter().any(|(by, seen_id, relay)| *by == hook
                    && *seen_id == id
                    && *relay == Harness::url("a")),
                "hook {hook} did not see {id}"
            );
        }
    }
}

#[tokio::test]
async fn a_page_waiting_for_its_relay_sends_nothing_more_after_a_filter_change() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    harness.relay("a").store([bob.note("bob", 107).await]);
    let authors = harness.alice_notes().limit(2);
    let feed = Feed::new([harness.on("a").subscribe(&authors)]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 2).await;
    head_answered(&feed).await;
    harness.world.silent.store(true, Ordering::Release);
    feed.load_older(2);
    eventually("page asked", || harness.world.page_requests().len() == 1).await;
    let (_, page, _) = harness.world.page_requests().remove(0);

    authors.authors(bob.public_key());

    eventually("page closed", || harness.world.closed(&page)).await;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(5)).await;
        assert_eq!(
            harness.world.page_requests().len(),
            1,
            "the closed page asked the relay again with the new filter"
        );
    }
}

#[tokio::test]
async fn a_page_marked_done_before_its_subscription_is_attached_is_closed_when_it_is() {
    let harness = Harness::new();
    let bob = TestAccount::new("bob");
    harness
        .relay("a")
        .store(harness.notes(&[110, 108, 106, 104]).await);
    let authors = harness.alice_notes().limit(2);
    let feed = Feed::new([harness.on("a").subscribe(&authors)]);
    let events = feed.events();
    eventually("head", || events.snapshot().len() == 2).await;
    head_answered(&feed).await;
    let source = &feed.inner.sources[0];
    let (head, requests) = {
        let heads = source.heads.lock().unwrap();
        (heads[0].key, heads[0].subscription.requests())
    };
    let request = requests.snapshot()[0].clone();
    // A page whose subscription has not been attached yet.
    let (slot, done) = (Arc::new(OnceLock::new()), Arc::new(Done::default()));
    let key = Key {
        source: source.index,
        id: 9_999,
    };
    source.shared.state.lock().unwrap().open(key);
    let lane = Lane {
        head,
        relay: request.relay.url().clone(),
    };
    let page = Page {
        key,
        lane,
        base: Arc::clone(&request.filters),
        until: Timestamp::from_secs(105),
        limit: 2,
        count: 2,
        subscription: Arc::clone(&slot),
        done: Arc::clone(&done),
    };
    assert!(source.pages.add(page, &requests).is_none());

    // The filter change marks the page done while the slot is empty.
    authors.authors(bob.public_key());
    eventually("page marked done", || done.is_set()).await;
    assert!(slot.get().is_none());

    let started = Arc::new(
        harness
            .on("a")
            .subscribe(
                harness
                    .alice_notes()
                    .until(Timestamp::from_secs(105))
                    .limit(2),
            )
            .start(),
    );
    eventually("page asked", || harness.world.page_requests().len() == 1).await;
    let (_, id, _) = harness.world.page_requests().remove(0);
    source.attach(key, (&slot, &done), started);

    eventually("page closed", || harness.world.closed(&id)).await;
}

mod boundary;
mod changes;
