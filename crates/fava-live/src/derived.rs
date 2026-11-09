//! Views derived from other views, computed when read.
//!
//! A derived view remembers its value together with the revision of every
//! source value it was computed from. A read recomputes only when one of those
//! revisions moved, and checks after computing that none moved during the
//! computation, so the value it returns matches all its sources at one
//! instant: two derived views that share a source never disagree inside one
//! read.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use crate::{Capture, Changes, Live, Value, View};

/// Source identities with the revision each had when a value was computed.
pub(crate) type Stamp = Vec<(usize, u64)>;

pub(crate) trait Node<T>: Send + Sync {
    fn read(&self) -> (Capture<T>, Stamp);
    fn dependencies(&self) -> &Dependencies;
    fn changes(&self) -> Changes;
    fn is_closed(&self) -> bool;
}

trait Erased: Send + Sync {
    fn dependencies(&self) -> Dependencies;
}

impl<T: Send + Sync + 'static> Erased for Live<T> {
    fn dependencies(&self) -> Dependencies {
        Live::dependencies(self)
    }
}

/// A type-erased input of a view built with [`Live::derived`]. Holding it
/// keeps the input view, and whatever it holds, alive for as long as the
/// derived view exists. See [`Live::derived`]'s example, which builds two
/// from `&Live<T>` references.
#[derive(Clone)]
pub struct Input(Arc<dyn Erased>);

/// A dependency describes observation only; original Inputs separately retain their owners.
pub(crate) struct Source {
    pub(crate) receiver: watch::Receiver<()>,
    pub(crate) state: Box<dyn Fn() -> (u64, bool) + Send + Sync>,
}

pub(crate) struct Collected {
    pub(crate) outer: Dependencies,
    pub(crate) inners: Arc<dyn Fn() -> Dependencies + Send + Sync>,
    pub(crate) lifetime: watch::Sender<()>,
}

/// Static composition shares these flat descriptions instead of expanding paths through a DAG.
#[derive(Clone, Default)]
pub(crate) struct Dependencies {
    pub(crate) sources: BTreeMap<usize, Arc<Source>>,
    pub(crate) collected: BTreeMap<usize, Arc<Collected>>,
}

impl Dependencies {
    fn of(inputs: &[Input]) -> Self {
        Self::merge(inputs.iter().map(|input| input.0.dependencies()))
    }

    fn merge(inputs: impl IntoIterator<Item = Dependencies>) -> Self {
        let mut dependencies = Self::default();
        for next in inputs {
            dependencies.sources.extend(next.sources);
            dependencies.collected.extend(next.collected);
        }
        dependencies
    }

    fn collected(outer: Dependencies, inners: Arc<dyn Fn() -> Dependencies + Send + Sync>) -> Self {
        let (lifetime, _) = watch::channel(());
        let collected = Arc::new(Collected {
            outer,
            inners,
            lifetime,
        });
        Self {
            sources: BTreeMap::new(),
            collected: [(crate::signal_identity(), collected)].into(),
        }
    }

    fn visit_sources(
        &self,
        visited: &mut BTreeSet<usize>,
        sources: &mut BTreeMap<usize, Arc<Source>>,
    ) {
        sources.extend(
            self.sources
                .iter()
                .map(|(id, source)| (*id, source.clone())),
        );
        for (id, collected) in &self.collected {
            if visited.insert(*id) {
                collected.outer.visit_sources(visited, sources);
                (collected.inners)().visit_sources(visited, sources);
            }
        }
    }

    fn current_sources(&self) -> BTreeMap<usize, Arc<Source>> {
        let mut sources = BTreeMap::new();
        self.visit_sources(&mut BTreeSet::new(), &mut sources);
        sources
    }

    pub(crate) fn stamp(&self) -> Stamp {
        self.current_sources()
            .iter()
            .map(|(id, source)| (*id, (source.state)().0))
            .collect()
    }

    pub(crate) fn changes(&self) -> Changes {
        Changes::from_dependencies(self)
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.current_sources()
            .values()
            .all(|source| (source.state)().1)
    }
}

impl<T: Send + Sync + 'static> From<&Live<T>> for Input {
    /// Wraps a clone of `live` as a declared input, without consuming the
    /// caller's own handle. See [`Live::derived`]'s example.
    fn from(live: &Live<T>) -> Self {
        Self(Arc::new(live.clone()))
    }
}

