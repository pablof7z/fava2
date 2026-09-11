use std::{
    convert::Infallible,
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    task::{Context, Wake, Waker},
    time::Duration,
};

use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{
    EventStore, EventStoreDecision, EventStoreTransactionError, Events, EventsSnapshot,
};
use fava_publications::{
    DeliveryState, MemoryPublicationStore, PublicationInput, PublicationStore,
    PublicationStoreState, Publications, PublishError, StoreCommit, StoreFailure, WriteRelays,
};
use fava_relay::{
    BoxFuture, EventAcceptance, EventAcceptor, InboundFrame, OutboundFrame, RelayContext,
    channel_transport::ChannelTransport,
};
use fava_relay_pools::RelayPool;
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};

const BOUND: Duration = Duration::from_secs(2);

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

fn signed(content: &str) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .finalize(&Keys::generate())
        .unwrap()
}

struct AcceptRelayEvents;

impl EventAcceptor for AcceptRelayEvents {
    fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
        Box::pin(async { EventAcceptance::Accepted })
    }
}

#[test]
fn publications_observer_can_reenter_publications() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, events).unwrap();
        let reentrant = publications.clone();
        let mut changes = publications.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant
                .publish(PublicationInput::signed(
                    signed("reentrant admission"),
                    WriteRelays::to([]),
                ))
                .unwrap();
        });

        publications
            .publish(PublicationInput::signed(
                signed("outer admission"),
                WriteRelays::to([]),
            ))
            .unwrap();
        progress.send("outer transition returned").unwrap();
    });
}

#[test]
fn events_observer_can_reenter_publications_during_event_handoff() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, events.clone()).unwrap();
        publications
            .publish(PublicationInput::signed(
                signed("event handoff"),
                WriteRelays::to([]),
            ))
            .unwrap();

        let reentrant = publications.clone();
        let mut changes = events.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant
                .publish(PublicationInput::signed(
                    signed("reentrant admission"),
                    WriteRelays::to([]),
                ))
                .unwrap();
        });

        publications.advance_event_acceptance();
        progress.send("outer transition returned").unwrap();
    });
}

#[test]
fn events_wakeup_reenters_nonconflicting_acceptance_for_the_same_candidate() {
    assert_reentry_returns(|progress| {
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            events.clone(),
        )
        .unwrap();
        let event = signed("repeated Events wakeup");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([RelayUrl::parse("wss://relay.example").unwrap()]),
            ))
            .unwrap();

        let reentrant = publications.clone();
        let mut changes = events.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant.advance_event_acceptance();
        });

        let revision_before_acceptance = events.current().unwrap().revision();
        publications.advance_event_acceptance();
        let accepted = events.current().unwrap();
        assert_eq!(
            accepted.revision().get(),
            revision_before_acceptance.get() + 1,
            "reentrant acceptance changed the exact Events level more than once"
        );
        assert_eq!(accepted.accepted_len(), 1);
        assert_eq!(accepted.record(&event.id).unwrap().event(), &event);
        assert_eq!(
            accepted.record(&event.id).unwrap().occurrences().len(),
            0,
            "reentrant local acceptance invented a relay occurrence"
        );
        assert_eq!(
            publication.current().unwrap().event().map(|event| event.id),
            Some(event.id)
        );
        assert_eq!(
            publication.current().unwrap().deliveries().count(),
            1,
            "repeated acceptance created conflicting delivery state"
        );
        progress.send("outer transition returned").unwrap();
    });
}

#[derive(Clone)]
struct DelayedEventStore {
    inner: MemoryEventStore,
    gate: Arc<DelayGate>,
}

struct DelayGate {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl EventStore for DelayedEventStore {
    type Error = Infallible;

    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        self.inner.read()
    }

    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        self.gate.entered.send(()).unwrap();
        self.gate.release.lock().unwrap().recv().unwrap();
        self.inner.transact(decide)
    }
}

