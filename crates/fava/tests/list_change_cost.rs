//! What a 1000-key kind-3 list costs on the wire when it arrives, gains a key and loses a key,
//! with the list feeding a note subscription's `authors` over three pinned relays (A37).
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
    BoxFuture, ClientMessage, RelayMessage, Transport, TransportError, TransportSession,
    TransportWriter, encode,
};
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

/// Accepts every connection and records every message written, per relay.
#[derive(Clone, Default)]
struct Recording {
    log: Log,
    incoming: Incoming,
}

struct Writer(RelayUrl, Log);

impl TransportWriter for Writer {
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        self.1
            .lock()
            .unwrap()
            .push((Instant::now(), self.0.clone(), message));
        Box::pin(async { Ok(()) })
    }
}

impl Transport for Recording {
    fn connect(&self, url: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let (sender, incoming) = mpsc::channel(4096);
        self.incoming.lock().unwrap().insert(url.clone(), sender);
        let writer = Arc::new(Writer(url, Arc::clone(&self.log)));
        Box::pin(async move { Ok(TransportSession { writer, incoming }) })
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
struct Cost {
    /// Per relay, the author count of each note REQ.
    note_reqs: BTreeMap<RelayUrl, Vec<usize>>,
    closes: BTreeMap<RelayUrl, usize>,
    bytes: usize,
    /// From the list event reaching the app to the last note REQ written.
    reflected: Duration,
}

fn is_note_req(message: &ClientMessage) -> bool {
    matches!(message, ClientMessage::Req { filters, .. } if filters.iter().any(|filter| {
        filter.kinds.as_ref().is_some_and(|kinds| kinds.contains(&Kind::TEXT_NOTE))
    }))
}

async fn measure(log: &Log, from: usize, sent_at: Instant) -> Cost {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !log.lock().unwrap()[from..]
            .iter()
            .any(|(_, _, message)| is_note_req(message))
        {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("no note REQ went out");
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
        cost.bytes += encode(message).unwrap().len();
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
            ClientMessage::Close { .. } => *cost.closes.entry(url.clone()).or_default() += 1,
            _ => {}
        }
    }
    cost
}

fn show(name: &str, cost: &Cost) {
    let by_relay = |counts: Vec<(&str, String)>| format!("{counts:?}");
    println!(
        "{name}: note REQs (authors per REQ) {}; CLOSEs {}; {} bytes; {:?} to the last note REQ",
        by_relay(
            cost.note_reqs
                .iter()
                .map(|(url, authors)| (url.as_str(), format!("{authors:?}")))
                .collect()
        ),
        by_relay(
            cost.closes
                .iter()
                .map(|(url, n)| (url.as_str(), n.to_string()))
                .collect()
        ),
        cost.bytes,
        cost.reflected
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thousand_key_list_arriving_gaining_and_losing_a_key_on_pinned_relays() {
    const N: usize = 1000;
    let transport = Recording::default();
    let fava = Fava::new(
        NoPublications,
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(10_000).unwrap(),
        ))),
        Arc::new(transport.clone()),
    )
    .unwrap();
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

    // The list query is open on the pinned relays.
    let list_sub =
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let found =
                    transport.log.lock().unwrap().iter().find_map(
                        |(_, url, message)| match message {
                            ClientMessage::Req {
                                subscription_id,
                                filters,
                            } if url == &pinned[0]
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
                        },
                    );
                if let Some(found) = found {
                    return found;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the list REQ never went out");
    tokio::time::sleep(Duration::from_millis(300)).await;

    let keys: Vec<PublicKey> = (0..=N)
        .map(|i| TestAccount::new(&format!("cost-follow-{i}")).public_key())
        .collect();
    let steps = [
        (
            "first list, 1000 keys",
            contact_list(&me, 10, &keys[..N]).await,
            N,
            0,
        ),
        (
            "one follow added",
            contact_list(&me, 11, &keys[..=N]).await,
            N + 1,
            1,
        ),
        (
            "one follow removed",
            contact_list(&me, 12, &keys[1..=N]).await,
            N,
            1,
        ),
    ];
    for (name, list, authors, closes) in steps {
        let from = transport.log.lock().unwrap().len();
        let sent_at = Instant::now();
        let incoming = transport.incoming.lock().unwrap()[&pinned[0]].clone();
        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: list_sub.clone(),
                event: list,
            }))
            .await
            .unwrap();
        let cost = measure(&transport.log, from, sent_at).await;
        show(name, &cost);
        for url in &pinned {
            assert_eq!(cost.note_reqs[url], [authors], "{name}: {url}");
            assert_eq!(
                cost.closes.get(url).copied().unwrap_or(0),
                closes,
                "{name}: {url}"
            );
        }
    }
}
