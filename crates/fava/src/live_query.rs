//! Queries whose result goes into another filter's field.

mod bind;
mod compose;
mod subscription_set;
pub use subscription_set::{StartedSubscriptionSet, SubscriptionSet};

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use fava_live::{Input, Live, Value};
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

#[derive(Clone)]
struct Binding {
    node: Weak<dyn Any + Send + Sync>,
    piece: Arc<dyn Any + Send + Sync>,
    namespace: usize,
}

/// A query result's lexical dependencies. A conflict is deliberately not resolved by visiting
/// one union branch first: explicit sibling namespaces are not an ambient global cache.
/// A bare identity with competing contexts is unbound and uses the child's ordinary fresh
/// evaluation context; neither existing sibling becomes its owner or is altered.
#[derive(Clone, Default)]
pub(crate) struct Bindings {
    entries: BTreeMap<usize, Binding>,
    ambiguous: BTreeSet<usize>,
}

impl Bindings {
    pub(crate) fn combine<'a>(parts: impl IntoIterator<Item = &'a Bindings>) -> Self {
        let mut combined = Self::default();
        for part in parts {
            combined.ambiguous.extend(part.ambiguous.iter().copied());
            for (key, binding) in &part.entries {
                if combined.ambiguous.contains(key) {
                    continue;
                }
                match combined.entries.get(key) {
                    Some(held) if held.namespace != binding.namespace => {
                        combined.entries.remove(key);
                        combined.ambiguous.insert(*key);
                    }
                    Some(_) => {}
                    None => {
                        combined.entries.insert(*key, binding.clone());
                    }
                }
            }
        }
        for key in &combined.ambiguous {
            combined.entries.remove(key);
        }
        combined
    }

    fn get<V: Send + Sync + 'static>(&self, key: usize) -> Option<Piece<V>> {
        let binding = self
            .entries
            .get(&key)
            .filter(|entry| entry.node.strong_count() > 0)?;
        binding.piece.downcast_ref::<Piece<V>>().cloned()
    }
}

/// One query result, or a difference or intersection of query results, not yet started.
///
/// Put it in any field of a [`Filter`](crate::Filter): the subscription that reads the filter
/// starts it with its own session, relay settings and `skip_cache`, and a setting chained on the
/// query wins over the inherited one. [`start`](Self::start) it to read the set itself. Clones
/// share one identity: an operation starts a query once, however many fields hold it.
///
/// Made by [`SubscribeBuilder::flat_map`], [`LiveQuery::without`] and [`LiveQuery::intersect`].
#[must_use = "a live query does nothing until `.start()` or placed in a filter"]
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
        LiveQuery::new(own, move |effective, _, nested| {
            let mut builder = self.clone();
            builder.settings = effective.settings.clone();
            builder.skip_cache = effective.skip_cache;
            builder.local_only = effective.local_only;
            builder.capture = Some(Arc::new(Bindings::combine(
                builder
                    .capture
                    .iter()
                    .map(Arc::as_ref)
                    .chain([nested.bound.as_ref()]),
            )));
            let fava_observations::Mapped {
                on_change,
                values,
                seen,
                witnesses,
            } = fava_observations::mapped({
                let f = Arc::clone(&f);
                move |event| f(event)
            });
            let builder = builder.on_change_admitted(move |change| on_change(change));
            let subscription = Arc::new(if nested.closed.load(Ordering::SeqCst) {
                builder.start_closed()
            } else {
                builder.start()
            });
            Started {
                piece: Piece {
                    values: values.keep_alive(Arc::clone(&subscription)),
                    current: subscription.current(),
                    seen: Some(seen.keep_alive(Arc::clone(&subscription))),
                    witnesses: Some(witnesses.keep_alive(Arc::clone(&subscription))),
                    query: None,
                    bindings: Arc::new(subscription.owner.nested.capture()),
                },
                subscriptions: vec![subscription],
                child: None,
            }
        })
    }
}

