//! Queries whose result goes into another filter's field.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use fava_live::{Input, Live};
use fava_observations::{By, Seen};
use fava_primitives::{Event, RelayUrl};
use fava_subscriptions::RelayRequest;

use crate::filter::{FieldValue, Part};
use crate::meet::{self, Piece};
use crate::values::Values;
use crate::{Session, Settings, SubscribeBuilder, Subscription};

/// The settings a query runs under: what an operation passes down to the queries it starts, and
/// what is chained on a [`LiveQuery`] itself.
#[derive(Clone, Default)]
pub(crate) struct Config {
    pub(crate) settings: Settings,
    pub(crate) skip_cache: bool,
    /// No query under this does relay work, whatever it chains: a read that only looks.
    pub(crate) local_only: bool,
}

impl Config {
    /// These settings over `inherited`: each setting this one holds wins, the others come from
    /// `inherited`. `skip_cache` can be turned on, not off; an empty `on_relays` holds nothing.
    pub(crate) fn over(&self, inherited: &Config) -> Config {
        let (own, outer) = (&self.settings, &inherited.settings);
        Config {
            settings: Settings {
                session: own.session.clone().or_else(|| outer.session.clone()),
                use_relays: if inherited.local_only {
                    Some(false)
                } else {
                    own.use_relays.or(outer.use_relays)
                },
                on_relays: if own.on_relays.is_empty() {
                    outer.on_relays.clone()
                } else {
                    own.on_relays.clone()
                },
                only_on_relays: own
                    .only_on_relays
                    .clone()
                    .or_else(|| outer.only_on_relays.clone()),
            },
            skip_cache: self.skip_cache || inherited.skip_cache,
            local_only: inherited.local_only,
        }
    }

    fn is_empty(&self) -> bool {
        let settings = &self.settings;
        settings.session.is_none()
            && settings.use_relays.is_none()
            && settings.on_relays.is_empty()
            && settings.only_on_relays.is_none()
            && !self.skip_cache
    }
}

/// A query started for one operation.
pub(crate) struct Started<V> {
    /// The set, and whether it is current.
    pub(crate) piece: Piece<V>,
    /// The subscriptions this query opened itself: close and stop reach each.
    pub(crate) subscriptions: Vec<Arc<Subscription>>,
    /// The key space the query started its parts in, when it made one of its own.
    pub(crate) child: Option<Arc<NestedQueries>>,
}

/// Starts a query: given the settings it runs under (its own over the inherited ones), its own
/// settings, and the key space of the operation.
type Start<V> = dyn Fn(&Config, &Config, &Arc<NestedQueries>) -> Started<V> + Send + Sync;

struct Node<V> {
    /// The query's own settings: the builder's, copied at `flat_map`, then its own setters.
    own: Config,
    start: Arc<Start<V>>,
}

/// One query result, or a difference or intersection of query results, not yet started.
///
/// Put it in any field of a [`Filter`](crate::Filter): the subscription that reads the filter
/// starts it with its own session, relay settings and `skip_cache`, and a setting chained on the
/// query wins over the inherited one. [`start`](Self::start) it to read the set itself. Clones
/// share one identity: an operation starts a query once, however many fields hold it.
///
/// Made by [`SubscribeBuilder::flat_map`], [`LiveQuery::without`] and [`LiveQuery::intersect`].
pub struct LiveQuery<V>(Arc<Node<V>>);

impl<V> Clone for LiveQuery<V> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<V: Ord + Clone + Send + Sync + 'static> Values<V> for LiveQuery<V> {
    fn into_field(self) -> FieldValue<V> {
        FieldValue(vec![Part::Query(self)])
    }
}

