use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    task::{Context, Wake, Waker},
    time::Duration,
};

use e2e_support::MemoryPublicationStore;
use fava_accounts::Accounts;
use fava_event_model::{EventRecord, Source, VerifiedEvent};
use fava_event_store::{EventStore, EventStoreError};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{Publications, default_done_when};
use fava_relay::{InboundFrame, OutboundFrame, Relay, Sent, channel_transport::ChannelTransport};
use fava_relay_pools::RelayPool;
use fava_routing::Routing;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use nostr::prelude::{Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, RelayUrl};

const BOUND: Duration = Duration::from_secs(2);
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

fn fixed(relays: impl IntoIterator<Item = RelayUrl>) -> ResolvedScope {
    ResolvedScope::from(Scope {
        sources: Sources {
            exclusive_relays: Update::set(Some(relays.into_iter().collect())),
            ..Default::default()
        },
        ..Default::default()
    })
}

fn event_store() -> SqliteEventStore {
    let path = std::env::temp_dir().join(format!(
        "fava-publications-transitions-{}-{}.db",
        std::process::id(),
        NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    SqliteEventStore::create(path, Default::default()).unwrap()
}

fn event_owner() -> Events {
    Events::new(event_store())
}

struct Reenter {
    progress: mpsc::Sender<&'static str>,
    call: Box<dyn Fn() + Send + Sync>,
}

impl Wake for Reenter {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.progress.send("callback entered").unwrap();
        (self.call)();
        self.progress.send("callback returned").unwrap();
    }
}

fn arm<F: Future>(
    future: Pin<&mut F>,
    progress: mpsc::Sender<&'static str>,
    call: impl Fn() + Send + Sync + 'static,
) {
    let waker = Waker::from(Arc::new(Reenter {
        progress,
        call: Box::new(call),
    }));
    assert!(future.poll(&mut Context::from_waker(&waker)).is_pending());
}

fn assert_reentry_returns(run: impl FnOnce(mpsc::Sender<&'static str>) + Send + 'static) {
    let (progress_tx, progress_rx) = mpsc::channel();
    std::thread::spawn(move || run(progress_tx));

    assert_eq!(progress_rx.recv_timeout(BOUND), Ok("callback entered"));
    assert_eq!(
        progress_rx.recv_timeout(BOUND),
        Ok("callback returned"),
        "synchronous observer callback did not return after reentering its owner"
    );
    assert_eq!(
        progress_rx.recv_timeout(BOUND),
        Ok("outer transition returned"),
        "outer owner transition did not return after observer reentry"
    );
}

/// A relay pool over `transport`; its connections complete only as the
/// transport's control end allows.
fn pool(transport: Arc<ChannelTransport>, events: Events) -> RelayPool {
    RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()))
}

/// Opens Publications over a pool whose connections never complete and a
/// Routing with no routers.
fn open(accounts: Accounts, events: Events) -> Publications {
    // These tests run on plain threads; Publications takes the runtime current
    // at construction.
    static RUNTIME: std::sync::LazyLock<tokio::runtime::Runtime> = std::sync::LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap()
    });
    let _entered = RUNTIME.enter();
    let (transport, control) = ChannelTransport::new();
    Box::leak(Box::new(control));
    Publications::new(
        MemoryPublicationStore::new(),
        accounts,
        events.clone(),
        pool(transport, events),
        Routing::new(),
        default_done_when,
    )
    .unwrap()
}

fn signed(content: &str) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .finalize(&Keys::generate())
        .unwrap()
}

#[test]
fn publications_observer_can_reenter_publications() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let events = event_owner();
        let publications = open(accounts, events);
        let reentrant = publications.clone();
        let mut changes = publications.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant
                .publish(signed("reentrant admission"), ResolvedScope::default())
                .unwrap();
        });

        publications
            .publish(signed("outer admission"), ResolvedScope::default())
            .unwrap();
        progress.send("outer transition returned").unwrap();
    });
}