#[test]
fn delayed_events_handoff_does_not_delay_independent_publication_admission() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let store = DelayedEventStore {
        inner: MemoryEventStore::new(),
        gate: Arc::new(DelayGate {
            entered: entered_tx,
            release: Mutex::new(release_rx),
        }),
    };
    let events = Events::new(store).unwrap();
    let publications =
        Publications::new(MemoryPublicationStore::new(), Accounts::new(), events).unwrap();
    publications
        .publish(PublicationInput::signed(
            signed("delayed handoff"),
            WriteRelays::to([]),
        ))
        .unwrap();

    let advancing = publications.clone();
    let advance = std::thread::spawn(move || advancing.advance_event_acceptance());
    entered_rx
        .recv_timeout(BOUND)
        .expect("event handoff did not reach the deliberately delayed EventStore");

    let admitting = publications.clone();
    let (admitted_tx, admitted_rx) = mpsc::channel();
    let admission = std::thread::spawn(move || {
        let result = admitting.publish(PublicationInput::signed(
            signed("independent admission"),
            WriteRelays::to([]),
        ));
        admitted_tx.send(result.is_ok()).unwrap();
    });
    let returned_while_events_was_delayed = admitted_rx.recv_timeout(BOUND);

    release_tx.send(()).unwrap();
    advance.join().unwrap();
    admission.join().unwrap();

    assert_eq!(
        returned_while_events_was_delayed,
        Ok(true),
        "an external Events effect held the Publications transition lock"
    );
}

#[tokio::test]
async fn failed_relay_outcome_progress_wakes_a_reentrant_publications_observer() {
    let store = MemoryPublicationStore::new();
    let publications = Publications::new(
        store.clone(),
        Accounts::new(),
        Events::new(MemoryEventStore::new()).unwrap(),
    )
    .unwrap();
    let (transport, mut transport_control) = ChannelTransport::new();
    let relays = RelayPool::new(RelayContext::new(transport, Arc::new(AcceptRelayEvents)));
    publications.install_relays(relays.clone());

    let event = signed("failure notification reentry");
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let publication = publications
        .publish(PublicationInput::signed(
            event.clone(),
            WriteRelays::to([relay.clone()]),
        ))
        .unwrap();
    publications.advance_event_acceptance();

    let connect = tokio::time::timeout(BOUND, transport_control.connects.recv())
        .await
        .expect("relay connection did not start")
        .expect("relay transport closed");
    assert_eq!(connect.relay, relay);
    let mut connection = connect.succeed();
    let write = tokio::time::timeout(BOUND, connection.writes.recv())
        .await
        .expect("event write did not start")
        .expect("relay writer closed");
    assert_eq!(
        write.frame,
        OutboundFrame::Event {
            event: event.clone()
        }
    );
    write.complete();

    let (progress_tx, progress_rx) = mpsc::channel();
    let reentrant = publications.clone();
    let mut changes = publications.subscribe_changes();
    let mut changed = std::pin::pin!(changes.changed());
    arm(changed.as_mut(), progress_tx, move || {
        assert!(matches!(
            reentrant.publish(PublicationInput::signed(
                signed("reentry after failed progress"),
                WriteRelays::to([]),
            )),
            Err(PublishError::Failed { .. })
        ));
    });

    store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
        "delivery commit acknowledgement lost",
    )));
    connection
        .incoming
        .send(Ok(InboundFrame::Ok {
            event_id: event.id,
            accepted: true,
            message: None,
        }))
        .await
        .unwrap();

    let progress = tokio::task::spawn_blocking(move || {
        (
            progress_rx.recv_timeout(BOUND),
            progress_rx.recv_timeout(BOUND),
        )
    })
    .await
    .unwrap();
    assert_eq!(progress.0, Ok("callback entered"));
    assert_eq!(progress.1, Ok("callback returned"));
    assert!(
        matches!(
            publications.publish(PublicationInput::signed(
                signed("after failed progress"),
                WriteRelays::to([]),
            )),
            Err(PublishError::Failed { .. })
        ),
        "every call that needs a write after the store failure returns the error"
    );
    drop(publication);

    publications.shutdown().await;
    relays.shutdown().await;
}

fn delivery(
    publications: &Publications<MemoryPublicationStore, MemoryEventStore>,
) -> DeliveryState {
    publications
        .current()
        .publications()
        .next()
        .and_then(|publication| {
            publication
                .deliveries()
                .next()
                .map(|delivery| delivery.state().clone())
        })
        .expect("one delivery")
}