impl<T: Send + Sync + 'static> From<Live<T>> for Input {
    /// Wraps `live` as a declared input, consuming it instead of cloning —
    /// useful when the caller has no other use for its own handle.
    fn from(live: Live<T>) -> Self {
        Self(Arc::new(live))
    }
}

struct Memo<T> {
    value: Arc<T>,
    stamp: Stamp,
    revision: u64,
}

struct Derivation<T> {
    dependencies: Dependencies,
    // Flattening observation must not release an intermediate view's keep_alive registration.
    _inputs: Arc<[Input]>,
    compute: Box<dyn Fn() -> T + Send + Sync>,
    memo: Mutex<Option<Memo<T>>>,
}

impl<T: Send + Sync> Node<T> for Derivation<T> {
    fn read(&self) -> (Capture<T>, Stamp) {
        loop {
            let before = self.dependencies.stamp();
            if let Some(memo) = self
                .memo
                .lock()
                .expect("derived memo poisoned")
                .as_ref()
                .filter(|memo| memo.stamp == before)
            {
                return (self.capture(memo), before);
            }
            // Computed outside the memo lock: the function may read other
            // views or owners.
            let value = Arc::new((self.compute)());
            let after = self.dependencies.stamp();
            if after != before {
                continue;
            }
            let retired;
            let capture = {
                let mut memo = self.memo.lock().expect("derived memo poisoned");
                if let Some(held) = memo.as_ref().filter(|memo| memo.stamp == after) {
                    // Another reader stored the same inputs first.
                    retired = Some(value);
                    self.capture(held)
                } else {
                    let revision = memo.as_ref().map_or(0, |memo| memo.revision + 1);
                    let stored = Memo {
                        value,
                        stamp: after.clone(),
                        revision,
                    };
                    let capture = self.capture(&stored);
                    retired = memo.replace(stored).map(|memo| memo.value);
                    capture
                }
            };
            drop(retired);
            return (capture, after);
        }
    }

    fn changes(&self) -> Changes {
        self.dependencies.changes()
    }

    fn is_closed(&self) -> bool {
        self.dependencies.is_closed()
    }

    fn dependencies(&self) -> &Dependencies {
        &self.dependencies
    }
}

impl<T> Derivation<T> {
    fn capture(&self, memo: &Memo<T>) -> Capture<T> {
        Capture {
            current: Arc::clone(&memo.value),
            revision: memo.revision,
            closed: self.dependencies.is_closed(),
        }
    }
}

