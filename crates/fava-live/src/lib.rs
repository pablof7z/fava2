//! Shared observation of one current immutable value.
#![doc = include_str!("../README.md")]

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::task::Poll;

use tokio::sync::watch;

mod derived;

pub use derived::Input;

/// The producer has closed, so no later value can be published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

impl fmt::Display for Closed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("live value is closed")
    }
}

impl std::error::Error for Closed {}

type Retained = dyn Send + Sync + 'static;
type RetentionSlot = Mutex<Option<Arc<Retained>>>;

struct Retentions {
    slots: Vec<Weak<RetentionSlot>>,
}

struct SharedState<T> {
    current: Arc<T>,
    revision: u64,
    closed: bool,
}

struct Shared<T> {
    state: RwLock<SharedState<T>>,
    retentions: Mutex<Retentions>,
}

impl<T> Shared<T> {
    fn begin_close(&self) -> Vec<Weak<RetentionSlot>> {
        let mut state = self.state.write().expect("live value lock poisoned");
        if state.closed {
            return Vec::new();
        }
        state.closed = true;
        let mut retentions = self
            .retentions
            .lock()
            .expect("live retention lock poisoned");
        std::mem::take(&mut retentions.slots)
    }

    fn release(slots: Vec<Weak<RetentionSlot>>) {
        let mut retained = Vec::new();
        for slot in slots {
            if let Some(slot) = slot.upgrade() {
                let registration = { slot.lock().expect("live retention slot poisoned").take() };
                retained.extend(registration);
            }
        }
        drop(retained);
    }

    fn is_closed(&self) -> bool {
        self.state.read().expect("live value lock poisoned").closed
    }

    fn retain(&self, retained: Arc<Retained>) -> Arc<RetentionSlot> {
        let slot = Arc::new(Mutex::new(Some(retained)));
        let closed = {
            let state = self.state.read().expect("live value lock poisoned");
            if state.closed {
                true
            } else {
                let mut retentions = self
                    .retentions
                    .lock()
                    .expect("live retention lock poisoned");
                retentions.slots.retain(|slot| slot.strong_count() != 0);
                retentions.slots.push(Arc::downgrade(&slot));
                false
            }
        };
        if closed {
            let registration = { slot.lock().expect("live retention slot poisoned").take() };
            drop(registration);
        }
        slot
    }
}

enum ProducerState {
    Open(watch::Sender<()>),
    Closing,
    Closed,
}

struct Producer<T> {
    shared: Arc<Shared<T>>,
    state: Mutex<ProducerState>,
    receiver: watch::Receiver<()>,
}

impl<T> Producer<T> {
    fn close(&self) {
        let (sender, retentions) = {
            let mut state = self.state.lock().expect("live producer lock poisoned");
            let sender = match std::mem::replace(&mut *state, ProducerState::Closing) {
                ProducerState::Open(sender) => sender,
                ProducerState::Closing => return,
                ProducerState::Closed => {
                    *state = ProducerState::Closed;
                    return;
                }
            };
            (sender, self.shared.begin_close())
        };
        Shared::<T>::release(retentions);
        *self.state.lock().expect("live producer lock poisoned") = ProducerState::Closed;
        drop(sender);
    }
}

impl<T> Drop for Producer<T> {
    fn drop(&mut self) {
        self.close();
    }
}

/// The producer for one current immutable value.
pub struct Value<T> {
    producer: Arc<Producer<T>>,
}

/// A wake and retired value produced by [`Value::replace`].
///
/// The replacement is already installed. Dispatching only wakes attached
/// views and releases the retired value; it never writes a captured level.
/// Keeping a notification pending does not keep the producer or its wake
/// channel open.
pub struct Notification<T> {
    producer: Weak<Producer<T>>,
    immediate_sender: Option<watch::Sender<()>>,
    retired: Arc<T>,
}

impl<T> Notification<T> {
    /// Wakes attached views and releases the retired value.
    ///
    /// No observation lock is held while a waker or retired-value destructor
    /// runs, so either may reenter observation.
    pub fn notify(self) {
        let Self {
            producer,
            immediate_sender,
            retired,
        } = self;
        let sender = immediate_sender.or_else(|| {
            producer.upgrade().and_then(|producer| {
                let state = producer.state.lock().expect("live producer lock poisoned");
                match &*state {
                    ProducerState::Open(sender) => Some(sender.clone()),
                    ProducerState::Closing | ProducerState::Closed => None,
                }
            })
        });
        match sender {
            Some(sender) => {
                sender.send_replace(());
                drop(retired);
                drop(sender);
            }
            None => drop(retired),
        }
    }
}