impl<V: Ord + Clone + Send + Sync + 'static> LiveQuery<V> {
    /// The empty, current query. Useful as the identity when combining a possibly empty set of
    /// query descriptions; it opens no observation or relay demand.
    pub fn empty() -> Self {
        Self::new(Config::default(), |_, _, _| Started {
            piece: Piece::empty(),
            subscriptions: Vec::new(),
            child: None,
        })
    }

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
        let session = Session::ReadOnly(session.into().public_key());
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
        let piece = nested.started(&self);
        let lifetime = Arc::new((Arc::clone(&nested), Arc::clone(&self.0)));
        let values = piece.values.keep_alive(lifetime);
        ValueSubscription {
            set: values.clone(),
            values,
            nested,
            bindings: piece.bindings,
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
#[must_use = "a sorted query does nothing until `.start()`"]
pub struct SortedQuery<V> {
    query: LiveQuery<V>,
    by: By,
}

impl<V> Clone for SortedQuery<V> {
    fn clone(&self) -> Self {
        Self {
            query: self.query.clone(),
            by: self.by,
        }
    }
}

impl<V: Ord + Clone + Send + Sync + 'static> SortedQuery<V> {
    /// Relays to ask in addition to the destinations routers discover, as
    /// [`LiveQuery::on_relays`].
    pub fn on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.query = self.query.on_relays(relays);
        self
    }

    /// The only relays to ask, and the only relays whose events the query admits, as
    /// [`LiveQuery::only_on_relays`].
    pub fn only_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.query = self.query.only_on_relays(relays);
        self
    }

    /// Whether the query does relay work, as [`LiveQuery::use_relays`].
    pub fn use_relays(mut self, use_relays: bool) -> Self {
        self.query = self.query.use_relays(use_relays);
        self
    }

    /// Runs the query as `session` instead of the inherited one, as [`LiveQuery::with_session`].
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.query = self.query.with_session(session);
        self
    }

    /// Reads nothing stored for this query, as [`LiveQuery::skip_cache`].
    pub fn skip_cache(mut self) -> Self {
        self.query = self.query.skip_cache();
        self
    }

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
        let lifetime = Arc::new((Arc::clone(&nested), Arc::clone(&self.query.0)));
        ValueSubscription {
            values: values.keep_alive(Arc::clone(&lifetime)),
            set: piece.values.keep_alive(lifetime),
            nested,
            bindings: piece.bindings,
        }
    }
}

/// A query started to read what it gives: its set from [`LiveQuery::start`], or its list in
/// order from [`SortedQuery::start`].
pub struct ValueSubscription<V, T = BTreeSet<V>> {
    values: Live<T>,
    set: Live<BTreeSet<V>>,
    nested: Arc<NestedQueries>,
    bindings: Arc<Bindings>,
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
        self.nested.requests()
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
    bound: Arc<Bindings>,
    version: Value<usize>,
    revision: AtomicUsize,
    controls: Mutex<Vec<Weak<dyn Stop>>>,
    request_view: OnceLock<Live<Arc<[RelayRequest]>>>,
}

trait Stop: Send + Sync {
    fn stop(&self);
}

#[derive(Default)]
struct State {
    started: BTreeMap<usize, Entry>,
    children: Vec<Arc<NestedQueries>>,
}

struct Entry {
    /// Tells a query that was dropped (a field rebound away from it) from one still held.
    node: Weak<dyn Any + Send + Sync>,
    /// True when a non-filter consumer (`without`, `intersect_by`, `bind_first`, etc.) started
    /// this entry; pinned entries are never reaped by `FilterLease` drops.
    pinned: bool,
    /// Per-operation leases acquired by `Filter::under` slots referencing this entry.
    filter_leases: Vec<Weak<()>>,
    /// True once at least one `Filter::under` slot has leased this entry.
    was_filter_leased: bool,
    /// The query's `Piece<V>`, for the `V` it was started with.
    piece: Arc<dyn Any + Send + Sync>,
    bindings: Arc<Bindings>,
    subscriptions: Vec<Arc<Subscription>>,
    /// The key space of a `without` or `intersect` with its own settings.
    child: Option<Arc<NestedQueries>>,
}