impl<T: Send + Sync + 'static> Live<T> {
    fn from_derivation(derivation: Derivation<T>) -> Self {
        let node: Arc<dyn Node<T>> = Arc::new(derivation);
        Self {
            view: View::Derived {
                changes: node.changes(),
                node,
                retention: None,
            },
        }
    }

    /// A view of a value that never changes. It reads as already closed:
    /// there is nothing more it could ever wake for. Use it to pass a
    /// plain value where a live one is expected, such as a fixed relay
    /// set.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_live::Live;
    ///
    /// let relays: Live<Vec<String>> = vec!["wss://relay.example".to_owned()].into();
    ///
    /// assert_eq!(*relays.snapshot(), vec!["wss://relay.example".to_owned()]);
    /// assert!(relays.is_closed());
    /// ```
    pub fn fixed(value: T) -> Self {
        let value = Value::new(value);
        let live = value.live();
        value.close();
        live
    }

    /// A view computed by `compute` from `inputs`, which `compute` must
    /// read exclusively — reading anything else can let its result go
    /// stale without a wake. `map`/`zip`/`all` are all built on this; call
    /// it directly for a view with more than two declared inputs, or a
    /// custom combination. The value is computed when read and reused
    /// until an input changes; the view wakes whenever an input wakes. A
    /// derivation with no inputs at all is closed from the start — nothing
    /// could ever wake it.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_live::{Input, Live, Value};
    ///
    /// let left = Value::new(2);
    /// let right = Value::new(3);
    /// let (left_live, right_live) = (left.live(), right.live());
    /// let sum = Live::derived([Input::from(&left_live), Input::from(&right_live)], {
    ///     let (left_live, right_live) = (left_live.clone(), right_live.clone());
    ///     move || *left_live.snapshot() + *right_live.snapshot()
    /// });
    ///
    /// assert_eq!(*sum.snapshot(), 5);
    /// left.set(10).unwrap();
    /// assert_eq!(*sum.snapshot(), 13); // recomputed because a declared input's revision moved
    ///
    /// let closed: Live<i32> = Live::derived([], || 0);
    /// assert!(closed.is_closed()); // no declared inputs: closed from the start
    /// ```
    pub fn derived(
        inputs: impl IntoIterator<Item = Input>,
        compute: impl Fn() -> T + Send + Sync + 'static,
    ) -> Self {
        let inputs: Arc<[Input]> = inputs.into_iter().collect();
        Self::from_derivation(Derivation {
            dependencies: Dependencies::of(&inputs),
            _inputs: inputs,
            compute: Box::new(compute),
            memo: Mutex::new(None),
        })
    }

    /// A view of `f` applied to this view's value, recomputed lazily on
    /// read the same way [`Live::derived`] is.
    ///
    /// # Examples
    ///
    /// `visible` below reads `follows` and `mutes`, both derived from the
    /// same `account`. A derived read never mixes two different values of
    /// a shared input, so switching accounts mid-flight never produces
    /// Bob's follows minus Alice's mutes.
    ///
    /// ```
    /// use std::collections::BTreeSet;
    /// use fava_live::Value;
    ///
    /// fn follows_of(account: &str) -> BTreeSet<String> {
    ///     BTreeSet::from([format!("{account}-friend"), "carol".to_owned()])
    /// }
    /// fn mutes_of(_account: &str) -> BTreeSet<String> {
    ///     BTreeSet::from(["carol".to_owned()])
    /// }
    ///
    /// let account = Value::new("alice".to_owned());
    /// let follows = account.live().map(|account| follows_of(account));
    /// let mutes = account.live().map(|account| mutes_of(account));
    /// let visible = follows.zip(&mutes).map(|(follows, mutes)| {
    ///     follows.difference(mutes).cloned().collect::<BTreeSet<_>>()
    /// });
    ///
    /// assert_eq!(*visible.snapshot(), BTreeSet::from(["alice-friend".to_owned()]));
    ///
    /// account.set("bob".to_owned()).unwrap();
    /// assert_eq!(*visible.snapshot(), BTreeSet::from(["bob-friend".to_owned()]));
    /// ```
    pub fn map<U: Send + Sync + 'static>(
        &self,
        f: impl Fn(&T) -> U + Send + Sync + 'static,
    ) -> Live<U> {
        let input = self.clone();
        Live::derived([Input::from(self)], move || f(&input.snapshot()))
    }

    /// A view of this view's value paired with `other`'s, as
    /// `(Arc<T>, Arc<U>)`. See [`Live::map`]'s example, which builds
    /// `follows.zip(&mutes)` and reads it consistently across an account
    /// switch.
    pub fn zip<U: Send + Sync + 'static>(&self, other: &Live<U>) -> Live<(Arc<T>, Arc<U>)> {
        let (left, right) = (self.clone(), other.clone());
        Live::derived([Input::from(self), Input::from(other)], move || {
            (left.snapshot(), right.snapshot())
        })
    }
}

impl<T: Send + Sync + 'static> From<T> for Live<T> {
    /// Same as [`Live::fixed`]; see its example.
    fn from(value: T) -> Self {
        Self::fixed(value)
    }
}