impl<T> Clone for Value<T> {
    fn clone(&self) -> Self {
        Self {
            producer: Arc::clone(&self.producer),
        }
    }
}

impl<T> Value<T> {
    /// Creates a producer with its initial current value.
    pub fn new(initial: T) -> Self {
        let (sender, receiver) = watch::channel(());
        Self {
            producer: Arc::new(Producer {
                shared: Arc::new(Shared {
                    state: RwLock::new(SharedState {
                        current: Arc::new(initial),
                        revision: 0,
                        closed: false,
                    }),
                    retentions: Mutex::new(Retentions { slots: Vec::new() }),
                }),
                state: Mutex::new(ProducerState::Open(sender)),
                receiver,
            }),
        }
    }

    /// Returns the current immutable snapshot without consuming a wake.
    pub fn snapshot(&self) -> Arc<T> {
        self.level().value_arc()
    }

    /// Returns the revision of the current immutable value.
    pub fn revision(&self) -> u64 {
        self.level().revision()
    }

    /// Captures the value, revision, and closure fact from one coherent level.
    pub fn level(&self) -> Level<T> {
        self.producer.shared.level()
    }

    /// Attaches a live view at the current level with an independent cursor.
    pub fn live(&self) -> Live<T> {
        let mut receiver = {
            let state = self
                .producer
                .state
                .lock()
                .expect("live producer lock poisoned");
            match &*state {
                ProducerState::Open(sender) => sender.subscribe(),
                ProducerState::Closing | ProducerState::Closed => self.producer.receiver.clone(),
            }
        };
        receiver.borrow_and_update();
        Live {
            view: View::Source {
                shared: Arc::clone(&self.producer.shared),
                receiver,
                retention: None,
            },
        }
    }

    /// Replaces the current value and wakes attached views.
    ///
    /// Notification callbacks and replaced or rejected payload destructors run
    /// after observation locks are released, so they may call observation
    /// methods.
    pub fn set(&self, value: T) -> Result<(), Closed> {
        match self.replace_inner(value, true) {
            Ok(notification) => {
                notification.notify();
                Ok(())
            }
            Err(rejected) => {
                drop(rejected);
                Err(Closed)
            }
        }
    }

    /// Installs a replacement without waking views or dropping either payload.
    ///
    /// The returned notification owns the wake and retired value so an outer
    /// owner can finish its serialized transition before dispatching them. If
    /// the producer is closed, the original input is returned unchanged.
    pub fn replace(&self, value: T) -> Result<Notification<T>, T> {
        self.replace_inner(value, false)
    }

    fn replace_inner(&self, value: T, retain_immediate_sender: bool) -> Result<Notification<T>, T> {
        let producer = Arc::downgrade(&self.producer);
        let state = self
            .producer
            .state
            .lock()
            .expect("live producer lock poisoned");
        let ProducerState::Open(_) = &*state else {
            drop(state);
            return Err(value);
        };
        let immediate_sender = match &*state {
            ProducerState::Open(sender) if retain_immediate_sender => Some(sender.clone()),
            ProducerState::Open(_) => None,
            ProducerState::Closing | ProducerState::Closed => unreachable!(),
        };
        let replacement = Arc::new(value);
        let retired = {
            let mut shared = self
                .producer
                .shared
                .state
                .write()
                .expect("live value lock poisoned");
            shared.revision += 1;
            std::mem::replace(&mut shared.current, replacement)
        };
        drop(state);
        Ok(Notification {
            producer,
            immediate_sender,
            retired,
        })
    }

    /// Closes the producer. Repeated calls are harmless.
    ///
    /// Readable closure and retained-registration release complete before a
    /// waiter can receive [`Closed`]. Registration destructors run without an
    /// observation lock held.
    pub fn close(&self) {
        self.producer.close();
    }

    /// Reports whether this producer has closed.
    pub fn is_closed(&self) -> bool {
        self.producer.shared.is_closed()
    }
}