/// Active lease held by a `Filter::under` slot for one nested query entry.
/// Dropping the lease releases its token and triggers a sweep so rebinding a filter away from a
/// retained `LiveQuery` stops its subscriptions immediately.
pub(crate) struct FilterLease {
    nested: Arc<NestedQueries>,
    token: Option<Arc<()>>,
}

impl Drop for FilterLease {
    fn drop(&mut self) {
        self.token.take();
        self.nested.sweep();
    }
}

impl NestedQueries {
    pub(crate) fn new(config: Config) -> Arc<Self> {
        Self::with_bindings(config, Arc::new(Bindings::default()))
    }

    pub(crate) fn with_bindings(config: Config, bound: Arc<Bindings>) -> Arc<Self> {
        Arc::new(Self {
            config,
            state: Mutex::new(State::default()),
            closed: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            bound,
            version: Value::new(0),
            revision: AtomicUsize::new(0),
            controls: Mutex::new(Vec::new()),
            request_view: OnceLock::new(),
        })
    }

    /// The query's values for this operation, started on first use. A query started after
    /// `close()` starts closed; after `stop()` nothing starts and the set is empty.
    /// Returns the set together with its current status and event witnesses.
    pub(crate) fn started<V>(self: &Arc<Self>, query: &LiveQuery<V>) -> Piece<V>
    where
        V: Ord + Clone + Send + Sync + 'static,
    {
        self.started_inner(query, true)
    }

    pub(crate) fn started_for_filter<V>(
        self: &Arc<Self>,
        query: &LiveQuery<V>,
    ) -> (Piece<V>, Option<FilterLease>)
    where
        V: Ord + Clone + Send + Sync + 'static,
    {
        let piece = self.started_inner(query, false);
        let lease = piece.query.and_then(|(space_ptr, key)| {
            (space_ptr == Arc::as_ptr(self) as usize)
                .then(|| self.acquire_filter_lease(key))
                .flatten()
        });
        (piece, lease)
    }

