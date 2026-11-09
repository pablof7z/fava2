//! Shared observation of one current immutable value.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::task::Poll;

use tokio::sync::watch;

mod derived;

pub use derived::Input;

/// The producer has closed, so no later value can be published.
///
/// Every wait, and [`Value::set`], returns this once a producer has closed
/// for good; it implements [`std::error::Error`].
///
/// # Examples
///
/// ```
/// use fava_live::{Closed, Value};
///
/// let value = Value::new(0);
/// value.close();
/// assert_eq!(value.set(1), Err(Closed));
/// ```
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
    identity: usize,
    state: RwLock<SharedState<T>>,
    retentions: Mutex<Retentions>,
}

// Cursors can outlive their Shared allocation; an allocation address is not a signal identity.
fn signal_identity() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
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

/// The producer for one current immutable value: holds one current
/// immutable value, a monotonic revision, and whether it has closed.
///
/// `Value` is a cheap `Clone`: clones share the same underlying producer, so
/// `set`/`replace`/`close` through any clone is visible to every other
/// clone and every attached view (see [`Value::clone`]'s example). The
/// producer stays open while any `Value` clone is alive; dropping the last
/// clone closes it the same as an explicit [`close()`](Value::close).
///
/// # Examples
///
/// ```
/// # #[tokio::main]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use fava_live::Value;
///
/// let account = Value::new("alice".to_owned());
/// let live = account.live();
/// let mut changes = live.changes();
///
/// account.set("bob".to_owned())?;
/// changes.changed().await?;
/// assert_eq!(*live.snapshot(), "bob");
/// # Ok(())
/// # }
/// ```
pub struct Value<T> {
    producer: Arc<Producer<T>>,
}

/// A wake and retired value produced by [`Value::set_notify_later`].
///
/// The replacement is already installed. Dispatching only wakes attached
/// views and releases the retired value; it never writes a captured value.
/// Keeping a notification pending does not keep the producer or its wake
/// channel open — this holds its producer only weakly, so a pending one
/// never keeps an otherwise-unheld `Value` open. See [`notify`](Notification::notify)'s
/// example.
pub struct Notification<T> {
    producer: Weak<Producer<T>>,
    immediate_sender: Option<watch::Sender<()>>,
    retired: Arc<T>,
}

impl<T> Notification<T> {
    /// Wakes attached views and releases the retired value. Calling this
    /// after the producer is already gone is harmless: it only releases
    /// the retired value, since there is nothing left to wake.
    ///
    /// No observation lock is held while a waker or retired-value destructor
    /// runs, so either may reenter observation.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_live::Value;
    ///
    /// let value = Value::new(0);
    /// let live = value.live();
    /// let notification = value.set_notify_later(1).unwrap(); // installed; notification still pending
    /// drop(value); // the only Value clone: this closes the producer despite the pending notification
    ///
    /// assert!(live.is_closed());
    /// assert_eq!(*live.snapshot(), 1); // the replaced value is still visible
    ///
    /// notification.notify(); // harmless now: only drops the retired value, wakes nobody
    /// ```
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
    /// Shares the same underlying producer: `set`/`replace`/`close` through
    /// either handle is visible through the other, and through every
    /// attached view.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_live::Value;
    ///
    /// let a = Value::new(0);
    /// let b = a.clone();
    /// b.set(1).unwrap();
    /// assert_eq!(*a.snapshot(), 1);
    /// ```
    fn clone(&self) -> Self {
        Self {
            producer: Arc::clone(&self.producer),
        }
    }
}