/// An independently attached view of one current immutable value.
///
/// A view either follows a [`Value`] or is derived from other views
/// ([`Live::map`], [`Live::zip`], [`Live::all`], [`Live::derived`]). A derived
/// view computes its value when read and reuses it until an input changes.
pub struct Live<T> {
    view: View<T>,
}

enum View<T> {
    Source {
        shared: Arc<Shared<T>>,
        receiver: watch::Receiver<()>,
        retention: Option<Arc<RetentionSlot>>,
    },
    Derived {
        node: Arc<dyn derived::Node<T>>,
        changes: Changes,
        retention: Option<Arc<Retained>>,
    },
}

/// One coherent captured level of a live value.
pub struct Level<T> {
    current: Arc<T>,
    revision: u64,
    closed: bool,
}

impl<T> Level<T> {
    /// Clones the captured immutable value handle.
    pub fn value_arc(&self) -> Arc<T> {
        Arc::clone(&self.current)
    }

    /// Borrows the captured immutable value.
    pub fn value(&self) -> &T {
        &self.current
    }

    /// Returns the revision paired with the captured value.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Reports whether the producer was closed at this captured level.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

impl<T> Shared<T> {
    fn level(&self) -> Level<T> {
        let state = self.state.read().expect("live value lock poisoned");
        Level {
            current: Arc::clone(&state.current),
            revision: state.revision,
            closed: state.closed,
        }
    }
}

/// A type-erased, wake-only cursor for a live value.
///
/// Creating it starts no task and consumes no wake. A wake means only "this
/// may have changed, read again"; it carries no value.
#[derive(Clone)]
pub struct Changes {
    kind: ChangesKind,
}

#[derive(Clone)]
enum ChangesKind {
    Watch(watch::Receiver<()>),
    Any(Vec<Changes>),
    /// Inputs chosen from the value of `outer`: when `outer` wakes, the
    /// inner cursors are taken again from `inners_now`.
    Collected {
        outer: Box<Changes>,
        inners: Vec<Changes>,
        inners_now: Arc<dyn Fn() -> Vec<Changes> + Send + Sync>,
    },
}

type Wait<'a> = Pin<Box<dyn Future<Output = Result<(), Closed>> + Send + 'a>>;

impl Changes {
    fn watch(receiver: watch::Receiver<()>) -> Self {
        Self {
            kind: ChangesKind::Watch(receiver),
        }
    }

    pub(crate) fn any(changes: Vec<Changes>) -> Self {
        Self {
            kind: ChangesKind::Any(changes),
        }
    }

    pub(crate) fn collected(
        outer: Changes,
        inners_now: Arc<dyn Fn() -> Vec<Changes> + Send + Sync>,
    ) -> Self {
        Self {
            kind: ChangesKind::Collected {
                outer: Box::new(outer),
                inners: inners_now(),
                inners_now,
            },
        }
    }

    /// Awaits this cursor's next wake.
    pub async fn changed(&mut self) -> Result<(), Closed> {
        self.wait().await
    }

    fn wait(&mut self) -> Wait<'_> {
        match &mut self.kind {
            ChangesKind::Watch(receiver) => {
                Box::pin(async move { receiver.changed().await.map_err(|_| Closed) })
            }
            ChangesKind::Any(changes) => Box::pin(async move {
                first(changes.iter_mut().map(Changes::wait).collect())
                    .await
                    .map(|_| ())
                    .ok_or(Closed)
            }),
            ChangesKind::Collected {
                outer,
                inners,
                inners_now,
            } => Box::pin(async move {
                let woke = {
                    let mut waits = vec![outer.wait()];
                    waits.extend(inners.iter_mut().map(Changes::wait));
                    first(waits).await
                };
                match woke {
                    None => Err(Closed),
                    Some(0) => {
                        *inners = inners_now();
                        Ok(())
                    }
                    Some(_) => Ok(()),
                }
            }),
        }
    }

    /// Reports whether no further wake can come.
    pub fn is_closed(&self) -> bool {
        match &self.kind {
            ChangesKind::Watch(receiver) => receiver.has_changed().is_err(),
            ChangesKind::Any(changes) => changes.iter().all(Changes::is_closed),
            ChangesKind::Collected { outer, inners, .. } => {
                outer.is_closed() && inners.iter().all(Changes::is_closed)
            }
        }
    }
}