    fn started_inner<V>(self: &Arc<Self>, query: &LiveQuery<V>, pin: bool) -> Piece<V>
    where
        V: Ord + Clone + Send + Sync + 'static,
    {
        let key = Arc::as_ptr(&query.0) as *const () as usize;
        if let Some(piece) = self.held_with_pin::<V>(key, pin) {
            return piece;
        }
        if let Some(piece) = self.bound.get::<V>(key) {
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
        let weak = Arc::downgrade(&query.0) as Weak<dyn Any + Send + Sync>;
        let mut bindings = (*started.piece.bindings).clone();
        bindings.entries.insert(
            key,
            Binding {
                node: weak.clone(),
                piece: Arc::new(started.piece.clone()),
                namespace: Arc::as_ptr(self) as usize,
            },
        );
        bindings.ambiguous.remove(&key);
        started.piece.bindings = Arc::new(bindings);
        self.sweep();
        let mut state = self.state.lock().expect("nested queries poisoned");
        if let Some(entry) = state.started.get_mut(&key) {
            // Another thread started it first: keep that one.
            entry.pinned |= pin;
            let piece = entry
                .piece
                .downcast_ref::<Piece<V>>()
                .expect("a query keeps its value type")
                .clone();
            drop(state);
            for subscription in &started.subscriptions {
                subscription.stop();
            }
            if let Some(child) = &started.child {
                self.remove_child(child);
            }
            return piece;
        }
        let subscriptions = started.subscriptions.clone();
        let child = started.child.clone();
        state.started.insert(
            key,
            Entry {
                node: weak,
                pinned: pin,
                filter_leases: Vec::new(),
                was_filter_leased: false,
                piece: Arc::new(started.piece.clone()),
                bindings: Arc::clone(&started.piece.bindings),
                subscriptions: started.subscriptions,
                child: started.child,
            },
        );
        drop(state);
        if self.stopped.load(Ordering::SeqCst) {
            for subscription in &subscriptions {
                subscription.stop();
            }
            if let Some(child) = &child {
                child.stop();
            }
        } else if self.closed.load(Ordering::SeqCst) {
            for subscription in &subscriptions {
                subscription.close();
            }
        }
        self.changed();
        started.piece
    }

    /// Acquires a per-operation filter lease for an entry started in this `NestedQueries`.
    pub(crate) fn acquire_filter_lease(self: &Arc<Self>, key: usize) -> Option<FilterLease> {
        let mut state = self.state.lock().expect("nested queries poisoned");
        let entry = state.started.get_mut(&key)?;
        entry.filter_leases.retain(|lease| lease.strong_count() > 0);
        let token = Arc::new(());
        entry.filter_leases.push(Arc::downgrade(&token));
        entry.was_filter_leased = true;
        Some(FilterLease {
            nested: Arc::clone(self),
            token: Some(token),
        })
    }

    /// Stops and forgets the queries no field holds any more (a field rebound away from them),
    /// with the key spaces they made.
    pub(crate) fn sweep(&self) {
        let removed = {
            let mut state = self.state.lock().expect("nested queries poisoned");
            let dead: Vec<_> = state
                .started
                .iter()
                .filter(|(_, entry)| {
                    entry.node.strong_count() == 0
                        || (!entry.pinned
                            && entry.was_filter_leased
                            && entry
                                .filter_leases
                                .iter()
                                .all(|lease| lease.strong_count() == 0))
                })
                .map(|(key, _)| *key)
                .collect();
            let removed: Vec<_> = dead
                .into_iter()
                .filter_map(|key| state.started.remove(&key))
                .collect();
            for entry in &removed {
                if let Some(child) = &entry.child {
                    state.children.retain(|held| !Arc::ptr_eq(held, child));
                }
            }
            removed
        };
        let changed = !removed.is_empty();
        for entry in removed {
            for subscription in &entry.subscriptions {
                subscription.stop();
            }
            if let Some(child) = &entry.child {
                child.stop();
            }
        }
        if changed {
            self.changed();
        }
    }

    fn changed(&self) {
        let revision = self.revision.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.version.set(revision);
    }

    fn capture(&self) -> Bindings {
        let state = self.state.lock().expect("nested queries poisoned");
        Bindings::combine(
            std::iter::once(self.bound.as_ref()).chain(
                state
                    .started
                    .values()
                    .filter(|entry| entry.node.strong_count() > 0)
                    .map(|entry| entry.bindings.as_ref()),
            ),
        )
    }

    /// A hit only while the query is alive: a dead one's address may belong to a new query.
    fn held_with_pin<V: Send + Sync + 'static>(&self, key: usize, pin: bool) -> Option<Piece<V>> {
        let mut state = self.state.lock().expect("nested queries poisoned");
        let entry = state
            .started
            .get_mut(&key)
            .filter(|entry| entry.node.strong_count() > 0)?;
        entry.pinned |= pin;
        Some(
            entry
                .piece
                .downcast_ref::<Piece<V>>()
                .expect("a query keeps its value type")
                .clone(),
        )
    }

    /// The key space a `without` or `intersect` with its own settings starts its parts in. It is
    /// closed and stopped with this one.
    fn child(&self, config: &Config) -> Arc<Self> {
        self.child_with_bindings(config, Arc::clone(&self.bound))
    }

    fn child_with_bindings(&self, config: &Config, bound: Arc<Bindings>) -> Arc<Self> {
        let child = Self::with_bindings(config.clone(), bound);
        let mut state = self.state.lock().expect("nested queries poisoned");
        child
            .closed
            .store(self.closed.load(Ordering::SeqCst), Ordering::SeqCst);
        child
            .stopped
            .store(self.stopped.load(Ordering::SeqCst), Ordering::SeqCst);
        state.children.push(Arc::clone(&child));
        drop(state);
        self.changed();
        child
    }

    fn remove_child(&self, child: &Arc<Self>) {
        child.stop();
        self.state
            .lock()
            .expect("nested queries poisoned")
            .children
            .retain(|held| !Arc::ptr_eq(held, child));
        self.changed();
    }

