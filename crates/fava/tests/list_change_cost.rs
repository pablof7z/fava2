//! What a 1000-key kind-3 list costs on the wire when it arrives, gains a key and loses a key,
//! with the list feeding a note subscription's `authors`: over three pinned relays, and over 20
//! write relays chosen by outbox routing (A37).
//! `cargo test -p fava --test list_change_cost -- --nocapture` prints the numbers.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fava::{Fava, Filter};
use fava_event_builder::{Draft, EventBuilder};
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_primitives::{Event, Kind, PublicKey, RelayUrl, Tag, Timestamp};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Transport, TransportConnection, TransportError,
    TransportSession, encode,
};
use fava_router_outbox::OutboxRouter;
use fava_routing::Routers;
use fava_test_support::TestAccount;
use tokio::sync::mpsc;

#[derive(Clone, Default)]
struct NoPublications;

impl PublicationStore for NoPublications {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }
    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

type Log = Arc<Mutex<Vec<(Instant, RelayUrl, ClientMessage)>>>;
type Incoming = Arc<Mutex<BTreeMap<RelayUrl, mpsc::Sender<Result<RelayMessage, TransportError>>>>>;
type RelayLists = Arc<BTreeMap<PublicKey, Event>>;

/// Accepts every connection and records every message written, per relay. Every relay answers
/// every `REQ` with `EOSE`, which lets a growing filter fold back into one REQ (relays A57); the
/// indexer also answers every kind-10002 lookup with the relay lists it was given.
#[derive(Clone)]
struct Recording {
    log: Log,
    incoming: Incoming,
    indexer: RelayUrl,
    lists: RelayLists,
}

struct Writer {
    url: RelayUrl,
    log: Log,
    reply: mpsc::Sender<Result<RelayMessage, TransportError>>,
    /// The relay lists the indexer answers with; `None` on every other relay.
    lists: Option<RelayLists>,
}

impl TransportConnection for Writer {
    fn close(&self) {}
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        if let ClientMessage::Req {
            subscription_id,
            filters,
        } = &message
        {
            let found: Vec<Event> = self
                .lists
                .iter()
                .flat_map(|lists| {
                    filters
                        .iter()
                        .filter(|filter| {
                            filter
                                .kinds
                                .as_ref()
                                .is_some_and(|kinds| kinds.contains(&Kind::RELAY_LIST))
                        })
                        .flat_map(|filter| filter.authors.iter().flatten())
                        .filter_map(|author| lists.get(author).cloned())
                })
                .collect();
            let (reply, subscription_id) = (self.reply.clone(), subscription_id.clone());
            tokio::spawn(async move {
                for event in found {
                    let _ = reply
                        .send(Ok(RelayMessage::Event {
                            subscription_id: subscription_id.clone(),
                            event,
                        }))
                        .await;
                }
                let _ = reply.send(Ok(RelayMessage::Eose { subscription_id })).await;
            });
        }
        self.log
            .lock()
            .unwrap()
            .push((Instant::now(), self.url.clone(), message));
        Box::pin(async { Ok(()) })
    }
}

impl Transport for Recording {
    fn connect(&self, url: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let (sender, incoming) = mpsc::channel(4096);
        self.incoming
            .lock()
            .unwrap()
            .insert(url.clone(), sender.clone());
        let lists = (url == self.indexer).then(|| Arc::clone(&self.lists));
        let writer = Arc::new(Writer {
            url,
            log: Arc::clone(&self.log),
            reply: sender,
            lists,
        });
        Box::pin(async move {
            Ok(TransportSession {
                connection: writer,
                incoming,
            })
        })
    }
    fn document(
        &self,
        _: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("no document")) })
    }
}

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

async fn contact_list(me: &TestAccount, at: u64, followed: &[PublicKey]) -> Event {
    let event = EventBuilder::new()
        .kind(Kind::CONTACT_LIST)
        .add_tags(followed.iter().map(|key| Tag::public_key(*key)))
        .created_at(Timestamp::from_secs(at))
        .finalize(me.public_key())
        .unwrap();
    me.sign(event).await
}