impl SubscribeBuilder {
    /// A query whose result is the set of values `f` gives for the events it selects. Put it in
    /// any field of another filter, and that filter's subscription starts it with its own session,
    /// relay settings and `skip_cache`; settings chained on this builder or on the result win.
    /// [`start`](LiveQuery::start) it to read the set. `f` runs once per selected event, and a
    /// value stays while one selected event gives it; whatever `f` cannot read, it skips.
    ///
    /// ```no_run
    /// # use fava::{Fava, Filter};
    /// # use fava_primitives::{KIND_CONTACT_LIST, KIND_TEXT_NOTE, public_keys};
    /// # fn demo(fava: Fava) {
    /// let notes = fava
    ///     .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(
    ///         fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(fava.current_pubkey()))
    ///             .flat_map(public_keys),
    ///     ))
    ///     .start();
    /// # }
    /// ```
    ///
    /// `fava_primitives` names the common mappings as functions: `ids`, `authors`, `event_ids`,
    /// `public_keys`, `coordinates`, `hashtags` and `identifier`.
    pub fn flat_map<V, I>(self, f: impl Fn(&Event) -> I + Send + Sync + 'static) -> LiveQuery<V>
    where
        V: Ord + Clone + Send + Sync + 'static,
        I: IntoIterator<Item = V>,
    {
        let f = Arc::new(f);
        let own = Config {
            settings: self.settings.clone(),
            skip_cache: self.skip_cache,
            ..Config::default()
        };
        LiveQuery::new(own, move |effective, _, _| {
            let mut builder = self.clone();
            builder.settings = effective.settings.clone();
            builder.skip_cache = effective.skip_cache;
            let fava_observations::Mapped {
                on_change,
                values,
                seen,
            } = fava_observations::mapped({
                let f = Arc::clone(&f);
                move |event| f(event)
            });
            let subscription = Arc::new(builder.on_change(move |change| on_change(change)).start());
            Started {
                piece: Piece {
                    values: values.keep_alive(Arc::clone(&subscription)),
                    current: subscription.current(),
                    seen: Some(seen.keep_alive(Arc::clone(&subscription))),
                    query: None,
                },
                subscriptions: vec![subscription],
                child: None,
            }
        })
    }
}

impl<V: Ord + Clone + Send + Sync + 'static> LiveQuery<V> {
    pub(crate) fn new(
        own: Config,
        start: impl Fn(&Config, &Config, &Arc<NestedQueries>) -> Started<V> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Node {
            own,
            start: Arc::new(start),
        }))
    }

    /// The same query with `change` applied to its own settings. A new identity, because it runs
    /// under different settings.
    fn with_own(self, change: impl FnOnce(&mut Config)) -> Self {
        let mut own = self.0.own.clone();
        change(&mut own);
        Self(Arc::new(Node {
            own,
            start: Arc::clone(&self.0.start),
        }))
    }

    /// Relays to ask in addition to the destinations routers discover, for this query (on a
    /// `without` or `intersect`, for every part that sets none). Replaces an earlier call, on the
    /// builder or here. Ignored when an `only_on_relays` set applies, whatever the order.
    pub fn on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.with_own(|own| own.settings.on_relays = relays.into_iter().collect())
    }

    /// The only relays to ask, and the only relays whose events the query admits. Replaces an
    /// earlier call, on the builder or here, and an inherited set.
    pub fn only_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.with_own(|own| own.settings.only_on_relays = Some(relays.into_iter().collect()))
    }

    /// Whether the query does relay work, for this query. Replaces an earlier call and an
    /// inherited one.
    pub fn use_relays(self, use_relays: bool) -> Self {
        self.with_own(|own| own.settings.use_relays = Some(use_relays))
    }

    /// Runs the query as `session` instead of the inherited one.
    pub fn with_session(self, session: impl Into<Session>) -> Self {
        let session = session.into();
        self.with_own(|own| own.settings.session = Some(session))
    }

    /// Reads nothing stored for this query, as [`SubscribeBuilder::skip_cache`]. An inherited
    /// `skip_cache` cannot be turned off.
    pub fn skip_cache(self) -> Self {
        self.with_own(|own| own.skip_cache = true)
    }

    /// This query's set minus what `other` gives: a query, a live value, a fixed one, or a list of
    /// them (see [`Values`]). Both run under the same inherited settings, and settings chained on
    /// the result apply to every part that sets none.
    ///
    /// ```no_run
    /// # use fava::{Fava, LiveQuery};
    /// # use fava_primitives::PublicKey;
    /// # fn demo(follows: LiveQuery<PublicKey>, mutes: LiveQuery<PublicKey>) {
    /// let shown = follows.without(mutes);
    /// # }
    /// ```
    ///
    /// When the logged-in account changes, the result keeps its last whole set until both parts
    /// have read the new account, so it never combines one account's follows with the other's
    /// mutes.
    pub fn without(self, other: impl Values<V>) -> LiveQuery<V> {
        self.operate(other, |first, others| {
            first.difference(others).cloned().collect()
        })
    }

    /// This query's set restricted to what `other` gives, with the parts and the settings of
    /// [`without`](Self::without).
    pub fn intersect(self, other: impl Values<V>) -> LiveQuery<V> {
        self.operate(other, |first, others| {
            first.intersection(others).cloned().collect()
        })
    }

    fn operate(
        self,
        other: impl Values<V>,
        op: fn(&BTreeSet<V>, &BTreeSet<V>) -> BTreeSet<V>,
    ) -> LiveQuery<V> {
        let parts = other.into_field().0;
        LiveQuery::new(Config::default(), move |effective, own, nested| {
            // A query with its own settings runs its parts under them, in a key space of its own;
            // otherwise the parts share the operation's.
            let child = (!own.is_empty()).then(|| nested.child(effective));
            let space = child.as_ref().unwrap_or(nested);
            let first = space.started(&self);
            let rest = pieces(parts.clone(), space);
            Started {
                piece: meet::operate(first, rest, op),
                subscriptions: Vec::new(),
                child,
            }
        })
    }

    /// Starts the query to read its set, for example on a "Following" screen. The set is an
    /// ordinary live value; the query runs as the logged-in session unless it chains its own.
    pub fn start(self) -> ValueSubscription<V> {
        let nested = NestedQueries::new(Config::default());
        let values = nested.values(&self);
        ValueSubscription {
            set: values.clone(),
            values,
            nested,
        }
    }

    /// This query with its values in `by` order, for [`start`](SortedQuery::start): most events
    /// name them first (`By::Count`), newest named first (`By::Newest`), or first named first
    /// (`By::Oldest`). On a `without` or `intersect`, the order comes from the facts of the
    /// first part.
    ///
    /// ```no_run
    /// # use fava::{By, Fava, Filter};
    /// # use fava_primitives::event_ids;
    /// # fn demo(fava: Fava) {
    /// let reposted = fava
    ///     .subscribe(Filter::new().kinds(6))
    ///     .flat_map(event_ids)
    ///     .sorted(By::Count)
    ///     .start();
    /// for (id, seen) in reposted.live().snapshot().iter() {
    ///     println!("{id}: reposted by {} events", seen.events);
    /// }
    /// # }
    /// ```
    pub fn sorted(self, by: By) -> SortedQuery<V> {
        SortedQuery { query: self, by }
    }
}

