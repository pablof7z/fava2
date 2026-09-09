use std::{
    collections::VecDeque,
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    task::{Context, Poll, Wake, Waker},
    time::Duration,
};

use fava_events::{
    Clock, EventStore, EventStoreDecision, EventStoreTransactionError, Events, EventsCondition,
    EventsSnapshot, ExpiryRecoveryError,
};
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

const BOUND: Duration = Duration::from_secs(2);
const START: u64 = 100;
const EXPIRY: u64 = 101;

#[derive(Clone, Copy)]
enum CommitPlan {
    Committed,
    CommittedThenUnreadable,
    NotCommitted,
    Indeterminate,
    IndeterminateThenUnreadable,
}

#[derive(Debug, PartialEq, Eq)]
enum StoreTransition {
    Committed(u64),
    NotCommitted(u64),
    Indeterminate(u64),
    NoChange(u64),
}

#[derive(Clone)]
struct ScriptedStore {
    inner: Arc<ScriptedStoreInner>,
}

struct ScriptedStoreInner {
    state: Mutex<EventsSnapshot>,
    plans: Mutex<VecDeque<CommitPlan>>,
    reads_unavailable: AtomicBool,
    transitions: mpsc::Sender<StoreTransition>,
}

impl ScriptedStore {
    fn new(plans: impl IntoIterator<Item = CommitPlan>) -> (Self, mpsc::Receiver<StoreTransition>) {
        let (transitions, receiver) = mpsc::channel();
        (
            Self {
                inner: Arc::new(ScriptedStoreInner {
                    state: Mutex::new(EventsSnapshot::default()),
                    plans: Mutex::new(plans.into_iter().collect()),
                    reads_unavailable: AtomicBool::new(false),
                    transitions,
                }),
            },
            receiver,
        )
    }

    fn restore_reads(&self) {
        self.inner.reads_unavailable.store(false, Ordering::SeqCst);
    }
}

impl EventStore for ScriptedStore {
    type Error = &'static str;

    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        if self.inner.reads_unavailable.load(Ordering::SeqCst) {
            return Err("injected read failure");
        }
        Ok(self.inner.state.lock().unwrap().clone())
    }

    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        let mut state = self.inner.state.lock().unwrap();
        match decide(&state) {
            EventStoreDecision::NoChange(output) => {
                self.inner
                    .transitions
                    .send(StoreTransition::NoChange(state.revision().get()))
                    .unwrap();
                Ok(output)
            }
            EventStoreDecision::Commit { mutation, output } => {
                let plan = self
                    .inner
                    .plans
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or(CommitPlan::Committed);
                if matches!(plan, CommitPlan::NotCommitted) {
                    self.inner
                        .transitions
                        .send(StoreTransition::NotCommitted(state.revision().get()))
                        .unwrap();
                    return Err(EventStoreTransactionError::NotCommitted(
                        "injected non-commit",
                    ));
                }

                let mut next = mutation.into_snapshot();
                assert_eq!(next.revision().get(), state.revision().get() + 1);
                next.retain_changes(256);
                let revision = next.revision().get();
                *state = next;
                if matches!(
                    plan,
                    CommitPlan::CommittedThenUnreadable | CommitPlan::IndeterminateThenUnreadable
                ) {
                    self.inner.reads_unavailable.store(true, Ordering::SeqCst);
                }

                if matches!(
                    plan,
                    CommitPlan::Indeterminate | CommitPlan::IndeterminateThenUnreadable
                ) {
                    self.inner
                        .transitions
                        .send(StoreTransition::Indeterminate(revision))
                        .unwrap();
                    Err(EventStoreTransactionError::Indeterminate(
                        "injected lost commit acknowledgement",
                    ))
                } else {
                    self.inner
                        .transitions
                        .send(StoreTransition::Committed(revision))
                        .unwrap();
                    Ok(output)
                }
            }
        }
    }
}

#[derive(Clone)]
struct GateClock {
    inner: Arc<GateClockInner>,
}