/// What one list event cost: the messages written after it.
#[derive(Debug)]
struct Cost {
    /// Per relay, the author count of each note REQ.
    note_reqs: BTreeMap<RelayUrl, Vec<usize>>,
    closes: BTreeMap<RelayUrl, usize>,
    /// Bytes of the `REQ` and `CLOSE` frames written, without the relay-list lookups.
    bytes: usize,
    /// From the list event reaching the app to the last note REQ written.
    reflected: Duration,
}

impl Cost {
    fn reqs(&self) -> usize {
        self.note_reqs.values().map(Vec::len).sum()
    }
    fn closed(&self) -> usize {
        self.closes.values().sum()
    }
    fn keys(&self) -> usize {
        self.note_reqs.values().flatten().sum()
    }
}

fn is_note_req(message: &ClientMessage) -> bool {
    matches!(message, ClientMessage::Req { filters, .. } if filters.iter().any(|filter| {
        filter.kinds.as_ref().is_some_and(|kinds| kinds.contains(&Kind::TEXT_NOTE))
    }))
}

/// The author count of every note REQ written after `from`, summed.
fn note_authors_since(log: &Log, from: usize) -> usize {
    log.lock().unwrap()[from..]
        .iter()
        .filter(|(_, _, message)| is_note_req(message))
        .filter_map(|(_, _, message)| match message {
            ClientMessage::Req { filters, .. } => Some(filters),
            _ => None,
        })
        .flat_map(|filters| filters.iter())
        .filter_map(|filter| filter.authors.as_ref())
        .map(|authors| authors.len())
        .sum()
}

/// Waits for the relay traffic after `from` to go quiet. It first waits until the note REQs
/// written since `from` ask for `expected_authors` authors in all, however long routing takes on a
/// loaded machine; with none expected it waits long enough for one to have shown up.
async fn measure(
    log: &Log,
    from: usize,
    sent_at: Instant,
    expected_authors: usize,
    indexer: &RelayUrl,
) -> Cost {
    if expected_authors > 0 {
        tokio::time::timeout(Duration::from_secs(60), async {
            while note_authors_since(log, from) < expected_authors {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("the note REQs never asked for the expected authors");
    } else {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // Done when no message has been written for a second.
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let last = log.lock().unwrap().last().map(|entry| entry.0);
        if last.is_none_or(|last| last.elapsed() > Duration::from_secs(1)) {
            break;
        }
    }
    let log = log.lock().unwrap();
    let mut cost = Cost {
        note_reqs: BTreeMap::new(),
        closes: BTreeMap::new(),
        bytes: 0,
        reflected: Duration::ZERO,
    };
    for (at, url, message) in &log[from..] {
        if url != indexer {
            cost.bytes += encode(message).unwrap().len();
        }
        match message {
            ClientMessage::Req { filters, .. } if is_note_req(message) => {
                let authors: usize = filters
                    .iter()
                    .filter_map(|filter| filter.authors.as_ref())
                    .map(|authors| authors.len())
                    .sum();
                cost.note_reqs.entry(url.clone()).or_default().push(authors);
                cost.reflected = cost.reflected.max(*at - sent_at);
            }
            ClientMessage::Close { .. } if url != indexer => {
                *cost.closes.entry(url.clone()).or_default() += 1
            }
            _ => {}
        }
    }
    cost
}

fn show(name: &str, cost: &Cost) {
    println!(
        "{name}: {} note REQs on {} relays ({} authors in all); {} CLOSEs; {} bytes; {:?} to the last note REQ",
        cost.reqs(),
        cost.note_reqs.len(),
        cost.keys(),
        cost.closed(),
        cost.bytes,
        cost.reflected
    );
    if !cost.closes.is_empty() {
        println!("    CLOSEs by relay: {:?}", cost.closes);
    }
    println!(
        "    authors per REQ by relay: {:?}",
        cost.note_reqs
            .iter()
            .map(|(url, authors)| (url.as_str().to_owned(), authors.clone()))
            .collect::<Vec<_>>()
    );
}

fn fava_over(transport: &Recording) -> Fava {
    Fava::new(
        NoPublications,
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(10_000).unwrap(),
        ))),
        Arc::new(transport.clone()),
    )
    .unwrap()
}