/// A query whose started result is a list in an order: [`LiveQuery::sorted`].
pub struct SortedQuery<V> {
    query: LiveQuery<V>,
    by: By,
}

impl<V: Ord + Clone + Send + Sync + 'static> SortedQuery<V> {
    /// Starts the query to read its values in order, each with what the events that name it say:
    /// [`Seen`]. The list is live and changes with every event added or removed that names a
    /// value. [`ValueSubscription::set`] is the set, which changes only when the set does: the
    /// one to put in a filter field.
    pub fn start(self) -> ValueSubscription<V, Vec<(V, Seen)>> {
        let nested = NestedQueries::new(Config::default());
        let piece = nested.started(&self.query);
        let by = self.by;
        let values = match piece.seen {
            Some(seen) => seen.map(move |seen| by.order(seen)),
            None => Live::fixed(Vec::new()),
        };
        ValueSubscription {
            values,
            set: piece.values,
            nested,
        }
    }
}

/// A query started to read what it gives: its set from [`LiveQuery::start`], or its list in
/// order from [`SortedQuery::start`].
pub struct ValueSubscription<V, T = BTreeSet<V>> {
    values: Live<T>,
    set: Live<BTreeSet<V>>,
    nested: Arc<NestedQueries>,
}

impl<V: Ord + Clone + Send + Sync + 'static> ValueSubscription<V, Vec<(V, Seen)>> {
    /// The set of values, live: it changes only when the set does, so it is the one to put in a
    /// filter field. Keeping it keeps the query open.
    pub fn set(&self) -> Live<BTreeSet<V>> {
        self.set.clone()
    }
}