impl<T> Value<T> {
    /// Creates a producer with its initial current value. See [`Value`]'s
    /// own example, which constructs one and attaches a view to it.
    pub fn new(initial: T) -> Self {
        let (sender, receiver) = watch::channel(());
        Self {
            producer: Arc::new(Producer {
                shared: Arc::new(Shared {
                    identity: signal_identity(),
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

    /// Returns the current immutable snapshot without consuming a wake. See
    /// [`Value`]'s own example, which reads this through an attached
    /// [`Live`] view.
    pub fn snapshot(&self) -> Arc<T> {
        self.capture().value_arc()
    }

    /// Returns the revision of the current immutable value. See
    /// [`Value::capture`]'s example, which reads this paired with the value
    /// it belongs to.
    pub fn revision(&self) -> u64 {
        self.capture().revision()
    }

    /// Captures the value, revision, and closure fact from one coherent
    /// capture — the one call that can't disagree with itself: a plain
    /// `snapshot()` followed by `is_closed()` could observe a close in
    /// between the two reads, but this can't.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    /// use fava_live::Value;
    ///
    /// let counter = Value::new(0);
    /// let before = counter.capture();
    /// assert_eq!(*before.value(), 0);
    /// assert_eq!(before.revision(), 0);
    /// assert!(!before.is_closed());
    ///
    /// let retained = before.value_arc(); // clones the Arc<T> itself, not the data
    /// assert!(Arc::ptr_eq(&retained, &before.value_arc()));
    ///
    /// counter.set(1).unwrap();
    /// counter.close();
    ///
    /// let after = counter.capture();
    /// assert_eq!(*after.value(), 1);
    /// assert_eq!(after.revision(), 1);
    /// assert!(after.is_closed());
    /// assert_eq!(*retained, 0); // held separately: unaffected by the later set/close
    /// ```
    pub fn capture(&self) -> Capture<T> {
        self.producer.shared.capture()
    }

    /// Attaches a live view at the current capture with an independent cursor.
    /// See [`Value`]'s own example, which attaches one and waits for a
    /// change through it.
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

    /// Replaces the current value and wakes attached views immediately.
    /// Returns `Err(Closed)` once the producer has closed, without touching
    /// the current value.
    ///
    /// Several `set` calls that land before a reader gets around to reading
    /// again coalesce into one wake, and the intermediate values are
    /// genuinely gone, not merely un-notified: a reader that only reads
    /// after the coalesced wake sees the latest value and nothing in
    /// between. Notification callbacks and replaced or rejected payload
    /// destructors run after observation locks are released, so they may
    /// call observation methods.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// use fava_live::Value;
    ///
    /// let value = Value::new(0);
    /// let mut live = value.live();
    /// let retained = live.snapshot(); // held separately, to show it doesn't block the writes below
    ///
    /// value.set(1).unwrap();
    /// value.set(2).unwrap();
    /// value.set(3).unwrap(); // three writes; nobody has read again yet
    ///
    /// live.changed().await.unwrap(); // one wake for all three
    /// assert_eq!(*retained, 0); // the old snapshot, held separately, is unaffected
    /// assert_eq!(*live.snapshot(), 3); // the reader jumps straight to 3: 1 and 2 are never seen
    /// # }
    /// ```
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

    /// Installs a replacement without waking views or dropping either
    /// payload. The value is current for any direct `snapshot()`/`capture()`
    /// read immediately; only the wake (and the retired value's destructor)
    /// are deferred until the returned [`Notification::notify`] runs.
    ///
    /// The returned notification owns the wake and retired value so an outer
    /// owner can finish its serialized transition before dispatching them.
    /// If the producer is closed, the original input is returned unchanged
    /// as `Err(value)`, not `Closed` — there is no `Notification` to return
    /// for a write that never happened.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// use fava_live::Value;
    ///
    /// let value = Value::new(0);
    /// let live = value.live();
    /// let mut changes = live.changes(); // armed before the replace below
    ///
    /// let notification = value.set_notify_later(1).unwrap();
    /// assert_eq!(*value.snapshot(), 1); // already current for every direct reader...
    /// assert_eq!(*live.snapshot(), 1);
    ///
    /// // ...but nobody has woken yet.
    /// tokio::select! {
    ///     biased;
    ///     _ = changes.changed() => panic!("woke before notify() ran"),
    ///     () = std::future::ready(()) => {}
    /// }
    ///
    /// notification.notify(); // only now does the armed cursor wake
    /// changes.changed().await.unwrap();
    /// # }
    /// ```
    pub fn set_notify_later(&self, value: T) -> Result<Notification<T>, T> {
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

    /// Closes the producer. Repeated calls are harmless. Dropping the last
    /// `Value` clone has the same effect, even if this is never called
    /// explicitly. Every attached view keeps reading its last value
    /// forever; a wake already in flight when the close happened is still
    /// delivered once before a later wait reports [`Closed`].
    ///
    /// Readable closure and retained-registration release complete before a
    /// waiter can receive [`Closed`]. Registration destructors run without an
    /// observation lock held.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// use fava_live::{Closed, Value};
    ///
    /// let value = Value::new(0);
    /// let mut live = value.live();
    /// value.set(1).unwrap();
    /// drop(value); // the only Value clone; this closes the producer, same as value.close()
    ///
    /// assert!(live.is_closed());
    /// assert_eq!(live.changed().await, Ok(())); // the pre-close update is still delivered once
    /// assert_eq!(*live.snapshot(), 1);
    /// assert_eq!(live.changed().await, Err(Closed)); // no further wake can ever come now
    /// # }
    /// ```
    pub fn close(&self) {
        self.producer.close();
    }

    /// Reports whether this producer has closed. See [`Value::close`]'s
    /// example, which checks this after the producer closes.
    pub fn is_closed(&self) -> bool {
        self.producer.shared.is_closed()
    }
}

/// An independently attached view of one current immutable value.
///
/// A view either follows a [`Value`] (a *source* view, from [`Value::live`])
/// or is derived from other views ([`Live::map`], [`Live::zip`],
/// [`Live::all`], [`Live::derived`]). A derived view computes its value when
/// read and reuses it until an input changes. See [`Value::live`]'s
/// example, which attaches a source view.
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

/// One coherent capture of a live value: a value, its revision, and
/// whether the producer had closed, all read together so they can never
/// disagree with each other. See [`Value::capture`]'s example, which captures
/// one.
pub struct Capture<T> {
    current: Arc<T>,
    revision: u64,
    closed: bool,
}

impl<T> Capture<T> {
    /// Clones the captured immutable value handle — the same payload
    /// instance behind `snapshot()`, not the data, so holding onto it is
    /// cheap and keeps that exact value alive past the capture's own scope.
    /// See [`Value::capture`]'s example.
    pub fn value_arc(&self) -> Arc<T> {
        Arc::clone(&self.current)
    }

    /// Borrows the captured immutable value. See [`Value::capture`]'s
    /// example.
    pub fn value(&self) -> &T {
        &self.current
    }

    /// Returns the revision paired with the captured value. See
    /// [`Value::capture`]'s example.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Reports whether the producer was closed at this capture. See
    /// [`Value::capture`]'s example.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

impl<T> Shared<T> {
    fn capture(&self) -> Capture<T> {
        let state = self.state.read().expect("live value lock poisoned");
        Capture {
            current: Arc::clone(&state.current),
            revision: state.revision,
            closed: state.closed,
        }
    }
}

/// A type-erased, wake-only cursor for a live value, from [`Live::changes`].
///
/// Creating it starts no task and consumes no wake. A wake means only "this
/// may have changed, read again"; it carries no value. Taking one fresh
/// from a view always starts it caught up to the view's current value, so
/// it never wakes for changes made before it was taken. Cloning an
/// *existing* `Changes` you already hold (via the derived `Clone`) is
/// different: the clone inherits the exact same cursor position, including
/// any wake that landed but hasn't been consumed yet, so a clone taken
/// right after a change still observes that same pending wake once
/// awaited.
///
/// # Examples
///
/// ```
/// # #[tokio::main]
/// # async fn main() {
/// use fava_live::Value;
///
/// let value = Value::new(0);
/// let live = value.live();
/// let mut original = live.changes();
/// value.set(1).unwrap(); // a wake is now pending, not yet consumed by `original`
///
/// let mut cloned = original.clone(); // starts at the exact same (unconsumed) position
/// cloned.changed().await.unwrap(); // sees the same pending wake `original` has
/// original.changed().await.unwrap(); // and `original` still observes it too, independently
/// # }
/// ```
#[derive(Clone)]
pub struct Changes {
    receivers: BTreeMap<usize, watch::Receiver<()>>,
    fixed: BTreeSet<usize>,
    collected: BTreeMap<usize, Weak<derived::Collected>>,
    lifetimes: BTreeMap<usize, watch::Receiver<()>>,
}

type Wait<'a> = Pin<Box<dyn Future<Output = Result<(), Closed>> + Send + 'a>>;

impl Changes {
    fn watch(id: usize, receiver: watch::Receiver<()>) -> Self {
        Self {
            receivers: [(id, receiver)].into(),
            fixed: [id].into(),
            collected: BTreeMap::new(),
            lifetimes: BTreeMap::new(),
        }
    }

    pub(crate) fn from_dependencies(dependencies: &derived::Dependencies) -> Self {
        let mut changes = Self {
            receivers: BTreeMap::new(),
            fixed: dependencies.sources.keys().copied().collect(),
            collected: dependencies
                .collected
                .iter()
                .map(|(id, collected)| (*id, Arc::downgrade(collected)))
                .collect(),
            lifetimes: BTreeMap::new(),
        };
        for (id, source) in &dependencies.sources {
            changes.receivers.insert(*id, Self::fresh(&source.receiver));
        }
        changes.refresh();
        changes
    }

    fn fresh(receiver: &watch::Receiver<()>) -> watch::Receiver<()> {
        let mut receiver = receiver.clone();
        receiver.borrow_and_update();
        receiver
    }

    /// Retarget a collected graph, retaining the cursor position of every surviving source.
    fn refresh(&mut self) {
        fn visit(
            dependencies: &derived::Dependencies,
            previous: &BTreeMap<usize, watch::Receiver<()>>,
            next: &mut BTreeMap<usize, watch::Receiver<()>>,
            visited: &mut BTreeSet<usize>,
            lifetimes: &mut BTreeMap<usize, watch::Receiver<()>>,
        ) {
            for (id, source) in &dependencies.sources {
                next.entry(*id).or_insert_with(|| {
                    previous
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| Changes::fresh(&source.receiver))
                });
            }
            for (id, collected) in &dependencies.collected {
                if visited.insert(*id) {
                    lifetimes.insert(*id, collected.lifetime.subscribe());
                    // Arm topology inputs before reading their selected children.
                    visit(&collected.outer, previous, next, visited, lifetimes);
                    visit(&(collected.inners)(), previous, next, visited, lifetimes);
                }
            }
        }
        let mut next = self
            .receivers
            .iter()
            .filter(|(id, _)| self.fixed.contains(id))
            .map(|(id, receiver)| (*id, receiver.clone()))
            .collect();
        let mut visited = BTreeSet::new();
        let mut lifetimes = BTreeMap::new();
        for (id, collected) in &self.collected {
            if let Some(collected) = collected.upgrade()
                && visited.insert(*id)
            {
                lifetimes.insert(*id, collected.lifetime.subscribe());
                visit(
                    &collected.outer,
                    &self.receivers,
                    &mut next,
                    &mut visited,
                    &mut lifetimes,
                );
                visit(
                    &(collected.inners)(),
                    &self.receivers,
                    &mut next,
                    &mut visited,
                    &mut lifetimes,
                );
            }
        }
        self.receivers = next;
        self.lifetimes = lifetimes;
    }

    /// Awaits this cursor's next wake. See [`Value`]'s own example, which
    /// awaits this after a `set`, and [`Changes`]'s own example, which
    /// awaits it on both an original cursor and a clone of it.
    pub async fn changed(&mut self) -> Result<(), Closed> {
        loop {
            let actual = self.receivers.len();
            let mut waits: Vec<Wait<'_>> = self
                .receivers
                .values_mut()
                .map(|receiver| {
                    Box::pin(async move { receiver.changed().await.map_err(|_| Closed) })
                        as Wait<'_>
                })
                .collect();
            waits.extend(self.lifetimes.values_mut().map(|receiver| {
                Box::pin(async move {
                    let _ = receiver.changed().await;
                    Ok(())
                }) as Wait<'_>
            }));
            let woke = first(waits, actual).await;
            let Some(woke) = woke else {
                return Err(Closed);
            };
            self.refresh();
            if woke < actual {
                return Ok(());
            }
            // A descriptor disappearing retargets this wait. It is not a value change.
        }
    }

    /// Whether all inputs are closed and can generate no new wakes,
    /// following the same all-inputs rule as [`Live::is_closed`].
    ///
    /// [`changed`](Self::changed) may still deliver pending wakes before
    /// returning [`Closed`].
    pub fn is_closed(&self) -> bool {
        if self
            .collected
            .values()
            .all(|collected| collected.strong_count() == 0)
        {
            return self
                .fixed
                .iter()
                .all(|id| self.receivers[id].has_changed().is_err());
        }
        self.receivers
            .values()
            .all(|receiver| receiver.has_changed().is_err())
    }
}

/// Resolves with the index of the first wait that wakes, or `None` once every
/// wait has closed.
async fn first(mut waits: Vec<Wait<'_>>, actual: usize) -> Option<usize> {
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
                Poll::Pending => open |= index < actual,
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
    /// Gets its own independent wake cursor starting at the clone's current
    /// value, not the original's history: reading `changed()` on one clone
    /// never consumes a wake another clone would otherwise have seen.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// use fava_live::Value;
    ///
    /// let value = Value::new(0);
    /// let mut first = value.live();
    /// let mut second = value.live();
    /// value.set(1).unwrap();
    ///
    /// first.changed().await.unwrap();
    /// let mut clone = first.clone(); // starts caught up to `first`'s current value
    /// assert_eq!(second.changed().await, Ok(())); // `second` still sees its own, independent wake
    /// assert_eq!(second.snapshot().as_ref(), &1);
    ///
    /// value.set(2).unwrap();
    /// first.changed().await.unwrap();
    /// clone.changed().await.unwrap();
    /// assert_eq!(first.snapshot().as_ref(), &2);
    /// assert_eq!(clone.snapshot().as_ref(), &2);
    /// # }
    /// ```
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
    /// Returns true when both handles are the same view (same producer or
    /// same derivation node); false says nothing about whether the values
    /// they currently hold are equal.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_live::Value;
    ///
    /// let value = Value::new(7_u64);
    /// let first = value.live();
    /// let second = value.live(); // a second view attached to the same Value
    ///
    /// assert!(first.ptr_eq(&first.clone())); // a clone is the same view
    /// assert!(first.ptr_eq(&second)); // both attach to the same producer, so they're the same view
    ///
    /// let other = Value::new(7_u64).live(); // a different producer, same current value
    /// assert!(!first.ptr_eq(&other)); // ptr_eq says they're different, despite the equal value
    ///
    /// let mapped_a = first.map(|value| value + 1);
    /// let mapped_b = first.map(|value| value + 1); // a second, independent derivation
    /// assert!(!mapped_a.ptr_eq(&mapped_b)); // each `map` call builds its own derivation node
    /// assert!(mapped_a.ptr_eq(&mapped_a.clone()));
    /// ```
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

    /// Returns the current immutable snapshot without consuming a wake. See
    /// [`Value`]'s own example, which reads this through an attached view.
    pub fn snapshot(&self) -> Arc<T> {
        self.capture().value_arc()
    }

    /// Returns the revision of the current immutable value. For a derived
    /// view this is a separate counter of how many times *it* has actually
    /// recomputed — not a copy or sum of its inputs' revisions; a wake
    /// alone never advances it, only a later read that finds an input
    /// changed does, and that always advances it by exactly one, even if
    /// the freshly computed value happens to equal the one before it.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    /// use std::sync::atomic::{AtomicUsize, Ordering};
    /// use fava_live::Value;
    ///
    /// let source = Value::new(1);
    /// let runs = Arc::new(AtomicUsize::new(0));
    /// let counted = Arc::clone(&runs);
    /// let doubled = source.live().map(move |value| {
    ///     counted.fetch_add(1, Ordering::SeqCst);
    ///     value * 2
    /// });
    ///
    /// source.set(2).unwrap();
    /// source.set(3).unwrap();
    /// source.set(4).unwrap(); // three writes, nobody has read `doubled` yet
    /// assert_eq!(runs.load(Ordering::SeqCst), 0); // so compute() never ran
    ///
    /// assert_eq!(*doubled.snapshot(), 8);
    /// assert_eq!(*doubled.snapshot(), 8); // memoized: still revision-current
    /// assert_eq!(runs.load(Ordering::SeqCst), 1);
    /// let first_revision = doubled.revision(); // its own recompute counter: this is its first recompute
    ///
    /// source.set(5).unwrap();
    /// assert_eq!(*doubled.snapshot(), 10); // a real recompute now
    /// assert_eq!(runs.load(Ordering::SeqCst), 2);
    /// assert_eq!(doubled.revision(), first_revision + 1); // advanced by exactly one actual recompute
    /// ```
    pub fn revision(&self) -> u64 {
        self.capture().revision()
    }

    /// Captures the value, revision, and closure fact from one coherent
    /// capture. For a derived view this computes the value if an input
    /// changed since it was last computed. See [`Value::capture`]'s example,
    /// which captures one from a source view.
    pub fn capture(&self) -> Capture<T> {
        match &self.view {
            View::Source { shared, .. } => shared.capture(),
            View::Derived { node, .. } => node.read().0,
        }
    }

    /// Creates a type-erased wake-only cursor without reading the value.
    /// See [`Value`]'s own example, which creates one and awaits a change
    /// through it, and [`Changes`]'s own example, which contrasts a fresh
    /// cursor with a clone of one already held.
    pub fn changes(&self) -> Changes {
        match &self.view {
            View::Source {
                shared, receiver, ..
            } => {
                let mut receiver = receiver.clone();
                receiver.borrow_and_update();
                Changes::watch(shared.identity, receiver)
            }
            View::Derived { node, .. } => node.changes(),
        }
    }

    /// Awaits the next wake for this view's independent cursor. See
    /// [`Value::close`]'s example, which awaits this both before and after
    /// the producer closes.
    pub async fn changed(&mut self) -> Result<(), Closed> {
        match &mut self.view {
            View::Source { receiver, .. } => receiver.changed().await.map_err(|_| Closed),
            View::Derived { changes, .. } => changes.changed().await,
        }
    }

    /// Reports producer closure as a readable current fact. A derived view
    /// is closed once all of its inputs are; a `derived` built with no
    /// inputs starts out already closed. See [`Value::close`]'s example,
    /// which checks this after the producer closes, and
    /// [`Live::derived`]'s example, which checks it on a no-input
    /// derivation.
    pub fn is_closed(&self) -> bool {
        match &self.view {
            View::Source { shared, .. } => shared.is_closed(),
            View::Derived { node, .. } => node.is_closed(),
        }
    }

    /// Retains an existing work registration until this view is dropped or
    /// the producer closes. Handle implementations use this to attach
    /// views without opening another operation. A registration attached
    /// after closure is destroyed without an observation lock held.
    ///
    /// The release trigger depends on which kind of view this is called
    /// on: on a *source* view, the registration releases at whichever
    /// comes first — the last clone of that view being dropped, or the
    /// underlying producer closing, even while clones of the view are
    /// still alive (attaching to an already-closed producer drops the
    /// registration immediately, before the call even returns). On a
    /// *derived* view, there is no producer to close early, so the
    /// registration releases only once the last clone of that view is
    /// dropped.
    ///
    /// # Examples
    ///
    /// A source view's registration can release before its clones do:
    ///
    /// ```
    /// use std::sync::Arc;
    /// use std::sync::atomic::{AtomicBool, Ordering};
    /// use fava_live::Value;
    ///
    /// struct DropFlag(Arc<AtomicBool>);
    /// impl Drop for DropFlag {
    ///     fn drop(&mut self) {
    ///         self.0.store(true, Ordering::SeqCst);
    ///     }
    /// }
    ///
    /// // Retained while open; released by close() even though both clones below are still alive.
    /// let dropped = Arc::new(AtomicBool::new(false));
    /// let value = Value::new(0);
    /// let first = value.live().keep_alive(Arc::new(DropFlag(Arc::clone(&dropped))));
    /// let second = first.clone(); // shares the same retained registration as `first`
    ///
    /// value.set(1).unwrap();
    /// value.close();
    /// assert!(dropped.load(Ordering::SeqCst)); // released by close, not by a clone drop
    /// assert_eq!(*first.snapshot(), 1); // the view itself still reads its last value
    /// assert_eq!(*second.snapshot(), 1);
    ///
    /// // Attaching to an already-closed producer drops the registration immediately.
    /// let dropped_immediately = Arc::new(AtomicBool::new(false));
    /// value.live().keep_alive(Arc::new(DropFlag(Arc::clone(&dropped_immediately))));
    /// assert!(dropped_immediately.load(Ordering::SeqCst));
    /// ```
    ///
    /// A derived view's inputs, and whatever they retain, stay alive while
    /// it is held — the same reason a `Live<BTreeSet<PublicKey>>` derived
    /// from a follow-list subscription keeps that subscription's
    /// underlying work alive while anyone still holds the derived value:
    ///
    /// ```
    /// use std::sync::Arc;
    /// use std::sync::atomic::{AtomicBool, Ordering};
    /// use fava_live::Value;
    ///
    /// struct DropFlag(Arc<AtomicBool>);
    /// impl Drop for DropFlag {
    ///     fn drop(&mut self) {
    ///         self.0.store(true, Ordering::SeqCst);
    ///     }
    /// }
    ///
    /// let dropped = Arc::new(AtomicBool::new(false));
    /// let source = Value::new(0);
    /// let held = Arc::new(DropFlag(Arc::clone(&dropped)));
    /// let input = source.live().map(|value| *value).keep_alive(Arc::clone(&held));
    /// drop(held);
    ///
    /// let derived = input.map(|value| value + 1); // holds `input`, which retains the registration
    /// drop(input);
    /// assert!(!dropped.load(Ordering::SeqCst)); // still retained through `derived`
    ///
    /// drop(derived);
    /// assert!(dropped.load(Ordering::SeqCst)); // released once nothing holds it anymore
    /// ```
    #[doc(hidden)]
    pub fn keep_alive<R>(mut self, held: Arc<R>) -> Self
    where
        R: Send + Sync + 'static,
    {
        let held: Arc<Retained> = held;
        match &mut self.view {
            View::Source {
                shared, retention, ..
            } => *retention = Some(shared.retain(held)),
            View::Derived { retention, .. } => *retention = Some(held),
        }
        self
    }

    /// A cached flat description of the sources that can change this view.
    pub(crate) fn dependencies(&self) -> derived::Dependencies
    where
        T: Send + Sync + 'static,
    {
        match &self.view {
            View::Source {
                shared, receiver, ..
            } => {
                let id = shared.identity;
                let shared = Arc::clone(shared);
                derived::Dependencies {
                    sources: [(
                        id,
                        Arc::new(derived::Source {
                            receiver: receiver.clone(),
                            state: Box::new(move || {
                                let state = shared.state.read().expect("live value lock poisoned");
                                (state.revision, state.closed)
                            }),
                        }),
                    )]
                    .into(),
                    collected: BTreeMap::new(),
                }
            }
            View::Derived { node, .. } => node.dependencies().clone(),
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

        let notification = match value.set_notify_later(CallbackPayload::inert(1)) {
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

        let rejected = match value.set_notify_later(NonClone(2)) {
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
        let notification = value.set_notify_later(1).unwrap();

        drop(value);

        assert!(live.is_closed());
        assert_eq!(live.snapshot().as_ref(), &1);
        notification.notify();
    }

    #[test]
    fn delayed_notifications_never_reinstall_an_older_level() {
        let value = Value::new(0);
        let older = value.set_notify_later(1).unwrap();
        let newer = value.set_notify_later(2).unwrap();

        newer.notify();
        older.notify();

        let level = value.capture();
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
                let level = live.capture();
                assert_eq!(*level.value(), level.revision());
            }
        })
        .await
        .unwrap();
        thread.join().unwrap();
        let level = live.capture();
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
        let first = value.live().keep_alive(registration);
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
        let mut live = value.live().keep_alive(registration);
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
        let attach = thread::spawn(move || live.keep_alive(registration));

        observed_drop
            .recv_timeout(Duration::from_secs(1))
            .expect("closed registration destructor did not finish outside observation locks");
        let retained = attach.join().expect("retention thread panicked");
        assert!(retained.is_closed());
    }
}
