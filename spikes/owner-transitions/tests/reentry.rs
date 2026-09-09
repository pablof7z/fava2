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

use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{
    EventStore, EventStoreDecision, EventStoreTransactionError, Events, EventsSnapshot,
};
use fava_publications::{
    DeliveryState, MemoryPublicationStore, PublicationInput, PublicationStore,
    PublicationStoreState, Publications, PublicationsCondition, PublishError, StoreCommit,
    StoreFailure, WriteRelays,
};
use nostr::prelude::{
    Event, EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, UnsignedEvent,
};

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

#[test]
fn accounts_observer_can_reenter_accounts() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let reentrant = accounts.clone();
        let mut live = accounts.live();
        let mut changed = std::pin::pin!(live.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant.clear_current_account();
        });

        accounts.add_account(Keys::generate().public_key()).unwrap();
        progress.send("outer transition returned").unwrap();
    });
}

#[test]
fn events_observer_can_reenter_events() {
    assert_reentry_returns(|progress| {
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let event = signed("events observer reentry");
        let reentrant = events.clone();
        let repeated = event.clone();
        let mut changes = events.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant.accept(repeated.clone(), None).unwrap();
        });

        events.accept(event, None).unwrap();
        progress.send("outer transition returned").unwrap();
    });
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

struct DropReenterSigner {
    public_key: PublicKey,
    progress: mpsc::Sender<&'static str>,
    callback: Weak<dyn Fn() + Send + Sync>,
}

impl Drop for DropReenterSigner {
    fn drop(&mut self) {
        self.progress.send("callback entered").unwrap();
        self.callback.upgrade().unwrap()();
        self.progress.send("callback returned").unwrap();
    }
}

impl Signer for DropReenterSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("unused test signer"))
    }
}

struct PassiveSigner(PublicKey);

impl Signer for PassiveSigner {
    fn public_key(&self) -> PublicKey {
        self.0
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("unused test signer"))
    }
}

fn assert_signer_destructor_reentry_returns(
    operation: impl FnOnce(&Accounts, PublicKey) + Send + 'static,
) {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let reentrant = accounts.clone();
        let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            reentrant.clear_current_account();
        });
        let public_key = Keys::generate().public_key();
        accounts
            .add_signer(Arc::new(DropReenterSigner {
                public_key,
                progress: progress.clone(),
                callback: Arc::downgrade(&callback),
            }))
            .unwrap();

        operation(&accounts, public_key);
        progress.send("outer transition returned").unwrap();
    });
}

#[test]
fn add_signer_can_drop_a_reentering_replaced_signer() {
    assert_signer_destructor_reentry_returns(|accounts, public_key| {
        accounts
            .add_signer(Arc::new(PassiveSigner(public_key)))
            .unwrap();
    });
}

#[test]
fn replace_signer_can_drop_a_reentering_replaced_signer() {
    assert_signer_destructor_reentry_returns(|accounts, public_key| {
        accounts
            .replace_signer(Arc::new(PassiveSigner(public_key)))
            .unwrap();
    });
}

#[test]
fn remove_account_can_drop_a_reentering_signer() {
    assert_signer_destructor_reentry_returns(|accounts, public_key| {
        accounts.remove_account(public_key).unwrap();
    });
}

struct AvailabilityReenterSigner {
    public_key: PublicKey,
    armed: AtomicBool,
    progress: mpsc::Sender<&'static str>,
    callback: Weak<dyn Fn() + Send + Sync>,
}

impl Signer for AvailabilityReenterSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn availability(&self) -> SignerAvailability {
        if self.armed.swap(false, Ordering::SeqCst) {
            self.progress.send("callback entered").unwrap();
            self.callback.upgrade().unwrap()();
            self.progress.send("callback returned").unwrap();
        }
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("unused test signer"))
    }
}

#[test]
fn signer_availability_callback_can_reenter_accounts_during_refresh() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let reentrant = accounts.clone();
        let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            reentrant.clear_current_account();
        });
        let signer = Arc::new(AvailabilityReenterSigner {
            public_key: Keys::generate().public_key(),
            armed: AtomicBool::new(false),
            progress: progress.clone(),
            callback: Arc::downgrade(&callback),
        });
        accounts.add_signer(signer.clone()).unwrap();
        signer.armed.store(true, Ordering::SeqCst);

        accounts
            .refresh_signer_availability(signer.public_key)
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
        // The production Indeterminate path clones this after releasing its
        // transition guard. A substantial ordinary diagnostic makes that
        // source-visible gap observable without sleeps or polling.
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