struct GateClockInner {
    now: AtomicU64,
    waiter: Mutex<Option<(u64, Waker)>>,
    scheduled: mpsc::Sender<Timestamp>,
}

impl GateClock {
    fn new(initial: Timestamp) -> (Self, mpsc::Receiver<Timestamp>) {
        let (scheduled, receiver) = mpsc::channel();
        (
            Self {
                inner: Arc::new(GateClockInner {
                    now: AtomicU64::new(initial.as_secs()),
                    waiter: Mutex::new(None),
                    scheduled,
                }),
            },
            receiver,
        )
    }

    fn advance_to(&self, now: Timestamp) {
        self.inner.now.store(now.as_secs(), Ordering::SeqCst);
        let ready = {
            let mut waiter = self.inner.waiter.lock().unwrap();
            if waiter
                .as_ref()
                .is_some_and(|(deadline, _)| *deadline <= now.as_secs())
            {
                waiter.take().map(|(_, waker)| waker)
            } else {
                None
            }
        };
        if let Some(waker) = ready {
            waker.wake();
        }
    }
}

impl Clock for GateClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_secs(self.inner.now.load(Ordering::SeqCst))
    }

    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.inner.scheduled.send(deadline).unwrap();
        Box::pin(Deadline {
            clock: self.clone(),
            deadline: deadline.as_secs(),
        })
    }
}

struct Deadline {
    clock: GateClock,
    deadline: u64,
}

impl Future for Deadline {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        if self.clock.inner.now.load(Ordering::SeqCst) >= self.deadline {
            return Poll::Ready(());
        }
        let mut waiter = self.clock.inner.waiter.lock().unwrap();
        *waiter = Some((self.deadline, context.waker().clone()));
        if self.clock.inner.now.load(Ordering::SeqCst) >= self.deadline {
            waiter.take();
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

struct Signal(mpsc::Sender<()>);

impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.0.send(()).unwrap();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.send(()).unwrap();
    }
}

fn arm<F: Future>(future: Pin<&mut F>, signal: mpsc::Sender<()>) {
    let waker = Waker::from(Arc::new(Signal(signal)));
    assert!(future.poll(&mut Context::from_waker(&waker)).is_pending());
}

fn expiring_event(content: &str) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .tag(Tag::parse(["expiration", &EXPIRY.to_string()]).unwrap())
        .custom_created_at(Timestamp::from_secs(START))
        .finalize(&Keys::generate())
        .unwrap()
}

