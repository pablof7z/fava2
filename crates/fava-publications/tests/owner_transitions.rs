use std::{
    convert::Infallible,
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex, Weak,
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
use fava_live::Value;
use fava_publications::{
    DeliveryState, MemoryPublicationStore, PublicationInput, PublicationRoutes, PublicationStore,
    PublicationStoreState, Publications, PublicationsCondition, PublishError,
    RoutedPublicationDescription, StoreCommit, StoreFailure, WriteRelays,
};
use fava_routing::{
    DestinationProposal, DestinationReason, Route, RouteContribution, RouteId, RouteRequest,
    RouteState, RouterId, RouterState, SupportingWork, compose,
};
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Tags};

const BOUND: Duration = Duration::from_secs(2);

type TestPublications = Publications<MemoryPublicationStore, MemoryEventStore>;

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

#[test]
fn publications_observer_can_reenter_publications() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, events).unwrap();
        let event = signed("publications observer reentry");
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_event_acceptance();

        let reentrant = publications.clone();
        let id = publication.id();
        let repeated_relay = relay.clone();
        let event_id = event.id;
        let mut changes = publications.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant
                .record_delivery(id, repeated_relay.clone(), event_id, DeliveryState::Waiting)
                .unwrap();
        });

        publications
            .record_delivery(id, relay, event.id, DeliveryState::Accepted)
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

struct EmptyRoutes;

impl PublicationRoutes for EmptyRoutes {
    fn route(&self, _: &RoutedPublicationDescription) -> Route {
        unreachable!("the replacement-lifecycle regression creates no routed publication")
    }
}

struct ReenterInstallOnDrop {
    publications: Weak<TestPublications>,
    replacement: Arc<dyn PublicationRoutes>,
    progress: mpsc::Sender<&'static str>,
}

impl PublicationRoutes for ReenterInstallOnDrop {
    fn route(&self, _: &RoutedPublicationDescription) -> Route {
        unreachable!("the replacement-lifecycle regression creates no routed publication")
    }
}

impl Drop for ReenterInstallOnDrop {
    fn drop(&mut self) {
        self.progress.send("callback entered").unwrap();
        self.publications
            .upgrade()
            .expect("Publications owner dropped before routing retirement")
            .install_routing(Arc::clone(&self.replacement));
        self.progress.send("callback returned").unwrap();
    }
}

#[test]
fn replacing_routing_retires_user_payload_before_destructor_reentry() {
    assert_reentry_returns(|progress| {
        let publications = Arc::new(
            Publications::new(
                MemoryPublicationStore::new(),
                Accounts::new(),
                Events::new(MemoryEventStore::new()).unwrap(),
            )
            .unwrap(),
        );
        let replacement: Arc<dyn PublicationRoutes> = Arc::new(EmptyRoutes);
        publications.install_routing(Arc::new(ReenterInstallOnDrop {
            publications: Arc::downgrade(&publications),
            replacement,
            progress: progress.clone(),
        }));

        publications.install_routing(Arc::new(EmptyRoutes));
        progress.send("outer transition returned").unwrap();
    });
}