/// Resolves with the index of the first wait that wakes, or `None` once every
/// wait has closed.
async fn first(mut waits: Vec<Wait<'_>>) -> Option<usize> {
    let mut closed = vec![false; waits.len()];
    std::future::poll_fn(|context| {
        let mut open = false;
        for (index, wait) in waits.iter_mut().enumerate() {
            if closed[index] {
                continue;
            }
            match wait.as_mut().poll(context) {
                Poll::Ready(Ok(())) => return Poll::Ready(Some(index)),
                Poll::Ready(Err(Closed)) => closed[index] = true,
                Poll::Pending => open = true,
            }
        }
        if open {
            Poll::Pending
        } else {
            Poll::Ready(None)
        }
    })
    .await
}

impl<T> Clone for Live<T> {
    fn clone(&self) -> Self {
        let view = match &self.view {
            View::Source {
                shared,
                receiver,
                retention,
            } => {
                let mut receiver = receiver.clone();
                receiver.borrow_and_update();
                View::Source {
                    shared: Arc::clone(shared),
                    receiver,
                    retention: retention.clone(),
                }
            }
            View::Derived {
                node, retention, ..
            } => View::Derived {
                node: Arc::clone(node),
                changes: node.changes(),
                retention: retention.clone(),
            },
        };
        Self { view }
    }
}

impl<T> Live<T> {
    /// Returns true when both handles are the same view; false says nothing
    /// about the values they hold.
    pub fn ptr_eq(&self, other: &Live<T>) -> bool {
        match (&self.view, &other.view) {
            (View::Source { shared: left, .. }, View::Source { shared: right, .. }) => {
                Arc::ptr_eq(left, right)
            }
            (View::Derived { node: left, .. }, View::Derived { node: right, .. }) => {
                Arc::ptr_eq(left, right)
            }
            _ => false,
        }
    }

    /// Returns the current immutable snapshot without consuming a wake.
    pub fn snapshot(&self) -> Arc<T> {
        self.level().value_arc()
    }

    /// Returns the revision of the current immutable value.
    pub fn revision(&self) -> u64 {
        self.level().revision()
    }

    /// Captures the value, revision, and closure fact from one coherent level.
    ///
    /// For a derived view this computes the value if an input changed since
    /// it was last computed.
    pub fn level(&self) -> Level<T> {
        match &self.view {
            View::Source { shared, .. } => shared.level(),
            View::Derived { node, .. } => node.read().0,
        }
    }

    /// Creates a type-erased wake-only cursor without reading the value.
    pub fn changes(&self) -> Changes {
        match &self.view {
            View::Source { receiver, .. } => {
                let mut receiver = receiver.clone();
                receiver.borrow_and_update();
                Changes::watch(receiver)
            }
            View::Derived { node, .. } => node.changes(),
        }
    }

    /// Awaits the next wake for this view's independent cursor.
    pub async fn changed(&mut self) -> Result<(), Closed> {
        match &mut self.view {
            View::Source { receiver, .. } => receiver.changed().await.map_err(|_| Closed),
            View::Derived { changes, .. } => changes.changed().await,
        }
    }

    /// Reports producer closure as a readable current fact. A derived view is
    /// closed once all of its inputs are.
    pub fn is_closed(&self) -> bool {
        match &self.view {
            View::Source { shared, .. } => shared.is_closed(),
            View::Derived { node, .. } => node.is_closed(),
        }
    }

    /// Retains an existing work registration until this view is dropped or the
    /// producer closes. Handle implementations use this to attach views without
    /// opening another operation. A registration attached after closure is
    /// destroyed without an observation lock held.
    #[doc(hidden)]
    pub fn retain_registration<R>(mut self, registration: Arc<R>) -> Self
    where
        R: Send + Sync + 'static,
    {
        let registration: Arc<Retained> = registration;
        match &mut self.view {
            View::Source {
                shared, retention, ..
            } => *retention = Some(shared.retain(registration)),
            View::Derived { retention, .. } => *retention = Some(registration),
        }
        self
    }

    /// The leaf revisions this view's current value was computed from.
    pub(crate) fn stamp(&self) -> derived::Stamp {
        match &self.view {
            View::Source { shared, .. } => {
                vec![(
                    Arc::as_ptr(shared) as *const () as usize,
                    shared.level().revision,
                )]
            }
            View::Derived { node, .. } => node.read().1,
        }
    }