#[tokio::test]
async fn a_delivery_stays_waiting_through_a_dropped_connection_until_the_relay_answers() {
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        Accounts::new(),
        Events::new(MemoryEventStore::new()).unwrap(),
    )
    .unwrap();
    let (transport, mut control) = ChannelTransport::new();
    let relays = RelayPool::new(RelayContext::new(transport, Arc::new(AcceptRelayEvents)));
    publications.install_relays(relays.clone());
    let event = signed("delivered after a drop");
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    publications
        .publish(PublicationInput::signed(
            event.clone(),
            WriteRelays::to([relay.clone()]),
        ))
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
    assert_eq!(delivery(&publications), DeliveryState::Waiting);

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
    assert_eq!(delivery(&publications), DeliveryState::Waiting);
    connection
        .incoming
        .send(Ok(InboundFrame::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("duplicate: already have this event".into()),
        }))
        .await
        .unwrap();
    let accepted = DeliveryState::Accepted {
        message: "duplicate: already have this event".into(),
    };
    tokio::time::timeout(BOUND, async {
        while delivery(&publications) != accepted {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the relay's answer settled the delivery");

    publications.shutdown().await;
    relays.shutdown().await;
}

#[derive(Clone)]
struct GatedIndeterminateStore {
    durable: MemoryPublicationStore,
    first: Arc<AtomicBool>,
    gate: Arc<AdmissionFailureGate>,
    failure_message: Arc<String>,
}

struct AdmissionFailureGate {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

#[derive(Debug, PartialEq, Eq)]
enum AdmissionOutcome {
    Admitted,
    Failed,
    OtherError,
}

fn admission_outcome<P, S, C>(
    result: Result<fava_publications::Publication<P, S, C>, PublishError>,
) -> AdmissionOutcome
where
    P: PublicationStore,
    S: EventStore,
    C: fava_events::Clock,
{
    match result {
        Ok(_) => AdmissionOutcome::Admitted,
        Err(PublishError::Failed { .. }) => AdmissionOutcome::Failed,
        Err(_) => AdmissionOutcome::OtherError,
    }
}

impl PublicationStore for GatedIndeterminateStore {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        self.durable.read()
    }

    fn commit(&self, next: PublicationStoreState) -> StoreCommit {
        if self.first.swap(false, Ordering::SeqCst) {
            self.gate.entered.send(()).unwrap();
            self.gate.release.lock().unwrap().recv().unwrap();
            StoreCommit::Indeterminate(StoreFailure::new(self.failure_message.as_str()))
        } else {
            self.durable.commit(next)
        }
    }
}

#[test]
fn indeterminate_admission_rejects_a_concurrent_admission_before_it_can_be_installed() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let store = GatedIndeterminateStore {
        durable: MemoryPublicationStore::new(),
        first: Arc::new(AtomicBool::new(true)),
        gate: Arc::new(AdmissionFailureGate {
            entered: entered_tx,
            release: Mutex::new(release_rx),
        }),
        failure_message: Arc::new("indeterminate admission ".repeat(1_000_000)),
    };
    let publications = Publications::new(
        store,
        Accounts::new(),
        Events::new(MemoryEventStore::new()).unwrap(),
    )
    .unwrap();

    let first = publications.clone();
    let (first_tx, first_rx) = mpsc::channel();
    let failing = std::thread::spawn(move || {
        let result = first.publish(PublicationInput::signed(
            signed("indeterminate admission"),
            WriteRelays::to([]),
        ));
        first_tx
            .send(matches!(result, Err(PublishError::Indeterminate { .. })))
            .unwrap();
    });
    entered_rx
        .recv_timeout(BOUND)
        .expect("first admission did not reach the gated store commit");

    let second = publications.clone();
    let (attempting_tx, attempting_rx) = mpsc::sync_channel(0);
    let (second_tx, second_rx) = mpsc::channel();
    let concurrent = std::thread::spawn(move || {
        attempting_tx.send(()).unwrap();
        let result = second.publish(PublicationInput::signed(
            signed("must be rejected after failure"),
            WriteRelays::to([]),
        ));
        second_tx.send(admission_outcome(result)).unwrap();
    });
    attempting_rx
        .recv_timeout(BOUND)
        .expect("concurrent admission thread did not start");
    release_tx.send(()).unwrap();

    assert_eq!(first_rx.recv_timeout(BOUND), Ok(true));
    assert_eq!(
        second_rx.recv_timeout(BOUND),
        Ok(AdmissionOutcome::Failed),
        "a concurrent publication was admitted between indeterminate commit and owner failure"
    );
    failing.join().unwrap();
    concurrent.join().unwrap();

    let current = publications.current();
    assert_eq!(
        current.publications().count(),
        0,
        "failed owner exposed a publication admitted through the transition gap"
    );
}