struct RouteCreationPause {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

struct ReenterRouteRegistration {
    publications: Weak<TestPublications>,
    expected_installed: RouteId,
    progress: mpsc::Sender<&'static str>,
    armed: Arc<AtomicBool>,
}

impl Drop for ReenterRouteRegistration {
    fn drop(&mut self) {
        if !self.armed.swap(false, Ordering::SeqCst) {
            return;
        }
        self.progress.send("callback entered").unwrap();
        let publications = self
            .publications
            .upgrade()
            .expect("Publications owner dropped before route retirement");
        let id = publications
            .current()
            .publications()
            .next()
            .expect("routed publication missing during route retirement")
            .id();
        let installed = publications
            .publication(id)
            .route()
            .expect("retained route missing during route retirement");
        assert_eq!(installed.snapshot().id(), self.expected_installed);
        self.progress.send("callback returned").unwrap();
    }
}

struct GatedRoutes {
    value: Value<RouteState>,
    publications: Weak<TestPublications>,
    expected_installed: RouteId,
    progress: mpsc::Sender<&'static str>,
    armed: Arc<AtomicBool>,
    pause: Option<RouteCreationPause>,
}

impl GatedRoutes {
    fn new(
        route_id: RouteId,
        destination: RelayUrl,
        publications: Weak<TestPublications>,
        expected_installed: RouteId,
        progress: mpsc::Sender<&'static str>,
        armed: Arc<AtomicBool>,
        pause: Option<RouteCreationPause>,
    ) -> Self {
        Self {
            value: Value::new(RouteState::new(
                route_id,
                compose([RouterState::new(
                    RouterId::new(route_id.get()),
                    RouteRequest::publication(
                        Keys::generate().public_key(),
                        Kind::TextNote,
                        Tags::default(),
                        [],
                    ),
                    [],
                    RouteContribution::ordinary([DestinationProposal::new(
                        destination,
                        DestinationReason::App,
                    )]),
                )]),
                SupportingWork::Observed,
            )),
            publications,
            expected_installed,
            progress,
            armed,
            pause,
        }
    }
}

impl PublicationRoutes for GatedRoutes {
    fn route(&self, _: &RoutedPublicationDescription) -> Route {
        if let Some(pause) = &self.pause {
            pause.entered.send(()).unwrap();
            pause.release.lock().unwrap().recv().unwrap();
        }
        Route::from_live(self.value.live().retain_registration(Arc::new(
            ReenterRouteRegistration {
                publications: self.publications.clone(),
                expected_installed: self.expected_installed,
                progress: self.progress.clone(),
                armed: Arc::clone(&self.armed),
            },
        )))
    }
}

#[test]
fn concurrent_route_creation_keeps_first_installed_route_and_retires_loser_outside_lock() {
    assert_reentry_returns(|progress| {
        let publications = Arc::new(
            Publications::new(
                MemoryPublicationStore::new(),
                Accounts::new(),
                Events::new(MemoryEventStore::new()).unwrap(),
            )
            .unwrap(),
        );
        let first_route = RouteId::new(1);
        let installed_route = RouteId::new(2);
        let loser_relay = RelayUrl::parse("wss://loser.example").unwrap();
        let winner_relay = RelayUrl::parse("wss://winner.example").unwrap();
        let armed = Arc::new(AtomicBool::new(true));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        publications.install_routing(Arc::new(GatedRoutes::new(
            first_route,
            loser_relay,
            Arc::downgrade(&publications),
            installed_route,
            progress.clone(),
            Arc::clone(&armed),
            Some(RouteCreationPause {
                entered: entered_tx,
                release: Mutex::new(release_rx),
            }),
        )));

        let publishing = publications.clone();
        let (published_tx, published_rx) = mpsc::channel();
        let publish = std::thread::spawn(move || {
            published_tx
                .send(
                    publishing
                        .publish(PublicationInput::signed(
                            signed("concurrent route creation"),
                            WriteRelays::Routed,
                        ))
                        .unwrap()
                        .id(),
                )
                .unwrap();
        });
        entered_rx
            .recv_timeout(BOUND)
            .expect("first route factory did not reach its ordering boundary");

        publications.install_routing(Arc::new(GatedRoutes::new(
            installed_route,
            winner_relay.clone(),
            Arc::downgrade(&publications),
            installed_route,
            progress.clone(),
            Arc::clone(&armed),
            None,
        )));
        release_tx.send(()).unwrap();

        let id = published_rx
            .recv_timeout(BOUND)
            .expect("publication did not return after its losing route retired");
        publish.join().unwrap();
        assert_eq!(
            publications
                .publication(id)
                .route()
                .expect("routed publication lost its retained route")
                .snapshot()
                .id(),
            installed_route,
            "the later factory result replaced the route already installed for this publication"
        );
        assert!(
            !armed.load(Ordering::SeqCst),
            "the losing route was not retired before the competing publication returned"
        );
        publications.advance_event_acceptance();
        let demand = publications.current().send_demand();
        assert_eq!(demand.len(), 1);
        assert_eq!(demand[0].relay(), &winner_relay);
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
            publication.current().unwrap().materialization().event_id(),
            Some(event.id)
        );
        assert_eq!(
            publications.current().send_demand().len(),
            1,
            "repeated acceptance created conflicting publication demand"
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

#[test]
fn failed_delivery_progress_wakes_a_reentrant_publications_observer() {
    assert_reentry_returns(|progress| {
        let store = MemoryPublicationStore::new();
        let publications = Publications::new(
            store.clone(),
            Accounts::new(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let event = signed("failure notification reentry");
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_event_acceptance();

        let reentrant = publications.clone();
        let mut changes = publications.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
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
        assert!(
            publications
                .record_delivery(publication.id(), relay, event.id, DeliveryState::Accepted)
                .is_err()
        );
        let current = publications.current();
        assert!(matches!(
            current.condition(),
            PublicationsCondition::Failed(_)
        ));
        assert!(current.send_demand().is_empty());
        progress.send("outer transition returned").unwrap();
    });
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
    assert!(matches!(
        current.condition(),
        PublicationsCondition::Failed(_)
    ));
    assert_eq!(
        current.publications().count(),
        0,
        "failed owner exposed a publication admitted through the transition gap"
    );
}
