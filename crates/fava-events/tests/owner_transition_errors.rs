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
enum Plan {
    Committed,
    CommittedThenUnreadable,
    NotCommitted,
    Indeterminate,
    IndeterminateThenUnreadable,
}
#[derive(Debug, PartialEq, Eq)]
enum Transition {
    Committed(u64),
    NotCommitted(u64),
    Indeterminate(u64),
    NoChange(u64),
}
#[derive(Clone)]
struct Store {
    inner: Arc<Inner>,
}
struct Inner {
    state: Mutex<EventsSnapshot>,
    plans: Mutex<VecDeque<Plan>>,
    unreadable: AtomicBool,
    transitions: mpsc::Sender<Transition>,
}
impl Store {
    fn new(plans: impl IntoIterator<Item = Plan>) -> (Self, mpsc::Receiver<Transition>) {
        let (transitions, receiver) = mpsc::channel();
        (
            Self {
                inner: Arc::new(Inner {
                    state: Mutex::new(EventsSnapshot::default()),
                    plans: Mutex::new(plans.into_iter().collect()),
                    unreadable: AtomicBool::new(false),
                    transitions,
                }),
            },
            receiver,
        )
    }
    fn restore_reads(&self) {
        self.inner.unreadable.store(false, Ordering::SeqCst);
    }
}
impl EventStore for Store {
    type Error = &'static str;
    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        if self.inner.unreadable.load(Ordering::SeqCst) {
            Err("injected read failure")
        } else {
            Ok(self.inner.state.lock().unwrap().clone())
        }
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
                    .send(Transition::NoChange(state.revision().get()))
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
                    .unwrap_or(Plan::Committed);
                if matches!(plan, Plan::NotCommitted) {
                    self.inner
                        .transitions
                        .send(Transition::NotCommitted(state.revision().get()))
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
                    Plan::CommittedThenUnreadable | Plan::IndeterminateThenUnreadable
                ) {
                    self.inner.unreadable.store(true, Ordering::SeqCst);
                }
                if matches!(
                    plan,
                    Plan::Indeterminate | Plan::IndeterminateThenUnreadable
                ) {
                    self.inner
                        .transitions
                        .send(Transition::Indeterminate(revision))
                        .unwrap();
                    Err(EventStoreTransactionError::Indeterminate(
                        "injected lost commit acknowledgement",
                    ))
                } else {
                    self.inner
                        .transitions
                        .send(Transition::Committed(revision))
                        .unwrap();
                    Ok(output)
                }
            }
        }
    }
}