#[derive(Clone)]
struct DelayedEventStore {
    inner: SqliteEventStore,
    gate: Arc<DelayGate>,
}

struct DelayGate {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl EventStore for DelayedEventStore {
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
        self.inner.has_event_id(id)
    }

    fn save(&self, events: &[VerifiedEvent], source: &Source) -> Result<(), EventStoreError> {
        self.gate.entered.send(()).unwrap();
        // The progress observer saves too; a closed gate lets every waiter go.
        let _ = self.gate.release.lock().unwrap().recv();
        self.inner.save(events, source)
    }

    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&std::collections::BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        self.inner.query(filters, sources)
    }

    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&std::collections::BTreeSet<Source>>,
    ) -> Result<u64, EventStoreError> {
        self.inner.count(filters, sources)
    }
}

#[test]
fn delayed_events_handoff_does_not_delay_independent_publication_admission() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let store = DelayedEventStore {
        inner: event_store(),
        gate: Arc::new(DelayGate {
            entered: entered_tx,
            release: Mutex::new(release_rx),
        }),
    };
    let events = Events::new(store);
    let publications = open(Accounts::new(), events);
    publications
        .publish(signed("delayed handoff"), ResolvedScope::default())
        .unwrap();

    let advancing = publications.clone();
    let advance = std::thread::spawn(move || advancing.advance_event_acceptance());
    entered_rx
        .recv_timeout(BOUND)
        .expect("event handoff did not reach the deliberately delayed EventStore");

    let admitting = publications.clone();
    let (admitted_tx, admitted_rx) = mpsc::channel();
    let admission = std::thread::spawn(move || {
        let result = admitting.publish(signed("independent admission"), ResolvedScope::default());
        admitted_tx.send(result.is_ok()).unwrap();
    });
    let returned_while_events_was_delayed = admitted_rx.recv_timeout(BOUND);

    drop(release_tx);
    advance.join().unwrap();
    admission.join().unwrap();

    assert_eq!(
        returned_while_events_was_delayed,
        Ok(true),
        "an external Events effect held the Publications transition lock"
    );
}

fn answer(publications: &Publications) -> Option<Sent> {
    publications
        .current()
        .publications()
        .next()
        .and_then(|publication| {
            publication
                .answers()
                .next()
                .map(|(_, answer)| answer.clone())
        })
}

#[tokio::test]
async fn a_delivery_stays_waiting_through_a_dropped_connection_until_the_relay_answers() {
    let (transport, mut control) = ChannelTransport::new();
    let events = event_owner();
    let relays = pool(transport, events.clone());
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        Accounts::new(),
        events,
        relays.clone(),
        Routing::new(),
        default_done_when,
    )
    .unwrap();
    let event = signed("delivered after a drop");
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    publications
        .publish(event.clone(), fixed([relay.clone()]))
        .unwrap();
    publications.advance_event_acceptance();

    let mut connection = tokio::time::timeout(BOUND, control.connects.recv())
        .await
        .unwrap()
        .unwrap()
        .succeed();
    let write = tokio::time::timeout(BOUND, connection.writes.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        write.frame,
        OutboundFrame::Event {
            event: event.clone()
        }
    );
    write.complete();
    drop(connection);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(answer(&publications), None);

    let mut connection = tokio::time::timeout(BOUND, control.connects.recv())
        .await
        .unwrap()
        .unwrap()
        .succeed();
    let write = tokio::time::timeout(BOUND, connection.writes.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        write.frame,
        OutboundFrame::Event {
            event: event.clone()
        },
        "the event is written again on the new connection"
    );
    write.complete();
    assert_eq!(answer(&publications), None);
    connection
        .incoming
        .send(Ok(InboundFrame::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("duplicate: already have this event".into()),
        }))
        .await
        .unwrap();
    let accepted = Sent::Accepted {
        message: "duplicate: already have this event".into(),
    };
    tokio::time::timeout(BOUND, async {
        while answer(&publications) != Some(accepted.clone()) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the relay's answer settled the delivery");

    publications.shutdown().await;
    relays.shutdown().await;
}