    /// Releases the relay demand of every query started so far, and of each later one as it
    /// starts.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let (subscriptions, children) = {
            let state = self.state.lock().expect("nested queries poisoned");
            (
                state
                    .started
                    .values()
                    .flat_map(|entry| entry.subscriptions.iter().cloned())
                    .collect::<Vec<_>>(),
                state.children.clone(),
            )
        };
        for subscription in subscriptions {
            subscription.close();
        }
        for child in children {
            child.close();
        }
        self.version.close();
    }

    /// Stops every query; nothing starts afterwards.
    pub(crate) fn stop(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.stopped.store(true, Ordering::SeqCst);
        let controls: Vec<_> = self
            .controls
            .lock()
            .expect("query controls poisoned")
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for control in controls {
            control.stop();
        }
        let (subscriptions, children) = {
            let state = self.state.lock().expect("nested queries poisoned");
            (
                state
                    .started
                    .values()
                    .flat_map(|entry| entry.subscriptions.iter().cloned())
                    .collect::<Vec<_>>(),
                state.children.clone(),
            )
        };
        for subscription in subscriptions {
            subscription.stop();
        }
        for child in children {
            child.stop();
        }
        self.version.close();
    }

    /// Every subscription started here and in the key spaces below it.
    #[cfg(test)]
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

    fn requests(self: &Arc<Self>) -> Live<Arc<[RelayRequest]>> {
        self.request_view().keep_alive(Arc::clone(self))
    }

    /// Cached graph belongs to this namespace, with no hold back onto its owner.
    fn request_view(self: &Arc<Self>) -> Live<Arc<[RelayRequest]>> {
        self.request_view
            .get_or_init(|| {
                let weak = Arc::downgrade(self);
                let version = self.version.live();
                let requests = version.map(move |_| {
                    let Some(space) = weak.upgrade() else {
                        return Vec::new();
                    };
                    let (subscriptions, children) = {
                        let state = space.state.lock().expect("nested queries poisoned");
                        (
                            state
                                .started
                                .values()
                                .flat_map(|entry| entry.subscriptions.iter().cloned())
                                .collect::<Vec<_>>(),
                            state.children.clone(),
                        )
                    };
                    let mut lives: Vec<_> = subscriptions
                        .iter()
                        .map(|subscription| subscription.requests())
                        .collect();
                    lives.extend(children.iter().map(|child| child.request_view()));
                    lives
                });
                requests.all().map(|requests| {
                    requests
                        .iter()
                        .flat_map(|part| part.iter().cloned())
                        .collect::<Vec<_>>()
                        .into()
                })
            })
            .clone()
    }
}

/// The parts of a field, started in `space`: each query part through it.
pub(crate) fn pieces_for_filter<V>(
    parts: Vec<Part<V>>,
    space: &Arc<NestedQueries>,
) -> (Vec<Piece<V>>, Vec<FilterLease>)
where
    V: Ord + Clone + Send + Sync + 'static,
{
    let mut out = Vec::with_capacity(parts.len());
    let mut leases = Vec::new();
    for part in parts {
        match part {
            Part::Live(values) => out.push(Piece::plain(values)),
            Part::Query(query) => {
                let (piece, lease) = space.started_for_filter(&query);
                out.push(piece);
                if let Some(lease) = lease {
                    leases.push(lease);
                }
            }
        }
    }
    (out, leases)
}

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

#[cfg(test)]
mod lexical_tests {
    use super::*;