    #[cfg(test)]
    fn receiver(&self) -> &watch::Receiver<()> {
        match &self.view {
            View::Source { receiver, .. } => receiver,
            View::Derived { .. } => panic!("derived views have no single receiver"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex, mpsc};
    use std::task::{Context, Poll, Waker};
    use std::thread;
    use std::time::Duration;

    use super::{Closed, Value};

    struct NonClone(u64);

    struct DropAction(Option<Box<dyn FnOnce() + Send + Sync>>);

    impl DropAction {
        fn none() -> Self {
            Self(None)
        }

        fn new(action: impl FnOnce() + Send + Sync + 'static) -> Self {
            Self(Some(Box::new(action)))
        }
    }

    impl Drop for DropAction {
        fn drop(&mut self) {
            if let Some(action) = self.0.take() {
                action();
            }
        }
    }

    struct CallbackPayload {
        revision: u64,
        _drop: DropAction,
    }

    impl CallbackPayload {
        fn inert(revision: u64) -> Self {
            Self {
                revision,
                _drop: DropAction::none(),
            }
        }

        fn on_drop(revision: u64, action: impl FnOnce() + Send + Sync + 'static) -> Self {
            Self {
                revision,
                _drop: DropAction::new(action),
            }
        }
    }

    struct ReentrantWake {
        value: Value<u64>,
        completed: mpsc::Sender<()>,
        ran: AtomicBool,
    }

    impl ReentrantWake {
        fn reenter(&self) {
            if self.ran.swap(true, Ordering::SeqCst) {
                return;
            }
            let live = self.value.live();
            assert_eq!(live.snapshot().as_ref(), &1);
            self.value.close();
            assert!(live.is_closed());
            self.completed
                .send(())
                .expect("wake observation remains open");
        }
    }

    impl std::task::Wake for ReentrantWake {
        fn wake(self: Arc<Self>) {
            self.reenter();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.reenter();
        }
    }

    struct ClosingPayloadWake {
        value: Value<CallbackPayload>,
        ran: AtomicBool,
    }

    impl ClosingPayloadWake {
        fn close(&self) {
            if !self.ran.swap(true, Ordering::SeqCst) {
                self.value.close();
            }
        }
    }

    impl std::task::Wake for ClosingPayloadWake {
        fn wake(self: Arc<Self>) {
            self.close();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.close();
        }
    }

    #[test]
    fn constructs_reads_and_updates_non_clone_values_without_an_executor() {
        let value = Value::new(NonClone(1));
        let live = value.live();
        assert_eq!(value.snapshot().0, 1);
        assert_eq!(live.snapshot().0, 1);

        value.set(NonClone(2)).unwrap();

        assert_eq!(value.snapshot().0, 2);
        assert_eq!(live.snapshot().0, 2);
    }

    #[test]
    fn pointer_identity_names_one_live_view() {
        let value = Value::new(7_u64);
        let first = value.live();
        let second = value.live();
        assert!(first.ptr_eq(&second));
        assert!(first.ptr_eq(&first.clone()));

        let equal = Value::new(7_u64).live();
        assert!(!first.ptr_eq(&equal));

        let mapped_a = first.map(|value| value + 1);
        let mapped_b = first.map(|value| value + 1);
        assert!(!mapped_a.ptr_eq(&mapped_b));
        assert!(mapped_a.ptr_eq(&mapped_a.clone()));
    }

    #[test]
    fn replace_installs_before_its_notification_and_preserves_the_retired_value() {
        let (dropped, observed_drop) = mpsc::channel();
        let value = Value::new(CallbackPayload::on_drop(0, move || {
            dropped.send(()).expect("drop observation remains open");
        }));
        let live = value.live();

        let notification = match value.replace(CallbackPayload::inert(1)) {
            Ok(notification) => notification,
            Err(_) => panic!("open producer rejected replacement"),
        };

        assert_eq!(value.snapshot().revision, 1);
        assert!(!live.receiver().has_changed().unwrap());
        assert!(matches!(
            observed_drop.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));

        notification.notify();

        assert!(live.receiver().has_changed().unwrap());
        observed_drop
            .recv_timeout(Duration::from_secs(1))
            .expect("retired value was not released by notification");
    }

    #[test]
    fn rejected_replace_returns_the_original_non_clone_value() {
        let value = Value::new(NonClone(1));
        value.close();

        let rejected = match value.replace(NonClone(2)) {
            Ok(_) => panic!("closed producer accepted replacement"),
            Err(rejected) => rejected,
        };

        assert_eq!(rejected.0, 2);
        assert_eq!(value.snapshot().0, 1);
    }

    #[test]
    fn pending_notification_does_not_keep_the_producer_open() {
        let value = Value::new(0);
        let live = value.live();
        let notification = value.replace(1).unwrap();

        drop(value);

        assert!(live.is_closed());
        assert_eq!(live.snapshot().as_ref(), &1);
        notification.notify();
    }

    #[test]
    fn delayed_notifications_never_reinstall_an_older_level() {
        let value = Value::new(0);
        let older = value.replace(1).unwrap();
        let newer = value.replace(2).unwrap();

        newer.notify();
        older.notify();

        let level = value.level();
        assert_eq!(level.value(), &2);
        assert_eq!(level.revision(), 2);
    }

    #[tokio::test]
    async fn captured_levels_pair_each_value_with_its_exact_revision() {
        let value = Value::new(0_u64);
        let writer = value.clone();
        let mut live = value.live();
        let thread = thread::spawn(move || {
            for revision in 1..=10_000 {
                writer.set(revision).unwrap();
            }
            writer.close();
        });
        tokio::time::timeout(Duration::from_secs(1), async {
            while live.changed().await.is_ok() {
                let level = live.level();
                assert_eq!(*level.value(), level.revision());
            }
        })
        .await
        .unwrap();
        thread.join().unwrap();
        let level = live.level();
        assert_eq!(*level.value(), level.revision());
        assert!(level.is_closed());
    }

    #[test]
    fn notification_waker_can_reenter_live_and_close_without_deadlock() {
        let value = Value::new(0_u64);
        let mut live = value.live();
        let (completed, observed_completion) = mpsc::channel();
        let waker = Waker::from(Arc::new(ReentrantWake {
            value: value.clone(),
            completed,
            ran: AtomicBool::new(false),
        }));
        let mut context = Context::from_waker(&waker);
        let mut changed = Box::pin(live.changed());
        assert_eq!(changed.as_mut().poll(&mut context), Poll::Pending);

        let setter = value.clone();
        let (set_completed, observed_set) = mpsc::channel();
        let update = thread::spawn(move || {
            let result = setter.set(1);
            set_completed
                .send(result)
                .expect("set observation remains open");
        });

        observed_completion
            .recv_timeout(Duration::from_secs(1))
            .expect("notification waker deadlocked while reentering observation");
        assert_eq!(
            observed_set
                .recv_timeout(Duration::from_secs(1))
                .expect("set did not finish after notification reentry"),
            Ok(())
        );
        update.join().expect("update thread panicked");

        assert_eq!(changed.as_mut().poll(&mut context), Poll::Ready(Ok(())));
        drop(changed);
        let mut closed = Box::pin(live.changed());
        assert_eq!(closed.as_mut().poll(&mut context), Poll::Ready(Err(Closed)));
    }

    #[test]
    fn immediate_set_drops_the_retired_payload_before_its_sender() {
        let value = Value::new(CallbackPayload::inert(0));
        let receiver = Arc::new(Mutex::new(None::<tokio::sync::watch::Receiver<()>>));
        let receiver_on_drop = Arc::clone(&receiver);
        let (dropped, observed_drop) = mpsc::channel();
        value
            .set(CallbackPayload::on_drop(1, move || {
                let mut receiver = receiver_on_drop
                    .lock()
                    .expect("receiver holder lock poisoned")
                    .take()
                    .expect("receiver installed before payload retirement");
                receiver.borrow_and_update();
                dropped
                    .send(receiver.has_changed().is_err())
                    .expect("drop observation remains open");
            }))
            .unwrap();
        let mut live = value.live();
        *receiver.lock().expect("receiver holder lock poisoned") = Some(live.receiver().clone());
        let waker = Waker::from(Arc::new(ClosingPayloadWake {
            value: value.clone(),
            ran: AtomicBool::new(false),
        }));
        let mut context = Context::from_waker(&waker);
        let mut changed = Box::pin(live.changed());
        assert_eq!(changed.as_mut().poll(&mut context), Poll::Pending);

        value.set(CallbackPayload::inert(2)).unwrap();

        assert!(
            !observed_drop
                .recv_timeout(Duration::from_secs(1))
                .expect("retired payload destructor did not run")
        );
        assert_eq!(changed.as_mut().poll(&mut context), Poll::Ready(Ok(())));
        assert!(value.is_closed());
    }

    #[test]
    fn replaced_payload_destructor_can_reenter_snapshot_and_attachment() {
        let holder = Arc::new(Mutex::new(None::<Value<CallbackPayload>>));
        let weak_holder = Arc::downgrade(&holder);
        let (dropped, observed_drop) = mpsc::channel();
        let initial = CallbackPayload::on_drop(0, move || {
            let value = weak_holder
                .upgrade()
                .expect("value holder remains alive")
                .lock()
                .expect("value holder lock poisoned")
                .as_ref()
                .expect("value remains installed")
                .clone();
            assert_eq!(value.snapshot().revision, 1);
            assert_eq!(value.live().snapshot().revision, 1);
            dropped.send(()).expect("drop observation remains open");
        });
        let value = Value::new(initial);
        *holder.lock().expect("value holder lock poisoned") = Some(value.clone());
        let updater = value.clone();
        let update = thread::spawn(move || updater.set(CallbackPayload::inert(1)));

        observed_drop
            .recv_timeout(Duration::from_secs(1))
            .expect("replaced payload destructor did not finish outside observation locks");
        assert_eq!(update.join().expect("update thread panicked"), Ok(()));
        holder.lock().expect("value holder lock poisoned").take();
    }

    #[test]
    fn rejected_payload_destructor_can_reenter_attachment() {
        let value = Value::new(CallbackPayload::inert(0));
        value.close();
        let observer = value.clone();
        let (dropped, observed_drop) = mpsc::channel();
        let rejected = CallbackPayload::on_drop(1, move || {
            let live = observer.live();
            assert!(live.is_closed());
            assert_eq!(live.snapshot().revision, 0);
            dropped.send(()).expect("drop observation remains open");
        });
        let setter = value.clone();
        let update = thread::spawn(move || setter.set(rejected));

        observed_drop
            .recv_timeout(Duration::from_secs(1))
            .expect("rejected payload destructor did not finish outside observation locks");
        assert_eq!(update.join().expect("update thread panicked"), Err(Closed));
    }

    #[tokio::test]
    async fn readers_have_independent_cursors_and_clones_skip_anothers_backlog() {
        let value = Value::new(0);
        let mut first = value.live();
        let mut second = value.live();
        value.set(1).unwrap();

        first.changed().await.unwrap();
        let mut clone = first.clone();
        assert_eq!(second.changed().await, Ok(()));
        assert_eq!(second.snapshot().as_ref(), &1);

        value.set(2).unwrap();
        first.changed().await.unwrap();
        clone.changed().await.unwrap();
        assert_eq!(first.snapshot().as_ref(), &2);
        assert_eq!(clone.snapshot().as_ref(), &2);
    }

    #[tokio::test]
    async fn attaching_before_a_publish_cannot_miss_the_value() {
        let value = Value::new(0);
        let mut live = value.live();
        value.set(1).unwrap();

        assert_eq!(live.snapshot().as_ref(), &1);
        live.changed().await.unwrap();
        assert_eq!(live.snapshot().as_ref(), &1);
    }

    #[tokio::test]
    async fn cancelling_a_wait_does_not_consume_a_future_update() {
        let value = Value::new(0);
        let mut live = value.live();
        tokio::select! {
            biased;
            _ = std::future::ready(()) => {}
            result = live.changed() => panic!("unexpected change result: {result:?}"),
        }

        value.set(1).unwrap();
        assert_eq!(live.changed().await, Ok(()));
        assert_eq!(live.snapshot().as_ref(), &1);
    }

    #[tokio::test]
    async fn updates_coalesce_and_retained_snapshots_do_not_block_writers() {
        let value = Value::new(0);
        let mut live = value.live();
        let retained = live.snapshot();
        value.set(1).unwrap();
        value.set(2).unwrap();
        value.set(3).unwrap();

        live.changed().await.unwrap();
        assert_eq!(retained.as_ref(), &0);
        assert_eq!(live.snapshot().as_ref(), &3);
    }

    #[tokio::test]
    async fn final_unseen_value_precedes_closure_and_remains_readable() {
        let value = Value::new(0);
        let mut live = value.live();
        value.set(1).unwrap();
        drop(value);

        assert!(live.is_closed());
        assert_eq!(live.changed().await, Ok(()));
        assert_eq!(live.snapshot().as_ref(), &1);
        assert_eq!(live.changed().await, Err(Closed));
    }

    #[tokio::test]
    async fn explicit_close_is_idempotent_and_rejects_later_updates() {
        let value = Value::new(0);
        let live = value.live();
        value.close();
        value.close();

        assert!(value.is_closed());
        assert!(live.is_closed());
        assert_eq!(value.set(1), Err(Closed));
        assert_eq!(value.snapshot().as_ref(), &0);
    }

    #[tokio::test]
    async fn views_attached_or_cloned_after_close_read_the_final_level() {
        let value = Value::new(0);
        value.set(1).unwrap();
        value.close();
        let mut attached = value.live();
        let mut cloned = attached.clone();

        assert!(attached.is_closed());
        assert!(cloned.is_closed());
        assert_eq!(attached.snapshot().as_ref(), &1);
        assert_eq!(cloned.snapshot().as_ref(), &1);
        assert_eq!(attached.changed().await, Err(Closed));
        assert_eq!(cloned.changed().await, Err(Closed));
    }

    struct Registration {
        open: Arc<AtomicUsize>,
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            self.open.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn live_views_retain_one_existing_registration_only_until_close() {
        let open = Arc::new(AtomicUsize::new(1));
        let value = Value::new(0);
        let registration = Arc::new(Registration {
            open: Arc::clone(&open),
        });
        let first = value.live().retain_registration(registration);
        let second = first.clone();
        assert_eq!(open.load(Ordering::SeqCst), 1);

        value.set(1).unwrap();
        value.close();

        assert_eq!(open.load(Ordering::SeqCst), 0);
        assert_eq!(first.snapshot().as_ref(), &1);
        assert_eq!(second.snapshot().as_ref(), &1);
    }

    #[test]
    fn closed_result_follows_readable_closure_and_registration_release() {
        struct BlockingRegistration {
            started: mpsc::Sender<()>,
            release: Arc<(Mutex<bool>, Condvar)>,
        }

        impl Drop for BlockingRegistration {
            fn drop(&mut self) {
                self.started
                    .send(())
                    .expect("close test remains ready for registration release");
                let (released, wake) = &*self.release;
                let mut released = released.lock().expect("release lock poisoned");
                while !*released {
                    released = wake.wait(released).expect("release lock poisoned");
                }
            }
        }

        let value = Value::new(0);
        let producer = value.clone();
        let (started, release_started) = mpsc::channel();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let registration = Arc::new(BlockingRegistration {
            started,
            release: Arc::clone(&release),
        });
        let mut live = value.live().retain_registration(registration);
        let mut changed = Box::pin(live.changed());
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(changed.as_mut().poll(&mut context), Poll::Pending);
        let closer = thread::spawn(move || value.close());

        release_started
            .recv_timeout(Duration::from_secs(1))
            .expect("registration release did not start");
        assert_eq!(producer.set(1), Err(Closed));
        assert!(producer.is_closed());
        assert_eq!(producer.snapshot().as_ref(), &0);
        assert_eq!(changed.as_mut().poll(&mut context), Poll::Pending);

        let (released, wake) = &*release;
        *released.lock().expect("release lock poisoned") = true;
        wake.notify_all();
        closer.join().expect("close thread panicked");
        assert_eq!(
            changed.as_mut().poll(&mut context),
            Poll::Ready(Err(Closed))
        );
        drop(changed);
        assert!(live.is_closed());
    }

    #[test]
    fn registration_attached_after_close_drops_outside_observation_locks() {
        let value = Value::new(0);
        let live = value.live();
        value.close();
        let probe = live.clone();
        let (dropped, observed_drop) = mpsc::channel();
        let registration = Arc::new(DropAction::new(move || {
            assert!(probe.is_closed());
            dropped.send(()).expect("drop observation remains open");
        }));
        let attach = thread::spawn(move || live.retain_registration(registration));

        observed_drop
            .recv_timeout(Duration::from_secs(1))
            .expect("closed registration destructor did not finish outside observation locks");
        let retained = attach.join().expect("retention thread panicked");
        assert!(retained.is_closed());
    }
}