fn expect_transition(transitions: &mpsc::Receiver<StoreTransition>, expected: StoreTransition) {
    assert_eq!(transitions.recv_timeout(BOUND), Ok(expected));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn successful_accept_survives_post_commit_read_failure_with_wake_and_expiry_schedule() {
    let (store, transitions) = ScriptedStore::new([CommitPlan::CommittedThenUnreadable]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store, clock).unwrap();
    let changes = events.subscribe_changes();

    let accepted = events.accept(expiring_event("successful commit"), None);
    expect_transition(&transitions, StoreTransition::Committed(1));
    let scheduled_deadline = scheduled.recv_timeout(BOUND);

    assert_eq!(
        (
            accepted.is_ok(),
            changes.has_changed().unwrap(),
            changes.borrow().get(),
            scheduled_deadline,
        ),
        (true, true, 1, Ok(Timestamp::from_secs(EXPIRY))),
        "successful commit must retain its result, publish revision, and schedule expiry; accept returned {accepted:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn autonomous_committed_indeterminate_expiry_publishes_actual_revision() {
    let (store, transitions) =
        ScriptedStore::new([CommitPlan::Committed, CommitPlan::Indeterminate]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store, clock.clone()).unwrap();
    events
        .accept(expiring_event("autonomous indeterminate"), None)
        .unwrap();
    expect_transition(&transitions, StoreTransition::Committed(1));
    assert_eq!(
        scheduled.recv_timeout(BOUND),
        Ok(Timestamp::from_secs(EXPIRY))
    );

    let mut changes = events.subscribe_changes();
    {
        let (wake_tx, wake_rx) = mpsc::channel();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), wake_tx);
        clock.advance_to(Timestamp::from_secs(EXPIRY));
        expect_transition(&transitions, StoreTransition::Indeterminate(2));

        assert_eq!(
            wake_rx.recv_timeout(BOUND),
            Ok(()),
            "committed autonomous expiry did not publish its actual revision"
        );
    }
    assert_eq!(changes.borrow().get(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explicit_recovery_committed_indeterminate_publishes_actual_revision() {
    let (store, transitions) = ScriptedStore::new([
        CommitPlan::Committed,
        CommitPlan::NotCommitted,
        CommitPlan::Indeterminate,
    ]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store, clock.clone()).unwrap();
    events
        .accept(expiring_event("recovery indeterminate"), None)
        .unwrap();
    expect_transition(&transitions, StoreTransition::Committed(1));
    assert_eq!(
        scheduled.recv_timeout(BOUND),
        Ok(Timestamp::from_secs(EXPIRY))
    );

    let mut conditions = events.subscribe_condition();
    {
        let (condition_tx, condition_rx) = mpsc::channel();
        let mut condition_changed = std::pin::pin!(conditions.changed());
        arm(condition_changed.as_mut(), condition_tx);
        clock.advance_to(Timestamp::from_secs(EXPIRY));
        expect_transition(&transitions, StoreTransition::NotCommitted(1));
        assert_eq!(condition_rx.recv_timeout(BOUND), Ok(()));
    }
    assert_eq!(*conditions.borrow(), EventsCondition::ExpiryBlocked);

    let mut changes = events.subscribe_changes();
    let recovery;
    {
        let (wake_tx, wake_rx) = mpsc::channel();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), wake_tx);
        recovery = events.recover_expiry();
        expect_transition(&transitions, StoreTransition::Indeterminate(2));
        assert_eq!(
            wake_rx.recv_timeout(BOUND),
            Ok(()),
            "committed recovery did not publish its actual revision"
        );
    }
    assert!(matches!(
        recovery,
        Err(ExpiryRecoveryError::Indeterminate(
            "injected lost commit acknowledgement"
        ))
    ));
    assert_eq!(changes.borrow().get(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restored_recovery_publishes_previously_unreadable_committed_revision_on_no_change() {
    let (store, transitions) = ScriptedStore::new([
        CommitPlan::Committed,
        CommitPlan::IndeterminateThenUnreadable,
    ]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
    events
        .accept(expiring_event("unreadable indeterminate"), None)
        .unwrap();
    expect_transition(&transitions, StoreTransition::Committed(1));
    assert_eq!(
        scheduled.recv_timeout(BOUND),
        Ok(Timestamp::from_secs(EXPIRY))
    );

    let mut conditions = events.subscribe_condition();
    {
        let (condition_tx, condition_rx) = mpsc::channel();
        let mut condition_changed = std::pin::pin!(conditions.changed());
        arm(condition_changed.as_mut(), condition_tx);
        clock.advance_to(Timestamp::from_secs(EXPIRY));
        expect_transition(&transitions, StoreTransition::Indeterminate(2));
        assert_eq!(condition_rx.recv_timeout(BOUND), Ok(()));
    }
    assert_eq!(*conditions.borrow(), EventsCondition::ExpiryBlocked);

    let mut changes = events.subscribe_changes();
    assert_eq!(changes.borrow().get(), 1);
    let recovery;
    {
        let (wake_tx, wake_rx) = mpsc::channel();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), wake_tx);
        store.restore_reads();
        recovery = events.recover_expiry();
        expect_transition(&transitions, StoreTransition::NoChange(2));
        assert_eq!(
            wake_rx.recv_timeout(BOUND),
            Ok(()),
            "no-change recovery did not publish the previously unreadable revision"
        );
    }
    assert_eq!(recovery, Ok(()));
    assert_eq!(changes.borrow().get(), 2);
}