impl<V: Ord + Clone + Send + Sync + 'static, T: Send + Sync + 'static> ValueSubscription<V, T> {
    /// What the query gives, live: the set, or for a sorted query the list in order. Keeping it
    /// keeps the query open.
    pub fn live(&self) -> Live<T> {
        self.values.clone()
    }

    /// The relay demand of the set's own queries, live; not that of the queries in their filters'
    /// fields.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        let lives: Vec<Live<Arc<[RelayRequest]>>> = self
            .nested
            .subscriptions()
            .iter()
            .map(|subscription| subscription.requests())
            .collect();
        let inputs: Vec<Input> = lives.iter().map(Input::from).collect();
        Live::derived(inputs, move || {
            lives
                .iter()
                .flat_map(|requests| requests.snapshot().to_vec())
                .collect::<Vec<_>>()
                .into()
        })
    }

    /// Releases the relay demand of every query that fills the set, now. The set keeps following
    /// events that reach the cache by other means. Idempotent.
    pub fn close(&self) {
        self.nested.close();
    }

    /// Ends every query that fills the set. Idempotent, and valid after `close()`. Dropping the
    /// subscription and every `live()` value ends it the same way.
    pub fn stop(&self) {
        self.nested.stop();
    }
}

/// The queries one operation started, keyed by the identity of their [`LiveQuery`]. Every handle
/// of the operation shares it.
pub(crate) struct NestedQueries {
    /// What the queries started here inherit.
    config: Config,
    state: Mutex<State>,
    closed: AtomicBool,
    stopped: AtomicBool,
}

#[derive(Default)]
struct State {
    started: BTreeMap<usize, Entry>,
    children: Vec<Arc<NestedQueries>>,
}

struct Entry {
    /// Tells a query that was dropped (a field rebound away from it) from one still held.
    node: Weak<dyn Any + Send + Sync>,
    /// The query's `Piece<V>`, for the `V` it was started with.
    piece: Box<dyn Any + Send + Sync>,
    subscriptions: Vec<Arc<Subscription>>,
    /// The key space of a `without` or `intersect` with its own settings.
    child: Option<Arc<NestedQueries>>,
}

impl NestedQueries {
    pub(crate) fn new(config: Config) -> Arc<Self> {
        Arc::new(Self {
            config,
            state: Mutex::new(State::default()),
            closed: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        })
    }

    /// The query's values for this operation, started on first use. A query started after
    /// `close()` starts closed; after `stop()` nothing starts and the set is empty.
    pub(crate) fn values<V>(self: &Arc<Self>, query: &LiveQuery<V>) -> Live<BTreeSet<V>>
    where
        V: Ord + Clone + Send + Sync + 'static,
    {
        self.started(query).values
    }

    /// [`values`](Self::values) with whether the set is current.
    pub(crate) fn started<V>(self: &Arc<Self>, query: &LiveQuery<V>) -> Piece<V>
    where
        V: Ord + Clone + Send + Sync + 'static,
    {
        let key = Arc::as_ptr(&query.0) as *const () as usize;
        if let Some(piece) = self.held::<V>(key) {
            return piece;
        }
        if self.stopped.load(Ordering::SeqCst) {
            return Piece::empty();
        }
        let node = &query.0;
        let effective = node.own.over(&self.config);
        // Not under the lock: a `without` starts its parts through this same space.
        let mut started = (node.start)(&effective, &node.own, self);
        started.piece.query = Some((Arc::as_ptr(self) as usize, key));
        let mut state = self.state.lock().expect("nested queries poisoned");
        Self::sweep_dead(&mut state);
        if let Some(entry) = state.started.get(&key) {
            // Another thread started it first: keep that one.
            for subscription in &started.subscriptions {
                subscription.stop();
            }
            if let Some(child) = &started.child {
                child.stop();
            }
            return entry
                .piece
                .downcast_ref::<Piece<V>>()
                .expect("a query keeps its value type")
                .clone();
        }
        if self.stopped.load(Ordering::SeqCst) {
            for subscription in &started.subscriptions {
                subscription.stop();
            }
            if let Some(child) = &started.child {
                child.stop();
            }
        } else if self.closed.load(Ordering::SeqCst) {
            for subscription in &started.subscriptions {
                subscription.close();
            }
        }
        let weak = Arc::downgrade(&query.0);
        state.started.insert(
            key,
            Entry {
                node: weak as Weak<dyn Any + Send + Sync>,
                piece: Box::new(started.piece.clone()),
                subscriptions: started.subscriptions,
                child: started.child,
            },
        );
        started.piece
    }