impl<T: Send + Sync + 'static> Live<Vec<Live<T>>> {
    /// A view of the current value of each view in this view's list. It
    /// wakes when the list changes and when any view currently in the
    /// list wakes.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[tokio::main]
    /// # async fn main() {
    /// use fava_live::Value;
    ///
    /// let alice = Value::new(1);
    /// let carol = Value::new(10);
    /// let list = Value::new(vec![alice.live()]);
    /// let collected = list.live().all();
    /// let mut changes = collected.changes();
    ///
    /// assert_eq!(collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(), [1]);
    ///
    /// list.set(vec![alice.live(), carol.live()]).unwrap(); // carol joins the list
    /// changes.changed().await.unwrap();
    /// assert_eq!(collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(), [1, 10]);
    ///
    /// carol.set(11).unwrap(); // a value already in the list changes
    /// changes.changed().await.unwrap();
    /// assert_eq!(collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(), [1, 11]);
    /// # }
    /// ```
    pub fn all(&self) -> Live<Vec<Arc<T>>> {
        let compute = self.clone();
        let outer = self.clone();
        Live::from_derivation(Derivation {
            dependencies: Dependencies::collected(
                self.dependencies(),
                Arc::new(move || {
                    Dependencies::merge(outer.snapshot().iter().map(Live::dependencies))
                }),
            ),
            _inputs: vec![Input::from(self)].into(),
            compute: Box::new(move || compute.snapshot().iter().map(Live::snapshot).collect()),
            memo: Mutex::new(None),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    use crate::{Closed, Live, Value};

    struct CountedDependencies(super::Dependencies);

    impl super::Erased for CountedDependencies {
        fn dependencies(&self) -> super::Dependencies {
            self.0.clone()
        }
    }

    fn counted(source: &Live<u64>, reads: &Arc<AtomicUsize>) -> Live<u64> {
        let mut dependencies = source.dependencies();
        for entry in dependencies.sources.values_mut() {
            let original = entry.clone();
            let reads = reads.clone();
            *entry = Arc::new(super::Source {
                receiver: original.receiver.clone(),
                state: Box::new(move || {
                    reads.fetch_add(1, Ordering::Relaxed);
                    (original.state)()
                }),
            });
        }
        let source = source.clone();
        Live::derived(
            [super::Input(Arc::new(CountedDependencies(dependencies)))],
            move || *source.snapshot(),
        )
    }

    #[test]
    fn shared_diamonds_observe_one_source_instead_of_expanding_every_path() {
        use std::future::Future;
        use std::task::{Context, Poll, Waker};
        let producer = Value::new(1_u64);
        let reads = Arc::new(AtomicUsize::new(0));
        let mut result = counted(&producer.live(), &reads);
        for _ in 0..40 {
            result = result.zip(&result).map(|(left, right)| **left + **right);
        }
        assert_eq!(result.dependencies().sources.len(), 1);
        reads.store(0, Ordering::Relaxed);
        assert_eq!(result.dependencies().stamp().len(), 1);
        assert_eq!(
            reads.load(Ordering::Relaxed),
            1,
            "one revision read per unique source"
        );
        assert_eq!(*result.snapshot(), 1 << 40);
        reads.store(0, Ordering::Relaxed);
        assert_eq!(*result.snapshot(), 1 << 40);
        assert!(
            reads.load(Ordering::Relaxed) <= 4,
            "unchanged snapshot must not walk intermediate nodes"
        );
        reads.store(0, Ordering::Relaxed);
        let mut changes = result.changes();
        assert_eq!(changes.receivers.len(), 1);
        let mut wait = Box::pin(changes.changed());
        assert!(matches!(
            wait.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        ));
        drop(wait);
        assert_eq!(
            reads.load(Ordering::Relaxed),
            0,
            "wake observation does not read values"
        );
        producer.set(2).unwrap();
        assert_eq!(*result.snapshot(), 2 << 40);
    }

    #[tokio::test]
    async fn collected_shared_diamonds_deduplicate_dynamic_paths_and_retarget_cursors() {
        let producer = Value::new(1_u64);
        let reads = Arc::new(AtomicUsize::new(0));
        let mut result = counted(&producer.live(), &reads);
        let mut lists = Vec::new();
        for _ in 0..20 {
            let list = Value::new(vec![result.clone(), result.clone()]);
            result = list.live().all().map(|values| *values[0] + *values[1]);
            lists.push(list);
        }
        reads.store(0, Ordering::Relaxed);
        assert_eq!(result.dependencies().stamp().len(), 21);
        assert_eq!(
            reads.load(Ordering::Relaxed),
            1,
            "shared dynamic paths visit their source once"
        );
        let changes = result.changes();
        assert_eq!(changes.receivers.len(), 21);
        assert_eq!(*result.snapshot(), 1 << 20);
        producer.set(2).unwrap();
        assert_eq!(*result.snapshot(), 2 << 20);

        let alice = Value::new(1);
        let bob = Value::new(2);
        let alice_id = *alice.live().dependencies().sources.keys().next().unwrap();
        let bob_id = *bob.live().dependencies().sources.keys().next().unwrap();
        let selected = Value::new(vec![alice.live(), alice.live()]);
        let all = selected.live().all();
        let mixed = all.zip(&alice.live());
        let mut mixed_changes = mixed.changes();
        let mut all_changes = all.changes();
        assert_eq!(
            mixed_changes.receivers.len(),
            2,
            "outer list and Alice, despite repeated paths"
        );
        alice.set(3).unwrap();
        selected.set(vec![alice.live(), bob.live()]).unwrap();
        mixed_changes.refresh();
        assert!(
            mixed_changes.receivers[&alice_id].has_changed().unwrap(),
            "retargeting preserves retained pending wakes"
        );
        assert_eq!(mixed_changes.receivers.len(), 3);
        let cloned = mixed_changes.clone();
        assert!(cloned.receivers[&alice_id].has_changed().unwrap());
        let fresh = mixed.changes();
        assert!(!fresh.receivers[&alice_id].has_changed().unwrap());
        selected.set(vec![bob.live()]).unwrap();
        tokio::time::timeout(Duration::from_secs(1), all_changes.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(!all_changes.receivers.contains_key(&alice_id));
        assert!(all_changes.receivers.contains_key(&bob_id));
        bob.set(4).unwrap();
        tokio::time::timeout(Duration::from_secs(1), all_changes.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            all.snapshot()
                .iter()
                .map(|value| **value)
                .collect::<Vec<_>>(),
            vec![4]
        );
        selected.set(Vec::new()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), all_changes.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(all_changes.receivers.len(), 1);
        selected.close();
        assert!(all.is_closed());
        assert!(all_changes.is_closed());
        assert_eq!(all_changes.changed().await, Err(Closed));
    }

    #[test]
    fn flattened_descriptions_retain_inputs_but_change_cursors_do_not_retain_owners() {
        struct Owner(Arc<AtomicBool>);
        impl Drop for Owner {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let producer = Value::new(1);
        let intermediate = producer
            .live()
            .map(|value| value + 1)
            .keep_alive(Arc::new(Owner(dropped.clone())));
        let result = Live::derived([super::Input::from(&intermediate)], || 7);
        let changes = result.changes();
        drop(intermediate);
        assert!(!dropped.load(Ordering::Relaxed));
        drop(result);
        assert!(dropped.load(Ordering::Relaxed));
        assert!(
            !changes.is_closed(),
            "producer remains open, without keeping its observer's owner"
        );
    }

    #[test]
    fn signal_identity_outlives_released_producer_allocations() {
        let cursors = (0..256)
            .map(|_| Value::new(0).live().changes())
            .collect::<Vec<_>>();
        let identities = cursors
            .iter()
            .flat_map(|cursor| cursor.fixed.iter().copied())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            identities.len(),
            256,
            "live cursors must distinguish all old channels after their Shared allocations are freed"
        );
        assert!(cursors.iter().all(crate::Changes::is_closed));
    }

    #[tokio::test]
    async fn collected_change_cursors_release_view_owners_and_wake_on_descriptor_drop() {
        struct Owner(Arc<AtomicBool>);
        impl Drop for Owner {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let outer_producer = Value::new(vec![Value::new(1).live()]);
        let outer = outer_producer
            .live()
            .keep_alive(Arc::new(Owner(dropped.clone())));
        let all = outer.all();
        let mut changes = all.changes();
        drop(outer);
        assert!(!dropped.load(Ordering::Relaxed));
        drop(all);
        assert!(
            dropped.load(Ordering::Relaxed),
            "wake-only cursor must not retain the outer Live owner"
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), changes.changed())
                .await
                .unwrap(),
            Err(Closed)
        );
        assert!(
            !outer_producer.live().is_closed(),
            "unrelated original producer still exists"
        );

        let fixed = Value::new(5);
        let outer = Value::new(vec![fixed.live()]);
        let gathered = outer.live().all();
        let mixed = gathered.zip(&fixed.live());
        let mut changes = mixed.changes();
        drop(mixed);
        drop(gathered);
        use std::future::Future;
        use std::task::{Context, Poll, Waker};
        let mut wait = Box::pin(changes.changed());
        assert!(
            matches!(
                wait.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Pending
            ),
            "private branch cleanup must remain quiet while fixed source is unchanged"
        );
        drop(wait);
        assert_eq!(
            changes.receivers.len(),
            1,
            "fixed path survives a vanished collected path to the same source"
        );
        fixed.set(6).unwrap();
        tokio::time::timeout(Duration::from_secs(1), changes.changed())
            .await
            .unwrap()
            .unwrap();
        fixed.close();
        assert_eq!(changes.changed().await, Err(Closed));
    }

    #[test]
    fn an_unread_value_does_no_work_and_reads_once_per_change() {
        let source = Value::new(1);
        let runs = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&runs);
        let doubled = source.live().map(move |value| {
            counted.fetch_add(1, Ordering::SeqCst);
            value * 2
        });

        source.set(2).unwrap();
        source.set(3).unwrap();
        source.set(4).unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 0);

        assert_eq!(*doubled.snapshot(), 8);
        assert_eq!(*doubled.snapshot(), 8);
        assert_eq!(runs.load(Ordering::SeqCst), 1);

        source.set(5).unwrap();
        assert_eq!(*doubled.snapshot(), 10);
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn revisions_advance_only_when_recomputed() {
        let source = Value::new(1);
        let doubled = source.live().map(|value| value * 2);
        let first = doubled.revision();
        assert_eq!(doubled.revision(), first);
        source.set(2).unwrap();
        assert!(doubled.revision() > first);
    }

    fn follows_of(account: &str) -> BTreeSet<String> {
        [format!("{account}:follow")].into()
    }

    fn mutes_of(account: &str) -> BTreeSet<String> {
        [format!("{account}:mute")].into()
    }

    #[test]
    fn follows_minus_mutes_never_mixes_two_accounts() {
        let account = Value::new("alice".to_owned());
        let follows = account.live().map(|account| follows_of(account));
        let mutes = account.live().map(|account| mutes_of(account));
        let visible = follows.zip(&mutes);

        let stop = Arc::new(AtomicBool::new(false));
        let switcher = {
            let account = account.clone();
            let stop = Arc::clone(&stop);
            thread::spawn(move || {
                let mut flip = false;
                while !stop.load(Ordering::SeqCst) {
                    flip = !flip;
                    account
                        .set(if flip { "bob" } else { "alice" }.to_owned())
                        .unwrap();
                    thread::yield_now();
                }
            })
        };
        let readers: Vec<_> = (0..4)
            .map(|_| {
                let visible = visible.clone();
                thread::spawn(move || {
                    for _ in 0..2_000 {
                        let pair = visible.snapshot();
                        let follow = pair.0.iter().next().unwrap().split(':').next().unwrap();
                        let mute = pair.1.iter().next().unwrap().split(':').next().unwrap();
                        assert_eq!(follow, mute, "read mixed two accounts");
                    }
                })
            })
            .collect();
        for reader in readers {
            reader.join().unwrap();
        }
        stop.store(true, Ordering::SeqCst);
        switcher.join().unwrap();
    }

    #[tokio::test]
    async fn all_wakes_for_a_new_view_and_for_its_later_changes() {
        let alice = Value::new(1);
        let carol = Value::new(10);
        let list = Value::new(vec![alice.live()]);
        let collected = list.live().all();
        let mut changes = collected.changes();
        assert_eq!(
            collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(),
            [1]
        );

        list.set(vec![alice.live(), carol.live()]).unwrap();
        tokio::time::timeout(Duration::from_secs(1), changes.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(),
            [1, 10]
        );

        carol.set(11).unwrap();
        tokio::time::timeout(Duration::from_secs(1), changes.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(),
            [1, 11]
        );
    }

    #[tokio::test]
    async fn a_derived_view_wakes_when_any_input_wakes() {
        let left = Value::new(1);
        let right = Value::new(2);
        let mut both = left.live().zip(&right.live());
        right.set(3).unwrap();
        tokio::time::timeout(Duration::from_secs(1), both.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*both.snapshot().1, 3);
    }

    #[test]
    fn fixed_values_read_as_closed_and_never_change() {
        let fixed = Live::fixed(7);
        assert_eq!(*fixed.snapshot(), 7);
        assert!(fixed.is_closed());
        assert!(fixed.map(|v| v + 1).is_closed());
    }

    #[tokio::test]
    async fn converting_a_value_makes_a_fixed_live_value_that_never_revises() {
        let mut fixed: Live<Vec<i32>> = vec![1, 2, 3].into();
        let revision = fixed.revision();

        assert_eq!(*fixed.snapshot(), vec![1, 2, 3]);
        assert_eq!(fixed.changed().await, Err(Closed));
        assert_eq!(fixed.revision(), revision);
    }

    struct Flag(Arc<AtomicBool>);
    impl Drop for Flag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn dropping_a_derived_view_releases_its_inputs() {
        let dropped = Arc::new(AtomicBool::new(false));
        let source = Value::new(0);
        let held = Arc::new(Flag(Arc::clone(&dropped)));
        let input = source
            .live()
            .map(|value| *value)
            .keep_alive(Arc::clone(&held));
        drop(held);
        let derived = input.map(|value| value + 1);
        drop(input);
        assert!(!dropped.load(Ordering::SeqCst));
        drop(derived);
        assert!(dropped.load(Ordering::SeqCst));
    }
}