    #[tokio::test]
    async fn competing_sibling_bindings_evaluate_fresh_without_owning_either_sibling() {
        let fava = crate::tests::quiet_fava();
        let query = fava
            .subscribe(crate::Filter::new().kinds(10000))
            .flat_map(fava_primitives::public_keys);
        let url = |name: &str| RelayUrl::parse(&format!("wss://{name}.example")).unwrap();
        let (a, b, fresh) = (url("lexical-a"), url("lexical-b"), url("lexical-fresh"));
        let config = |relay: &RelayUrl| Config {
            settings: Settings {
                only_on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Settings::default()
            },
            ..Config::default()
        };
        let first = NestedQueries::new(config(&a));
        let second = NestedQueries::new(config(&b));
        let left = first.started(&query);
        let right = second.started(&query);
        let forward = Bindings::combine([left.bindings.as_ref(), right.bindings.as_ref()]);
        let backward = Bindings::combine([right.bindings.as_ref(), left.bindings.as_ref()]);
        let key = Arc::as_ptr(&query.0) as *const () as usize;
        assert!(forward.get::<fava_primitives::PublicKey>(key).is_none());
        assert!(backward.get::<fava_primitives::PublicKey>(key).is_none());
        let child = NestedQueries::with_bindings(config(&fresh), Arc::new(forward));
        child.started(&query);
        assert_eq!(
            child.subscriptions()[0].requests().snapshot()[0]
                .relay
                .url(),
            &fresh
        );
        child.stop();
        assert_eq!(
            first.subscriptions()[0].requests().snapshot()[0]
                .relay
                .url(),
            &a
        );
        assert_eq!(
            second.subscriptions()[0].requests().snapshot()[0]
                .relay
                .url(),
            &b
        );
    }

    #[tokio::test]
    async fn live_query_with_session_drops_ephemeral_signer_immediately() {
        use fava_primitives::{KIND_TEXT_NOTE, authors};
        use fava_test_support::TestAccount;

        let fava = crate::tests::quiet_fava();
        let relay = RelayUrl::parse("wss://lq-ephemeral.example").unwrap();

        // 1. LiveQuery::with_session(ephemeral) drops the signer immediately.
        let s1 = TestAccount::new("lq-ephemeral-1").signer();
        let w1 = Arc::downgrade(&s1);
        let q1 = fava
            .subscribe(crate::Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([relay.clone()])
            .flat_map(authors)
            .with_session(s1);
        assert_eq!(w1.strong_count(), 0);
        let sub1 = q1.start();
        assert_eq!(w1.strong_count(), 0);

        // 2. SubscribeBuilder::with_session(ephemeral).flat_map(...) also drops the signer immediately.
        let s2 = TestAccount::new("lq-ephemeral-2").signer();
        let w2 = Arc::downgrade(&s2);
        let q2 = fava
            .subscribe(crate::Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([relay.clone()])
            .with_session(s2)
            .flat_map(authors);
        assert_eq!(w2.strong_count(), 0);
        let sub2 = q2.start();
        assert_eq!(w2.strong_count(), 0);

        // 3. SortedQuery::with_session(ephemeral) drops the signer immediately.
        let s3 = TestAccount::new("lq-ephemeral-3").signer();
        let w3 = Arc::downgrade(&s3);
        let q3 = fava
            .subscribe(crate::Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([relay.clone()])
            .flat_map(authors)
            .sorted(crate::By::Newest)
            .with_session(s3);
        assert_eq!(w3.strong_count(), 0);
        let sub3 = q3.start();
        assert_eq!(w3.strong_count(), 0);

        // 4. LatestQuery::with_session(ephemeral) and builder.with_session(ephemeral).latest(...)
        // drop the signer immediately.
        let s4 = TestAccount::new("lq-ephemeral-4").signer();
        let w4 = Arc::downgrade(&s4);
        let q4 = fava
            .subscribe(crate::Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([relay.clone()])
            .latest(|event| Some(event.id))
            .with_session(s4);
        assert_eq!(w4.strong_count(), 0);
        let sub4 = q4.start();
        assert_eq!(w4.strong_count(), 0);

        let s5 = TestAccount::new("lq-ephemeral-5").signer();
        let w5 = Arc::downgrade(&s5);
        let q5 = fava
            .subscribe(crate::Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([relay])
            .with_session(s5)
            .latest(|event| Some(event.id));
        assert_eq!(w5.strong_count(), 0);
        let sub5 = q5.start();
        assert_eq!(w5.strong_count(), 0);

        sub1.stop();
        sub2.stop();
        sub3.stop();
        sub4.stop();
        sub5.stop();
    }
}