    /// Stops and forgets the queries no field holds any more (a field rebound away from them),
    /// with the key spaces they made.
    pub(crate) fn sweep(&self) {
        let mut state = self.state.lock().expect("nested queries poisoned");
        Self::sweep_dead(&mut state);
    }

    fn sweep_dead(state: &mut State) {
        let dead: Vec<usize> = state
            .started
            .iter()
            .filter(|(_, entry)| entry.node.strong_count() == 0)
            .map(|(key, _)| *key)
            .collect();
        for key in dead {
            let Some(entry) = state.started.remove(&key) else {
                continue;
            };
            for subscription in &entry.subscriptions {
                subscription.stop();
            }
            if let Some(child) = entry.child {
                child.stop();
                state.children.retain(|held| !Arc::ptr_eq(held, &child));
            }
        }
    }

    /// A hit only while the query is alive: a dead one's address may belong to a new query.
    fn held<V: Send + Sync + 'static>(&self, key: usize) -> Option<Piece<V>> {
        let state = self.state.lock().expect("nested queries poisoned");
        let entry = state
            .started
            .get(&key)
            .filter(|entry| entry.node.strong_count() > 0);
        entry.map(|entry| {
            entry
                .piece
                .downcast_ref::<Piece<V>>()
                .expect("a query keeps its value type")
                .clone()
        })
    }

    /// The key space a `without` or `intersect` with its own settings starts its parts in. It is
    /// closed and stopped with this one.
    fn child(&self, config: &Config) -> Arc<Self> {
        let child = Self::new(config.clone());
        let mut state = self.state.lock().expect("nested queries poisoned");
        child
            .closed
            .store(self.closed.load(Ordering::SeqCst), Ordering::SeqCst);
        child
            .stopped
            .store(self.stopped.load(Ordering::SeqCst), Ordering::SeqCst);
        state.children.push(Arc::clone(&child));
        child
    }

    /// Releases the relay demand of every query started so far, and of each later one as it
    /// starts.
    pub(crate) fn close(&self) {
        let state = self.state.lock().expect("nested queries poisoned");
        self.closed.store(true, Ordering::SeqCst);
        for entry in state.started.values() {
            for subscription in &entry.subscriptions {
                subscription.close();
            }
        }
        for child in &state.children {
            child.close();
        }
    }

    /// Stops every query; nothing starts afterwards.
    pub(crate) fn stop(&self) {
        let state = self.state.lock().expect("nested queries poisoned");
        self.closed.store(true, Ordering::SeqCst);
        self.stopped.store(true, Ordering::SeqCst);
        for entry in state.started.values() {
            for subscription in &entry.subscriptions {
                subscription.stop();
            }
        }
        for child in &state.children {
            child.stop();
        }
    }

    /// Every subscription started here and in the key spaces below it.
    pub(crate) fn subscriptions(&self) -> Vec<Arc<Subscription>> {
        let state = self.state.lock().expect("nested queries poisoned");
        let mut all: Vec<Arc<Subscription>> = state
            .started
            .values()
            .flat_map(|entry| entry.subscriptions.iter().cloned())
            .collect();
        for child in &state.children {
            all.extend(child.subscriptions());
        }
        all
    }
}

/// The parts of a field, started in `space`: each query part through it.
pub(crate) fn pieces<V>(parts: Vec<Part<V>>, space: &Arc<NestedQueries>) -> Vec<Piece<V>>
where
    V: Ord + Clone + Send + Sync + 'static,
{
    parts
        .into_iter()
        .map(|part| match part {
            Part::Live(values) => Piece::plain(values),
            Part::Query(query) => space.started(&query),
        })
        .collect()
}
