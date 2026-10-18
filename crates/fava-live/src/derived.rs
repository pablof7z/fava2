//! Views derived from other views, computed when read.
//!
//! A derived view remembers its value together with the revision of every
//! source value it was computed from. A read recomputes only when one of those
//! revisions moved, and checks after computing that none moved during the
//! computation, so the value it returns matches all its sources at one
//! instant: two derived views that share a source never disagree inside one
//! read.

use std::sync::{Arc, Mutex};

use crate::{Changes, Level, Live, Value, View};

/// Source identities with the revision each had when a value was computed.
pub(crate) type Stamp = Vec<(usize, u64)>;

pub(crate) trait Node<T>: Send + Sync {
    fn read(&self) -> (Level<T>, Stamp);
    fn changes(&self) -> Changes;
    fn is_closed(&self) -> bool;
}

trait Erased: Send + Sync {
    fn stamp(&self) -> Stamp;
    fn changes(&self) -> Changes;
    fn is_closed(&self) -> bool;
}

impl<T: Send + Sync + 'static> Erased for Live<T> {
    fn stamp(&self) -> Stamp {
        Live::stamp(self)
    }

    fn changes(&self) -> Changes {
        Live::changes(self)
    }

    fn is_closed(&self) -> bool {
        Live::is_closed(self)
    }
}

/// A type-erased input of a view built with [`Live::derived`]. Holding it
/// keeps the input view, and whatever it holds, alive for as long as the
/// derived view exists. See [`Live::derived`]'s example, which builds two
/// from `&Live<T>` references.
#[derive(Clone)]
pub struct Input(Arc<dyn Erased>);

impl<T: Send + Sync + 'static> From<&Live<T>> for Input {
    /// Wraps a clone of `live` as a declared input, without consuming the
    /// caller's own handle. See [`Live::derived`]'s example.
    fn from(live: &Live<T>) -> Self {
        Self(Arc::new(live.clone()))
    }
}

impl<T: Send + Sync + 'static> From<Live<T>> for Input {
    /// Wraps `live` as a declared input, consuming it instead of cloning —
    /// useful when the caller has no other use for its own handle. No real
    /// call site for this exact conversion exists in the repository today;
    /// every current caller (such as [`Live::derived`]'s example) holds
    /// onto its own `Live` and uses the `From<&Live<T>>` conversion above
    /// instead.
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
    stamp: Box<dyn Fn() -> Stamp + Send + Sync>,
    compute: Box<dyn Fn() -> T + Send + Sync>,
    changes: Box<dyn Fn() -> Changes + Send + Sync>,
    closed: Box<dyn Fn() -> bool + Send + Sync>,
    memo: Mutex<Option<Memo<T>>>,
}

impl<T: Send + Sync> Node<T> for Derivation<T> {
    fn read(&self) -> (Level<T>, Stamp) {
        loop {
            let before = (self.stamp)();
            if let Some(memo) = self
                .memo
                .lock()
                .expect("derived memo poisoned")
                .as_ref()
                .filter(|memo| memo.stamp == before)
            {
                return (self.level(memo), before);
            }
            // Computed outside the memo lock: the function may read other
            // views or owners.
            let value = Arc::new((self.compute)());
            let after = (self.stamp)();
            if after != before {
                continue;
            }
            let retired;
            let level = {
                let mut memo = self.memo.lock().expect("derived memo poisoned");
                if let Some(held) = memo.as_ref().filter(|memo| memo.stamp == after) {
                    // Another reader stored the same inputs first.
                    retired = Some(value);
                    self.level(held)
                } else {
                    let revision = memo.as_ref().map_or(0, |memo| memo.revision + 1);
                    let stored = Memo {
                        value,
                        stamp: after.clone(),
                        revision,
                    };
                    let level = self.level(&stored);
                    retired = memo.replace(stored).map(|memo| memo.value);
                    level
                }
            };
            drop(retired);
            return (level, after);
        }
    }

    fn changes(&self) -> Changes {
        (self.changes)()
    }

    fn is_closed(&self) -> bool {
        (self.closed)()
    }
}

impl<T> Derivation<T> {
    fn level(&self, memo: &Memo<T>) -> Level<T> {
        Level {
            current: Arc::clone(&memo.value),
            revision: memo.revision,
            closed: (self.closed)(),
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
        let stamp = Arc::clone(&inputs);
        let changes = Arc::clone(&inputs);
        Self::from_derivation(Derivation {
            stamp: Box::new(move || stamp.iter().flat_map(|input| input.0.stamp()).collect()),
            compute: Box::new(compute),
            changes: Box::new(move || {
                Changes::any(changes.iter().map(|input| input.0.changes()).collect())
            }),
            closed: Box::new(move || inputs.iter().all(|input| input.0.is_closed())),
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
        let stamp = self.clone();
        let compute = self.clone();
        let changes = self.clone();
        let closed = self.clone();
        Live::from_derivation(Derivation {
            stamp: Box::new(move || {
                let mut stamp_now = stamp.stamp();
                for inner in stamp.snapshot().iter() {
                    stamp_now.extend(inner.stamp());
                }
                stamp_now
            }),
            compute: Box::new(move || compute.snapshot().iter().map(Live::snapshot).collect()),
            changes: Box::new(move || {
                let outer = changes.clone();
                Changes::collected(
                    changes.changes(),
                    Arc::new(move || outer.snapshot().iter().map(Live::changes).collect()),
                )
            }),
            closed: Box::new(move || {
                closed.is_closed() && closed.snapshot().iter().all(Live::is_closed)
            }),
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
            .retain_registration(Arc::clone(&held));
        drop(held);
        let derived = input.map(|value| value + 1);
        drop(input);
        assert!(!dropped.load(Ordering::SeqCst));
        drop(derived);
        assert!(dropped.load(Ordering::SeqCst));
    }
}