/// The id of the kind-3 REQ written to `relay`.
async fn list_subscription(transport: &Recording, relay: &RelayUrl) -> String {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let found = transport
                .log
                .lock()
                .unwrap()
                .iter()
                .find_map(|(_, url, message)| match message {
                    ClientMessage::Req {
                        subscription_id,
                        filters,
                    } if url == relay
                        && filters.iter().any(|filter| {
                            filter
                                .kinds
                                .as_ref()
                                .is_some_and(|kinds| kinds.contains(&Kind::CONTACT_LIST))
                        }) =>
                    {
                        Some(subscription_id.clone())
                    }
                    _ => None,
                });
            if let Some(found) = found {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the list REQ never went out")
}

const N: usize = 1000;

fn follow_keys() -> Vec<PublicKey> {
    (0..=N)
        .map(|i| TestAccount::new(&format!("cost-follow-{i}")).public_key())
        .collect()
}

/// Sends the three lists in turn and measures what each cost. `check` asserts on each.
async fn run_steps(
    transport: &Recording,
    me: &TestAccount,
    list_relay: &RelayUrl,
    keys: &[PublicKey],
    expected_authors: [usize; 3],
    mut check: impl FnMut(&str, &Cost),
) {
    let list_sub = list_subscription(transport, list_relay).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let steps = [
        (
            "first list, 1000 keys",
            contact_list(me, 10, &keys[..N]).await,
            expected_authors[0],
        ),
        (
            "one follow added",
            contact_list(me, 11, &keys[..=N]).await,
            expected_authors[1],
        ),
        (
            "one follow removed",
            contact_list(me, 12, &keys[1..=N]).await,
            expected_authors[2],
        ),
    ];
    for (name, list, expected) in steps {
        let from = transport.log.lock().unwrap().len();
        let sent_at = Instant::now();
        let incoming = transport.incoming.lock().unwrap()[list_relay].clone();
        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: list_sub.clone(),
                event: list,
            }))
            .await
            .unwrap();
        let cost = measure(&transport.log, from, sent_at, expected, &transport.indexer).await;
        show(name, &cost);
        check(name, &cost);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thousand_key_list_arriving_gaining_and_losing_a_key_on_pinned_relays() {
    let transport = Recording {
        log: Log::default(),
        incoming: Incoming::default(),
        indexer: relay("no-indexer"),
        lists: Arc::new(BTreeMap::new()),
    };
    let fava = fava_over(&transport);
    let me = TestAccount::new("cost-me");
    let pinned = [relay("a"), relay("b"), relay("c")];
    let follows = fava
        .subscribe(
            Filter::new()
                .kinds(Kind::CONTACT_LIST)
                .authors(me.public_key()),
        )
        .only_on_relays(pinned.clone())
        .flat_map(|list: &Event| list.tags.public_keys().collect::<Vec<_>>());
    let _notes = fava
        .subscribe(Filter::new().kinds(Kind::TEXT_NOTE).authors(follows))
        .only_on_relays(pinned.clone())
        .start();
    let keys = follow_keys();
    // Per relay one REQ of N authors, then one of 1 author; nothing for the removal. The wait for
    // the fold that follows is the quiet second `measure` ends on.
    let expected = [N * pinned.len(), pinned.len(), 0];
    run_steps(
        &transport,
        &me,
        &pinned[0],
        &keys,
        expected,
        |name, cost| {
            // The first list opens the first REQ of the demand. A key added is asked for alone by
            // a small REQ, which the relay answers with `EOSE`; a new REQ under a new id then asks
            // for the whole list with `limit: 1`, and once that has its `EOSE` both older REQs are
            // closed (relays A57): two REQs and two CLOSEs per relay. A key removed is still
            // covered, so nothing is written.
            let (authors, closes): (Vec<usize>, usize) = match name {
                "first list, 1000 keys" => (vec![N], 0),
                "one follow added" => (vec![1, N + 1], 2),
                _ => (vec![], 0),
            };
            for url in &pinned {
                let got = cost.note_reqs.get(url).cloned().unwrap_or_default();
                assert_eq!(got, authors, "{name}: {url:?}");
                assert_eq!(cost.closes.get(url).copied().unwrap_or(0), closes, "{name}");
            }
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thousand_key_list_arriving_gaining_and_losing_a_key_on_outbox_relays() {
    // Key `i` writes to `w(i % 20)` and `w((i*7+3) % 20)`; the indexer answers lookups.
    let write_relay = |slot: usize| relay(&format!("w{}", slot % 20));
    let keys = follow_keys();
    let mut lists = BTreeMap::new();
    for (i, key) in keys.iter().enumerate() {
        let account = TestAccount::new(&format!("cost-follow-{i}"));
        let event = EventBuilder::new()
            .kind(Kind::RELAY_LIST)
            .add_tags(
                [write_relay(i), write_relay(i * 7 + 3)]
                    .iter()
                    .map(|url| Tag::parse(["r", url.as_str(), "write"]).unwrap()),
            )
            .created_at(Timestamp::from_secs(1))
            .finalize(*key)
            .unwrap();
        lists.insert(*key, account.sign(event).await);
    }
    let indexer = relay("indexer");
    let transport = Recording {
        log: Log::default(),
        incoming: Incoming::default(),
        indexer: indexer.clone(),
        lists: Arc::new(lists),
    };
    let fava = fava_over(&transport);
    let outbox = OutboxRouter::new(&fava);
    outbox.add(indexer.clone());
    fava.routing().install(Routers::new().with(outbox));

    let me = TestAccount::new("cost-me");
    let home = relay("home");
    let follows = fava
        .subscribe(
            Filter::new()
                .kinds(Kind::CONTACT_LIST)
                .authors(me.public_key()),
        )
        .only_on_relays([home.clone()])
        .flat_map(|list: &Event| list.tags.public_keys().collect::<Vec<_>>());
    let _notes = fava
        .subscribe(Filter::new().kinds(Kind::TEXT_NOTE).authors(follows))
        .start();
    // Every key reaches both of its write relays; the added key reaches its two; nothing for the
    // removal.
    run_steps(
        &transport,
        &me,
        &home,
        &keys,
        [2 * N, 2, 0],
        |name, cost| {
            match name {
                // Every key reaches both of its write relays.
                "first list, 1000 keys" => assert!(cost.keys() >= 2 * N, "{name}"),
                // The added key's two write relays are asked, for that key alone; each then
                // folds it with its open REQ (relays A57): a new REQ with the whole list of that
                // relay and `limit: 1`, then a CLOSE of each of the two older REQs. Another relay
                // is written to only when the change let a `Req` of the previous route go, which
                // makes the current one the sole holder of two REQs it can fold (relays A61):
                // then it gets one whole-list REQ and two CLOSEs, and no one-key REQ. Which
                // relays that is depends on timing.
                "one follow added" => {
                    let gaining = [write_relay(N), write_relay(N * 7 + 3)];
                    for relay in &gaining {
                        let asked = &cost.note_reqs[relay];
                        assert_eq!(
                            asked.iter().filter(|n| **n == 1).count(),
                            1,
                            "{name}: {relay:?}"
                        );
                    }
                    for (relay, asked) in &cost.note_reqs {
                        // Every other REQ is a fold of the whole list, with two CLOSEs.
                        let folds = asked.iter().filter(|n| **n > 1).count();
                        assert_eq!(
                            asked.len() - folds,
                            usize::from(gaining.contains(relay)),
                            "{name}: {relay:?}"
                        );
                        assert_eq!(
                            cost.closes.get(relay).copied().unwrap_or(0),
                            2 * folds,
                            "{name}: {relay:?}"
                        );
                    }
                }
                // The removal leaves `OutboxRouter` with every list an open route names, so
                // nothing is closed and nothing is written.
                "one follow removed" => {
                    assert_eq!(cost.reqs(), 0, "{name}: {cost:?}");
                    assert_eq!(cost.closed(), 0, "{name}: {:?}", cost.closes);
                    assert_eq!(cost.bytes, 0, "{name}: {cost:?}");
                }
                _ => {}
            }
        },
    )
    .await;
}