#[derive(Clone)]
struct GateClock {
    inner: Arc<ClockInner>,
}
struct ClockInner {
    now: AtomicU64,
    waiter: Mutex<Option<(u64, Waker)>>,
    scheduled: mpsc::Sender<Timestamp>,
}
impl GateClock {
    fn new(initial: Timestamp) -> (Self, mpsc::Receiver<Timestamp>) {
        let (scheduled, receiver) = mpsc::channel();
        (
            Self {
                inner: Arc::new(ClockInner {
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
    assert!(
        future
            .poll(&mut Context::from_waker(&Waker::from(Arc::new(Signal(
                signal
            )))))
            .is_pending()
    );
}
fn event(content: &str) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .tag(Tag::parse(["expiration", &EXPIRY.to_string()]).unwrap())
        .custom_created_at(Timestamp::from_secs(START))
        .finalize(&Keys::generate())
        .unwrap()
}
fn expect(transitions: &mpsc::Receiver<Transition>, expected: Transition) {
    assert_eq!(transitions.recv_timeout(BOUND), Ok(expected));
}

fn nonexpiring_event(content: &str) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .custom_created_at(Timestamp::from_secs(START))
        .finalize(&Keys::generate())
        .unwrap()
}

#[test]
fn indeterminate_accept_notification_allows_synchronous_accept_reentry() {
    super::assert_reentry_returns(|progress| {
        let (store, transitions) = Store::new([Plan::Indeterminate, Plan::Committed]);
        let (clock, _) = GateClock::new(Timestamp::from_secs(START));
        let events = Events::with_clock(store, clock).unwrap();
        let reentrant = events.clone();
        let mut changes = events.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        let nested = nonexpiring_event("nested indeterminate acceptance");
        super::arm(changed.as_mut(), progress.clone(), move || {
            reentrant.accept(nested.clone(), None).unwrap();
        });

        let result = events.accept(nonexpiring_event("indeterminate acceptance"), None);

        assert!(matches!(
            result,
            Err(fava_events::AcceptanceError::Indeterminate(
                "injected lost commit acknowledgement"
            ))
        ));
        expect(&transitions, Transition::Indeterminate(1));
        expect(&transitions, Transition::Committed(2));
        assert_eq!(events.current().unwrap().revision().get(), 2);
        progress.send("outer transition returned").unwrap();
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn expiry_failure_condition_notification_allows_synchronous_recovery_reentry() {
    let (store, transitions) =
        Store::new([Plan::Committed, Plan::NotCommitted, Plan::Indeterminate]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store, clock.clone()).unwrap();
    events.accept(event("expiry failure"), None).unwrap();
    expect(&transitions, Transition::Committed(1));
    assert_eq!(
        scheduled.recv_timeout(BOUND),
        Ok(Timestamp::from_secs(EXPIRY))
    );

    let reentered = Arc::new(AtomicBool::new(false));
    let nested = events.clone();
    let reentered_from_wake = Arc::clone(&reentered);
    let (progress_tx, progress_rx) = mpsc::channel();
    let mut conditions = events.subscribe_condition();
    let mut changed = std::pin::pin!(conditions.changed());
    super::arm(changed.as_mut(), progress_tx, move || {
        reentered_from_wake.store(
            matches!(
                nested.recover_expiry(),
                Err(ExpiryRecoveryError::Indeterminate(
                    "injected lost commit acknowledgement"
                ))
            ),
            Ordering::SeqCst,
        );
    });

    clock.advance_to(Timestamp::from_secs(EXPIRY));

    assert_eq!(progress_rx.recv_timeout(BOUND), Ok("callback entered"));
    assert_eq!(progress_rx.recv_timeout(BOUND), Ok("callback returned"));
    expect(&transitions, Transition::NotCommitted(1));
    expect(&transitions, Transition::Indeterminate(2));
    assert!(
        reentered.load(Ordering::SeqCst),
        "synchronous condition callback did not complete the reentrant recovery"
    );
    assert_eq!(events.current().unwrap().revision().get(), 2);
    assert_eq!(events.condition(), EventsCondition::ExpiryBlocked);
}

#[test]
fn dropping_events_closes_and_wakes_pending_observers() {
    let events = Events::new(fava_event_store_memory::MemoryEventStore::new()).unwrap();
    let mut revisions = events.subscribe_changes();
    let mut conditions = events.subscribe_condition();
    let (revision_wake_tx, revision_wake_rx) = mpsc::channel();
    let (condition_wake_tx, condition_wake_rx) = mpsc::channel();
    let mut revision_changed = std::pin::pin!(revisions.changed());
    let mut condition_changed = std::pin::pin!(conditions.changed());
    arm(revision_changed.as_mut(), revision_wake_tx);
    arm(condition_changed.as_mut(), condition_wake_tx);

    drop(events);

    revision_wake_rx.recv_timeout(BOUND).unwrap();
    condition_wake_rx.recv_timeout(BOUND).unwrap();
    assert!(matches!(
        revision_changed.poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Err(_))
    ));
    assert!(matches!(
        condition_changed.poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(Err(_))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn successful_accept_survives_post_commit_read_failure_with_wake_and_expiry_schedule() {
    let (store, transitions) = Store::new([Plan::CommittedThenUnreadable]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store, clock).unwrap();
    let changes = events.subscribe_changes();
    let accepted = events.accept(event("successful commit"), None);
    expect(&transitions, Transition::Committed(1));
    let scheduled_deadline = scheduled.recv_timeout(BOUND);
    assert_eq!(
        (
            accepted.is_ok(),
            changes.has_changed().unwrap(),
            changes.borrow().get(),
            scheduled_deadline
        ),
        (true, true, 1, Ok(Timestamp::from_secs(EXPIRY))),
        "successful commit must retain its result, publish revision, and schedule expiry; accept returned {accepted:?}"
    );
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn autonomous_committed_indeterminate_expiry_publishes_actual_revision() {
    let (store, transitions) = Store::new([Plan::Committed, Plan::Indeterminate]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store, clock.clone()).unwrap();
    events
        .accept(event("autonomous indeterminate"), None)
        .unwrap();
    expect(&transitions, Transition::Committed(1));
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
        expect(&transitions, Transition::Indeterminate(2));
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
    let (store, transitions) =
        Store::new([Plan::Committed, Plan::NotCommitted, Plan::Indeterminate]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store, clock.clone()).unwrap();
    events
        .accept(event("recovery indeterminate"), None)
        .unwrap();
    expect(&transitions, Transition::Committed(1));
    assert_eq!(
        scheduled.recv_timeout(BOUND),
        Ok(Timestamp::from_secs(EXPIRY))
    );
    let mut conditions = events.subscribe_condition();
    {
        let (tx, rx) = mpsc::channel();
        let mut changed = std::pin::pin!(conditions.changed());
        arm(changed.as_mut(), tx);
        clock.advance_to(Timestamp::from_secs(EXPIRY));
        expect(&transitions, Transition::NotCommitted(1));
        assert_eq!(rx.recv_timeout(BOUND), Ok(()));
    }
    assert_eq!(*conditions.borrow(), EventsCondition::ExpiryBlocked);
    let mut changes = events.subscribe_changes();
    let recovery;
    {
        let (tx, rx) = mpsc::channel();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), tx);
        recovery = events.recover_expiry();
        expect(&transitions, Transition::Indeterminate(2));
        assert_eq!(
            rx.recv_timeout(BOUND),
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
    let (store, transitions) = Store::new([Plan::Committed, Plan::IndeterminateThenUnreadable]);
    let (clock, scheduled) = GateClock::new(Timestamp::from_secs(START));
    let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
    events
        .accept(event("unreadable indeterminate"), None)
        .unwrap();
    expect(&transitions, Transition::Committed(1));
    assert_eq!(
        scheduled.recv_timeout(BOUND),
        Ok(Timestamp::from_secs(EXPIRY))
    );
    let mut conditions = events.subscribe_condition();
    {
        let (tx, rx) = mpsc::channel();
        let mut changed = std::pin::pin!(conditions.changed());
        arm(changed.as_mut(), tx);
        clock.advance_to(Timestamp::from_secs(EXPIRY));
        expect(&transitions, Transition::Indeterminate(2));
        assert_eq!(rx.recv_timeout(BOUND), Ok(()));
    }
    assert_eq!(*conditions.borrow(), EventsCondition::ExpiryBlocked);
    let mut changes = events.subscribe_changes();
    assert_eq!(changes.borrow().get(), 1);
    let recovery;
    {
        let (tx, rx) = mpsc::channel();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), tx);
        store.restore_reads();
        recovery = events.recover_expiry();
        expect(&transitions, Transition::NoChange(2));
        assert_eq!(
            rx.recv_timeout(BOUND),
            Ok(()),
            "no-change recovery did not publish the previously unreadable revision"
        );
    }
    assert_eq!(recovery, Ok(()));
    assert_eq!(changes.borrow().get(), 2);
}
