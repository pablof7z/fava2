use std::{
    future::{Future, pending},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use fava_events_under_test as fava_events;

use fava_events::{
    Clock, EventStore, EventStoreDecision, EventStoreTransactionError, Events, EventsCondition,
    EventsSnapshot, ExpiryRecoveryError,
};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

const BOUND: Duration = Duration::from_secs(2);
const START: u64 = 100;
const EXPIRY: u64 = 101;

#[derive(Clone)]
struct PolicyStore {
    inner: Arc<PolicyStoreInner>,
}

struct PolicyStoreInner {
    state: Mutex<EventsSnapshot>,
    reads_unavailable: AtomicBool,
    transactions: AtomicUsize,
    commits: AtomicUsize,
}

impl PolicyStore {
    fn new() -> Self {
        Self {
            inner: Arc::new(PolicyStoreInner {
                state: Mutex::new(EventsSnapshot::default()),
                reads_unavailable: AtomicBool::new(false),
                transactions: AtomicUsize::new(0),
                commits: AtomicUsize::new(0),
            }),
        }
    }

    fn restore_reads(&self) {
        self.inner.reads_unavailable.store(false, Ordering::SeqCst);
    }

    fn commits(&self) -> usize {
        self.inner.commits.load(Ordering::SeqCst)
    }
}

impl EventStore for PolicyStore {
    type Error = &'static str;

    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        if self.inner.reads_unavailable.load(Ordering::SeqCst) {
            return Err("injected unreadable outcome");
        }
        Ok(self.inner.state.lock().unwrap().clone())
    }

    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        let transaction = self.inner.transactions.fetch_add(1, Ordering::SeqCst);
        let mut state = self.inner.state.lock().unwrap();
        let decision = decide(&state);
        match transaction {
            0 => {
                let EventStoreDecision::Commit { mutation, .. } = decision else {
                    panic!("acceptance did not propose a commit");
                };
                let mut next = mutation.into_snapshot();
                assert_eq!(next.revision().get(), 1);
                next.retain_changes(256);
                *state = next;
                self.inner.commits.fetch_add(1, Ordering::SeqCst);
                self.inner.reads_unavailable.store(true, Ordering::SeqCst);
                Err(EventStoreTransactionError::Indeterminate(
                    "acceptance committed with unreadable acknowledgement",
                ))
            }
            1 => {
                assert!(
                    matches!(decision, EventStoreDecision::Commit { .. }),
                    "recovery after the expiry deadline did not propose expiry"
                );
                Err(EventStoreTransactionError::Indeterminate(
                    "recovery outcome unknown but not committed",
                ))
            }
            _ => panic!("expiry was restarted automatically after a failed recovery"),
        }
    }
}

#[derive(Clone)]
struct PolicyClock {
    now: Arc<AtomicU64>,
    registrations: Arc<AtomicUsize>,
}

impl PolicyClock {
    fn new() -> Self {
        Self {
            now: Arc::new(AtomicU64::new(START)),
            registrations: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn advance_beyond_expiry(&self) {
        self.now.store(EXPIRY + 1, Ordering::SeqCst);
    }

    fn registrations(&self) -> usize {
        self.registrations.load(Ordering::SeqCst)
    }
}

impl Clock for PolicyClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_secs(self.now.load(Ordering::SeqCst))
    }

    fn wait_until(&self, _: Timestamp) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.registrations.fetch_add(1, Ordering::SeqCst);
        Box::pin(pending())
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ObservedPolicy {
    acceptance_was_indeterminate: bool,
    recovery_was_indeterminate: bool,
    commits: usize,
    condition: EventsCondition,
    expiry_registrations: usize,
}

fn exercise_policy() -> ObservedPolicy {
    let store = PolicyStore::new();
    let clock = PolicyClock::new();
    let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
    let event = EventBuilder::new(Kind::TextNote, "blocked policy")
        .tag(Tag::parse(["expiration", &EXPIRY.to_string()]).unwrap())
        .custom_created_at(Timestamp::from_secs(START))
        .finalize(&Keys::generate())
        .unwrap();

    let acceptance = events.accept(event, None);
    clock.advance_beyond_expiry();
    store.restore_reads();
    let recovery = events.recover_expiry();

    ObservedPolicy {
        acceptance_was_indeterminate: matches!(
            acceptance,
            Err(fava_events::AcceptanceError::Indeterminate(
                "acceptance committed with unreadable acknowledgement"
            ))
        ),
        recovery_was_indeterminate: matches!(
            recovery,
            Err(ExpiryRecoveryError::Indeterminate(
                "recovery outcome unknown but not committed"
            ))
        ),
        commits: store.commits(),
        condition: events.condition(),
        expiry_registrations: clock.registrations(),
    }
}

#[test]
fn failed_recovery_remains_blocked_after_reconciling_older_unpublished_truth() {
    let (result_tx, result_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .build()
            .unwrap();
        let observed = runtime.block_on(async { exercise_policy() });
        drop(runtime);
        result_tx.send(observed).unwrap();
    });
    let observed = result_rx
        .recv_timeout(BOUND)
        .expect("policy scenario did not complete within its bound");

    assert_eq!(
        (
            observed.acceptance_was_indeterminate,
            observed.recovery_was_indeterminate,
            observed.commits,
        ),
        (true, true, 1),
        "fixture did not establish one older committed acceptance and a non-committing recovery error"
    );
    assert_eq!(
        (observed.condition, observed.expiry_registrations),
        (EventsCondition::ExpiryBlocked, 0),
        "reporting older stored truth must not clear the current recovery error or restart expiry"
    );
}
