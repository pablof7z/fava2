//! Outbox routing from selected kind-10002 relay lists.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};

use fava::{Filter, ObservationChange, PreparedRouter, RouterContext, Subscription};
use fava_live::{Changes, Live, Value};
use fava_primitives::{
    Event, EventId, FilterSnapshot, KIND_RELAY_LIST, PublicKey, RelayUrl, SingleLetterTag, Tag,
};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork, recipients};
use lru::LruCache;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

const CAPACITY: usize = 1_000;
const RELAYS_PER_AUTHOR: usize = 2;

/// Routes through authors' selected NIP-65 relay lists.
///
/// Clones share one state, so the app asks `Fava::router::<OutboxRouter>()` after installing the
/// router.
#[derive(Clone)]
pub struct OutboxRouter {
    shared: Arc<Shared>,
}

/// Configuration for an [`OutboxRouter`], completed by [`build`](Self::build).
#[derive(Clone)]
#[must_use = "an outbox router is not prepared until `.build()`"]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct OutboxRouterBuilder {
    indexers: Vec<RelayUrl>,
    author_max_write_relays: Option<usize>,
}

impl OutboxRouterBuilder {
    /// Limits an author's write candidates for publications (`None`: every one, in the selected
    /// list's order). Applied before installation and before restored publication delivery starts.
    pub fn author_max_write_relays(mut self, max: Option<usize>) -> Self {
        self.author_max_write_relays = max;
        self
    }

    /// Completes the router recipe for [`FavaBuilder::routers`](fava::FavaBuilder::routers).
    pub fn build(self) -> PreparedRouter {
        let indexers = self.indexers;
        let author_max_write_relays = self.author_max_write_relays;
        PreparedRouter::new(move |ctx| {
            let router = OutboxRouter::with_capacity(ctx, CAPACITY, author_max_write_relays);
            for indexer in &indexers {
                router.add(indexer.clone());
            }
            router
        })
    }
}

impl OutboxRouter {
    /// Begins configuring an outbox router for [`FavaBuilder::routers`](fava::FavaBuilder::routers),
    /// asking `indexers` for authors' relay lists. `fava.router::<OutboxRouter>()` hands back the
    /// installed handle, and [`add`](Self::add), [`remove`](Self::remove), [`set`](Self::set) and
    /// [`set_author_max_write_relays`](Self::set_author_max_write_relays) change it later.
    ///
    /// The router uses the ordinary subscription consumer twice: first without relay work to hold
    /// selected relay lists, then with fixed indexers for unresolved authors. Neither
    /// subscription can invoke routing. Without indexers an unknown author stays unresolved until
    /// [`OutboxRouter::add`] gives one.
    pub fn builder(indexers: impl IntoIterator<Item = RelayUrl>) -> OutboxRouterBuilder {
        OutboxRouterBuilder {
            indexers: indexers.into_iter().collect(),
            author_max_write_relays: None,
        }
    }

    /// A router that evicts relay lists no open route names once it holds more than `capacity`.
    fn with_capacity(
        ctx: &RouterContext,
        capacity: usize,
        author_max_write_relays: Option<usize>,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                ctx: ctx.clone(),
                indexers: Value::new(BTreeSet::new()),
                author_max_write_relays: Mutex::new(author_max_write_relays),
                capacity,
                entries: Mutex::new(LruCache::unbounded()),
                changes: Value::new(0),
            }),
        }
    }

    /// Adds an indexer, a relay asked for authors' relay lists. Open routes gain what it
    /// finds, and authors still unresolved are asked of it too.
    pub fn add(&self, relay: RelayUrl) {
        self.change(|indexers| {
            indexers.insert(relay);
        });
    }

    /// Removes an indexer. It is no longer asked: its searches for unresolved authors end, and
    /// authors every remaining indexer has answered for conclude "none found". Routes already
    /// open keep the relays they gained from it (routes only grow); publications routed later
    /// do not go to it.
    pub fn remove(&self, relay: &RelayUrl) {
        self.change(|indexers| {
            indexers.remove(relay);
        });
    }

    /// Replaces the indexers: `add` for each new one and `remove` for each dropped one.
    pub fn set(&self, relays: impl IntoIterator<Item = RelayUrl>) {
        let replacement: BTreeSet<_> = relays.into_iter().collect();
        self.change(|indexers| *indexers = replacement);
    }

    /// The most write relays of an author a publication goes to, `None` for every one.
    pub fn author_max_write_relays(&self) -> Option<usize> {
        *self
            .shared
            .author_max_write_relays
            .lock()
            .expect("outbox limit poisoned")
    }

    /// Limits an author's write candidates for publications (`None`: every one, in the selected
    /// list's order). Open publication routes gain relays a larger limit allows; routes only
    /// grow, so a smaller limit affects only routes opened later.
    pub fn set_author_max_write_relays(&self, max: Option<usize>) {
        *self
            .shared
            .author_max_write_relays
            .lock()
            .expect("outbox limit poisoned") = max;
        self.shared.changed();
    }

    fn change(&self, edit: impl FnOnce(&mut BTreeSet<RelayUrl>)) {
        let mut asks = Vec::<(Arc<Lookup>, BTreeSet<PublicKey>)>::new();
        let (added, removed) = {
            let entries = self.shared.entries.lock().expect("outbox entries poisoned");
            let old = self.shared.indexers.snapshot().as_ref().clone();
            let mut new = old.clone();
            edit(&mut new);
            let added: Vec<_> = new.difference(&old).cloned().collect();
            let removed: Vec<_> = old.difference(&new).cloned().collect();
            if added.is_empty() && removed.is_empty() {
                return;
            }
            self.shared
                .indexers
                .set(new)
                .expect("outbox indexers are never closed");
            for (key, entry) in entries.iter() {
                if !matches!(entry.state, State::Pending) {
                    continue;
                }
                let Some(lookup) = entry.lookup.upgrade() else {
                    continue;
                };
                match asks.iter_mut().find(|(l, _)| Arc::ptr_eq(l, &lookup)) {
                    Some((_, keys)) => {
                        keys.insert(*key);
                    }
                    None => asks.push((lookup, BTreeSet::from([*key]))),
                }
            }
            (added, removed)
        };
        for (lookup, keys) in asks {
            for relay in &removed {
                lookup.forget(relay);
            }
            for relay in &added {
                lookup.search(relay.clone(), keys.clone());
            }
            lookup.conclude_if_answered();
        }
        self.shared.changed();
    }

    /// The indexers, live.
    pub fn relays(&self) -> Live<BTreeSet<RelayUrl>> {
        self.shared.indexers.live()
    }

    fn open_for(&self, wanted: &BTreeSet<PublicKey>) -> (Vec<Arc<Lookup>>, RoutePins) {
        let mut pins = RoutePins {
            shared: Arc::clone(&self.shared),
            keys: BTreeSet::new(),
        };
        let mut retained = Vec::new();
        if wanted.is_empty() {
            return (retained, pins);
        }

        let mut unknown = BTreeSet::new();
        let mut needs_lookup = BTreeSet::new();
        let early_evicted = {
            let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
            for key in wanted {
                if let Some(entry) = entries.get_mut(key) {
                    entry.active_routes += 1;
                    pins.keys.insert(*key);
                    if matches!(entry.state, State::Pending) {
                        if let Some(lookup) = entry.lookup.upgrade()
                            && !lookup.is_concluded()
                        {
                            push_unique(&mut retained, lookup);
                        } else {
                            needs_lookup.insert(*key);
                        }
                    }
                } else {
                    unknown.insert(*key);
                }
            }
            if unknown.is_empty() && needs_lookup.is_empty() {
                Some(evict_unused(&mut entries, self.shared.capacity))
            } else {
                None
            }
        };
        if let Some(evicted) = early_evicted {
            for held in evicted {
                held.abort();
            }
            return (retained, pins);
        }

        // Start cache-only subscriptions outside the `entries` mutex so `.start()` never runs
        // under `entries`.
        let mut started = Vec::with_capacity(unknown.len());
        for key in &unknown {
            let (send, changes) = mpsc::unbounded_channel();
            let held = self
                .shared
                .ctx
                .subscribe(Filter::new().kinds(KIND_RELAY_LIST).authors(*key))
                .use_relays(false)
                .on_change(move |change| {
                    let _ = send.send(change);
                })
                .start();
            started.push((*key, held, changes));
        }

        let mut unused_subs = Vec::new();
        let (new_lookup, search_relays, search_keys, evicted) = {
            let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
            for (key, held, mut changes) in started {
                if let Some(entry) = entries.get_mut(&key) {
                    // A concurrent `open_for` already inserted this key while the lock was free.
                    unused_subs.push(held);
                    entry.active_routes += 1;
                    pins.keys.insert(key);
                    if matches!(entry.state, State::Pending) {
                        if let Some(lookup) = entry.lookup.upgrade()
                            && !lookup.is_concluded()
                        {
                            push_unique(&mut retained, lookup);
                        } else {
                            needs_lookup.insert(key);
                        }
                    }
                    continue;
                }
                let mut entry = Entry {
                    state: State::Pending,
                    held: None,
                    lookup: Weak::new(),
                    active_routes: 1,
                };
                // Apply synchronous local cache backfill before deciding whether indexers are needed.
                while let Ok(change) = changes.try_recv() {
                    entry.apply(change);
                }
                let task = tokio::spawn(run_held(Arc::downgrade(&self.shared), key, held, changes))
                    .abort_handle();
                entry.held = Some(task);
                if matches!(entry.state, State::Pending) {
                    needs_lookup.insert(key);
                }
                entries.push(key, entry);
                pins.keys.insert(key);
            }

            // Re-check `needs_lookup` under `entries` in case another route resolved or attached a
            // live lookup while `entries` was unlocked above.
            let mut still_unknown = BTreeSet::new();
            for key in needs_lookup {
                if let Some(entry) = entries.peek(&key)
                    && matches!(entry.state, State::Pending)
                {
                    if let Some(lookup) = entry.lookup.upgrade()
                        && !lookup.is_concluded()
                    {
                        push_unique(&mut retained, lookup);
                    } else {
                        still_unknown.insert(key);
                    }
                }
            }

            let (new_lookup, search_relays, search_keys) = if still_unknown.is_empty() {
                (None, Vec::new(), BTreeSet::new())
            } else {
                let lookup = Arc::new(Lookup {
                    keys: still_unknown.clone(),
                    shared: Arc::clone(&self.shared),
                    searches: Mutex::new(Searches::default()),
                });
                for key in &still_unknown {
                    if let Some(entry) = entries.peek_mut(key) {
                        entry.lookup = Arc::downgrade(&lookup);
                    }
                }
                // Snapshot indexers under `entries` after installing `entry.lookup` so concurrent
                // `OutboxRouter::change` sees either the old or new lookup cleanly.
                let indexers: Vec<RelayUrl> =
                    self.shared.indexers.snapshot().iter().cloned().collect();
                (Some(lookup), indexers, still_unknown)
            };

            // Evicts only after every new key is pinned: a route naming more keys than the
            // capacity keeps them all.
            let evicted = evict_unused(&mut entries, self.shared.capacity);
            (new_lookup, search_relays, search_keys, evicted)
        };

        drop(unused_subs);
        for held in evicted {
            held.abort();
        }
        if let Some(lookup) = new_lookup {
            for indexer in search_relays {
                lookup.search(indexer, search_keys.clone());
            }
            retained.push(lookup);
        }
        self.shared.changed();
        (retained, pins)
    }
}

fn push_unique(lookups: &mut Vec<Arc<Lookup>>, lookup: Arc<Lookup>) {
    if !lookups
        .iter()
        .any(|existing| Arc::ptr_eq(existing, &lookup))
    {
        lookups.push(lookup);
    }
}

impl Router for OutboxRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let wanted = pubkeys(request);
        let (lookups, _pins) = self.open_for(&wanted);
        Box::new(OutboxWork {
            shared: Arc::clone(&self.shared),
            request: request.clone(),
            _pins,
            lookups,
            picked: Mutex::new(vec![
                BTreeMap::new();
                request.as_read().map_or(1, |read| read.filters().len())
            ]),
        })
    }
}

/// Decrements `Entry::active_routes` for every key a route opened when the route drops.
struct RoutePins {
    shared: Arc<Shared>,
    keys: BTreeSet<PublicKey>,
}

impl Drop for RoutePins {
    fn drop(&mut self) {
        if self.keys.is_empty() {
            return;
        }
        let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
        for key in &self.keys {
            if let Some(entry) = entries.peek_mut(key) {
                entry.active_routes = entry.active_routes.saturating_sub(1);
            }
        }
    }
}

struct Shared {
    ctx: RouterContext,
    indexers: Value<BTreeSet<RelayUrl>>,
    author_max_write_relays: Mutex<Option<usize>>,
    capacity: usize,
    entries: Mutex<LruCache<PublicKey, Entry>>,
    changes: Value<u64>,
}

/// Pops the least recently read entries beyond `capacity` that no open route names, and returns
/// their held tasks. An entry with active routes or a live lookup is named by an open route:
/// evicting it would strand that route or drop a key it needs, so those stay over capacity.
fn evict_unused(entries: &mut LruCache<PublicKey, Entry>, capacity: usize) -> Vec<AbortHandle> {
    let excess = entries.len().saturating_sub(capacity);
    if excess == 0 {
        return Vec::new();
    }
    let evictable: Vec<PublicKey> = entries
        .iter()
        .rev()
        .filter(|(_, entry)| entry.active_routes == 0 && entry.lookup.strong_count() == 0)
        .take(excess)
        .map(|(key, _)| *key)
        .collect();
    evictable
        .iter()
        .filter_map(|key| entries.pop(key)?.held)
        .collect()
}

impl Drop for Shared {
    /// Aborts every held per-author task. `run_held` only holds a `Weak<Shared>`
    /// (see its definition), so nothing it spawned keeps `Shared` itself alive;
    /// this is ordinary cleanup of the abort handles `Shared` already tracks,
    /// run once when the last strong `Shared` handle drops.
    fn drop(&mut self) {
        let mut held = Vec::new();
        let mut entries = self.entries.lock().expect("outbox entries poisoned");
        while let Some((_, entry)) = entries.pop_lru() {
            if let Some(task) = entry.held {
                held.push(task);
            }
        }
        drop(entries);
        for task in held {
            task.abort();
        }
    }
}

impl Shared {
    fn changed(&self) {
        self.changes
            .set(self.changes.snapshot().wrapping_add(1))
            .expect("outbox changes are open");
    }

    fn apply(&self, key: PublicKey, change: ObservationChange) {
        let changed = {
            let mut entries = self.entries.lock().expect("outbox entries poisoned");
            let Some(entry) = entries.get_mut(&key) else {
                return;
            };
            entry.apply(change)
        };
        if changed {
            self.changed();
        }
    }

    fn no_list(&self, key: PublicKey, lookup: *const Lookup) {
        let changed = {
            let mut entries = self.entries.lock().expect("outbox entries poisoned");
            let Some(entry) = entries.get_mut(&key) else {
                return;
            };
            if !matches!(entry.state, State::Pending)
                || !std::ptr::eq(entry.lookup.as_ptr(), lookup)
            {
                false
            } else {
                entry.state = State::NoList;
                true
            }
        };
        if changed {
            self.changed();
        }
    }
}

struct Lookup {
    keys: BTreeSet<PublicKey>,
    shared: Arc<Shared>,
    searches: Mutex<Searches>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IndexerAnswer {
    Eose,
    Closed,
}

/// One lookup's questions to the indexers: a fixed-relay subscription per indexer, each
/// indexer's settlement outcome, and whether every current indexer has answered.
#[derive(Default)]
struct Searches {
    subscriptions: Vec<(RelayUrl, Subscription)>,
    answers: BTreeMap<RelayUrl, IndexerAnswer>,
    concluded: bool,
}

impl Lookup {
    fn is_concluded(&self) -> bool {
        self.searches
            .lock()
            .expect("outbox searches poisoned")
            .concluded
    }

    /// Asks `relay` alone, through an unrouted subscription, for the relay lists of `keys`.
    fn search(self: &Arc<Self>, relay: RelayUrl, keys: BTreeSet<PublicKey>) {
        {
            let mut searches = self.searches.lock().expect("outbox searches poisoned");
            if !self.shared.indexers.snapshot().contains(&relay)
                || searches
                    .subscriptions
                    .iter()
                    .any(|(searched, _)| searched == &relay)
            {
                return;
            }
            searches.concluded = false;
        }
        let (on_eose, on_closed) = (Arc::downgrade(self), Arc::downgrade(self));
        let subscription = self
            .shared
            .ctx
            .subscribe(Filter::new().kinds(KIND_RELAY_LIST).authors(keys))
            .only_on_relays([relay.clone()])
            .on_eose(move |_, relay| answered(&on_eose, relay, IndexerAnswer::Eose))
            .on_closed(move |_, relay, _| answered(&on_closed, relay, IndexerAnswer::Closed))
            .start();
        let duplicate_or_removed = {
            let mut searches = self.searches.lock().expect("outbox searches poisoned");
            if !self.shared.indexers.snapshot().contains(&relay)
                || searches
                    .subscriptions
                    .iter()
                    .any(|(searched, _)| searched == &relay)
            {
                Some(subscription)
            } else {
                searches.subscriptions.push((relay, subscription));
                None
            }
        };
        drop(duplicate_or_removed);
    }

    /// Ends the search of `relay`, an indexer no longer asked.
    fn forget(&self, relay: &RelayUrl) {
        let ended = {
            let mut searches = self.searches.lock().expect("outbox searches poisoned");
            searches.answers.remove(relay);
            let (ended, kept) = std::mem::take(&mut searches.subscriptions)
                .into_iter()
                .partition(|(searched, _)| searched == relay);
            searches.subscriptions = kept;
            ended
        };
        drop(ended);
    }

    /// Concludes the lookup once every current indexer has answered; never with no indexers.
    /// Records `State::NoList` only when every current indexer answered with `EOSE`; a `CLOSED`
    /// settlement still finishes routes holding this lookup while leaving pending keys retryable.
    fn conclude_if_answered(&self) {
        let all_eose = {
            let mut searches = self.searches.lock().expect("outbox searches poisoned");
            let indexers = self.shared.indexers.snapshot();
            if indexers.is_empty()
                || !indexers
                    .iter()
                    .all(|indexer| searches.answers.contains_key(indexer))
            {
                searches.concluded = false;
                return;
            }
            searches.concluded = true;
            indexers
                .iter()
                .all(|indexer| searches.answers.get(indexer) == Some(&IndexerAnswer::Eose))
        };
        if all_eose {
            let lookup_ptr = self as *const Lookup;
            for key in &self.keys {
                self.shared.no_list(*key, lookup_ptr);
            }
        } else {
            self.shared.changed();
        }
    }
}

impl Drop for Lookup {
    fn drop(&mut self) {
        let mut removed = Vec::new();
        {
            let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
            for key in &self.keys {
                let pending = entries.peek(key).is_some_and(|entry| {
                    matches!(entry.state, State::Pending)
                        && entry.active_routes == 0
                        && entry.lookup.strong_count() == 0
                });
                if pending
                    && let Some(entry) = entries.pop(key)
                    && let Some(held) = entry.held
                {
                    removed.push(held);
                }
            }
        }
        for held in removed {
            held.abort();
        }
        if !self.keys.is_empty() {
            self.shared.changed();
        }
    }
}

struct Entry {
    state: State,
    held: Option<AbortHandle>,
    lookup: Weak<Lookup>,
    /// Number of currently open `OutboxWork` instances referencing this key.
    active_routes: usize,
}

impl Entry {
    fn apply(&mut self, change: ObservationChange) -> bool {
        let mut changed = false;
        for id in change.removed {
            if matches!(&self.state, State::List(list) if list.id == id) {
                self.state = State::NoList;
                changed = true;
            }
        }
        for event in change.added_or_updated {
            if !matches!(&self.state, State::List(list) if list.id == event.id) {
                self.state = State::List(Arc::new(RelayList::parse(&event)));
                changed = true;
            }
        }
        changed
    }
}

enum State {
    Pending,
    List(Arc<RelayList>),
    NoList,
}

/// Holds only a `Weak<Shared>` so this long-lived task never pins `Shared` once the owning
/// `OutboxRouter` (and every open route/lookup) drops. `Shared`'s own `Drop` aborts this task via
/// its tracked `AbortHandle`; the `Weak` upgrade below guards against the brief window where that
/// abort race loses.
async fn run_held(
    shared: Weak<Shared>,
    key: PublicKey,
    _subscription: Subscription,
    mut changes: mpsc::UnboundedReceiver<ObservationChange>,
) {
    while let Some(change) = changes.recv().await {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.apply(key, change);
    }
}

/// Records how `relay` settled the lookup (`Eose` overrides an earlier `Closed`; `Closed` never
/// downgrades `Eose`).
fn answered(lookup: &Weak<Lookup>, relay: &RelayUrl, answer: IndexerAnswer) {
    let Some(lookup) = lookup.upgrade() else {
        return;
    };
    {
        let mut searches = lookup.searches.lock().expect("outbox searches poisoned");
        match answer {
            IndexerAnswer::Eose => {
                searches.answers.insert(relay.clone(), IndexerAnswer::Eose);
            }
            IndexerAnswer::Closed => {
                searches
                    .answers
                    .entry(relay.clone())
                    .or_insert(IndexerAnswer::Closed);
            }
        }
    }
    lookup.conclude_if_answered();
}

struct OutboxWork {
    shared: Arc<Shared>,
    request: RouteRequest,
    // Dropped before `lookups` so `Entry::active_routes` decrements before `Lookup::drop` checks it.
    _pins: RoutePins,
    lookups: Vec<Arc<Lookup>>,
    picked: Mutex<Vec<BTreeMap<RelayUrl, BTreeSet<PublicKey>>>>,
}

impl RouterWork for OutboxWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
        let finished = pubkeys(&self.request).iter().all(|key| {
            entries.peek(key).is_some_and(|entry| {
                !matches!(entry.state, State::Pending)
                    || self
                        .lookups
                        .iter()
                        .any(|lookup| lookup.keys.contains(key) && lookup.is_concluded())
            })
        });
        let mut destinations = Vec::new();
        match &self.request {
            RouteRequest::Read(read) => {
                let mut picked = self.picked.lock().expect("outbox picks poisoned");
                for (filter, picked) in read.filters().iter().zip(picked.iter_mut()) {
                    let (basis, keys) = basis(filter);
                    let candidates = keys
                        .into_iter()
                        .filter_map(|key| {
                            list(&mut entries, key).map(|list| {
                                (
                                    key,
                                    match basis {
                                        Basis::Authors => list.write.clone(),
                                        Basis::Tagged => list.read.clone(),
                                    },
                                )
                            })
                        })
                        .collect();
                    pick_relays(picked, &candidates);
                    for (relay, served) in picked.iter() {
                        destinations.push(Destination {
                            relay: relay.clone(),
                            filters: vec![narrow(filter, basis, served)],
                            covers: served.clone(),
                        });
                    }
                }
            }
            RouteRequest::Publication(event) => {
                let mut covers = BTreeMap::<RelayUrl, BTreeSet<PublicKey>>::new();
                if let Some(author) = list(&mut entries, event.pubkey) {
                    let max = *self
                        .shared
                        .author_max_write_relays
                        .lock()
                        .expect("outbox limit poisoned");
                    for relay in writes(&author, max) {
                        covers.entry(relay).or_default().insert(event.pubkey);
                    }
                }
                let candidates = recipients(event)
                    .into_iter()
                    .filter_map(|key| list(&mut entries, key).map(|list| (key, list.read.clone())))
                    .collect();
                let mut picked = self.picked.lock().expect("outbox picks poisoned");
                pick_relays(&mut picked[0], &candidates);
                for (relay, served) in &picked[0] {
                    covers.entry(relay.clone()).or_default().extend(served);
                }
                if goes_to_indexers(event.kind) {
                    for indexer in self.shared.indexers.snapshot().iter() {
                        covers.entry(indexer.clone()).or_default();
                    }
                }
                destinations.extend(covers.into_iter().map(|(relay, covers)| Destination {
                    relay,
                    filters: Vec::new(),
                    covers,
                }));
            }
        }
        RouterObservation {
            destinations,
            finished,
        }
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.shared.changes.live().changes())
    }
}

fn list(entries: &mut LruCache<PublicKey, Entry>, key: PublicKey) -> Option<Arc<RelayList>> {
    match &entries.get(&key)?.state {
        State::List(list) => Some(Arc::clone(list)),
        _ => None,
    }
}

fn writes(list: &RelayList, maximum: Option<usize>) -> Vec<RelayUrl> {
    maximum.map_or_else(
        || list.write.clone(),
        |maximum| list.write.iter().take(maximum).cloned().collect(),
    )
}

fn pubkeys(request: &RouteRequest) -> BTreeSet<PublicKey> {
    match request {
        RouteRequest::Read(read) => read
            .filters()
            .iter()
            .flat_map(|filter| basis(filter).1)
            .collect(),
        RouteRequest::Publication(event) => recipients(event)
            .into_iter()
            .chain([event.pubkey])
            .collect(),
    }
}

#[derive(Clone, Copy)]
enum Basis {
    Authors,
    Tagged,
}

fn basis(filter: &FilterSnapshot) -> (Basis, BTreeSet<PublicKey>) {
    if let Some(authors) = &filter.authors {
        return (Basis::Authors, authors.clone());
    }
    (
        Basis::Tagged,
        filter
            .generic_tags
            .get(&SingleLetterTag::LOWERCASE_P)
            .into_iter()
            .flatten()
            .filter_map(|value| PublicKey::from_hex(value).ok())
            .collect(),
    )
}

fn narrow(filter: &FilterSnapshot, basis: Basis, served: &BTreeSet<PublicKey>) -> FilterSnapshot {
    let mut narrowed = filter.clone();
    match basis {
        Basis::Authors => narrowed.authors = Some(served.clone()),
        Basis::Tagged => {
            narrowed.generic_tags.insert(
                SingleLetterTag::LOWERCASE_P,
                served.iter().map(PublicKey::to_hex).collect(),
            );
        }
    }
    narrowed
}

fn pick_relays(
    picked: &mut BTreeMap<RelayUrl, BTreeSet<PublicKey>>,
    candidates: &BTreeMap<PublicKey, Vec<RelayUrl>>,
) {
    loop {
        let mut serves = BTreeMap::<&RelayUrl, BTreeSet<PublicKey>>::new();
        for (author, relays) in candidates {
            if picked
                .iter()
                .filter(|(relay, authors)| authors.contains(author) && relays.contains(relay))
                .count()
                >= RELAYS_PER_AUTHOR
            {
                continue;
            }
            for relay in relays {
                if !picked
                    .get(relay)
                    .is_some_and(|authors| authors.contains(author))
                {
                    serves.entry(relay).or_default().insert(*author);
                }
            }
        }
        let Some((relay, authors)) = serves
            .into_iter()
            .max_by(|(a, x), (b, y)| x.len().cmp(&y.len()).then_with(|| b.cmp(a)))
        else {
            return;
        };
        picked.entry(relay.clone()).or_default().extend(authors);
    }
}

fn goes_to_indexers(kind: u16) -> bool {
    matches!(kind, 0 | 3 | 10_000..=19_999)
}

struct RelayList {
    id: EventId,
    read: Vec<RelayUrl>,
    write: Vec<RelayUrl>,
}
impl RelayList {
    fn parse(record: &Event) -> Self {
        let mut list = Self {
            id: record.id,
            read: Vec::new(),
            write: Vec::new(),
        };
        for (relay, marker) in record.tags.iter().filter_map(nip65_relay) {
            if marker != Marker::Write && !list.read.contains(&relay) {
                list.read.push(relay.clone());
            }
            if marker != Marker::Read && !list.write.contains(&relay) {
                list.write.push(relay);
            }
        }
        list
    }
}

/// How a NIP-65 `r` tag marks its relay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Marker {
    Both,
    Read,
    Write,
}

/// Reads one NIP-65 relay-list tag. Tags that are not `r`, whose first value is not a relay URL,
/// or whose marker is anything but `read` or `write` are skipped.
fn nip65_relay(tag: &Tag) -> Option<(RelayUrl, Marker)> {
    let [name, url, rest @ ..] = tag.as_slice() else {
        return None;
    };
    if name != "r" {
        return None;
    }
    let relay = RelayUrl::parse(url).ok()?;
    let marker = match rest.first().map(String::as_str) {
        None => Marker::Both,
        Some("read") => Marker::Read,
        Some("write") => Marker::Write,
        Some(_) => return None,
    };
    Some((relay, marker))
}

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use fava::Fava;
    use fava_event_builder::EventBuilder;
    use fava_primitives::{Event, KIND_COMMENT, KIND_CONTACT_LIST, KIND_TEXT_NOTE, Timestamp};
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay_pools::FavaRelayPools;
    use fava_routing::{FavaRouting, Routers};
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    #[derive(Default)]
    struct MemoryPublications;
    impl PublicationStore for MemoryPublications {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(Vec::new())
        }
        fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
            Ok(())
        }
    }

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    fn r_tag(values: &[&str]) -> Tag {
        Tag::parse(values.iter().copied()).unwrap()
    }

    #[test]
    fn nip65_tag_without_marker_is_read_and_write() {
        let tag = r_tag(&["r", "wss://a.example"]);
        assert_eq!(nip65_relay(&tag), Some((relay("a"), Marker::Both)));
    }

    #[test]
    fn nip65_tag_read_marker_is_read_only() {
        let tag = r_tag(&["r", "wss://a.example", "read"]);
        assert_eq!(nip65_relay(&tag), Some((relay("a"), Marker::Read)));
    }

    #[test]
    fn nip65_tag_write_marker_is_write_only() {
        let tag = r_tag(&["r", "wss://a.example", "write"]);
        assert_eq!(nip65_relay(&tag), Some((relay("a"), Marker::Write)));
    }

    #[test]
    fn nip65_tag_with_unknown_marker_is_skipped() {
        assert_eq!(nip65_relay(&r_tag(&["r", "wss://a.example", "both"])), None);
    }

    #[test]
    fn nip65_tag_with_empty_marker_is_skipped() {
        assert_eq!(nip65_relay(&r_tag(&["r", "wss://a.example", ""])), None);
    }

    #[test]
    fn nip65_tag_with_bad_url_is_skipped() {
        assert_eq!(nip65_relay(&r_tag(&["r", "not a url"])), None);
    }

    #[test]
    fn nip65_ignores_tags_that_are_not_r() {
        assert_eq!(nip65_relay(&r_tag(&["p", "wss://a.example"])), None);
        assert_eq!(nip65_relay(&r_tag(&["R", "wss://a.example"])), None);
    }

    async fn relay_list(author: &TestAccount, writes: &[&str]) -> Event {
        let mut event = EventBuilder::new()
            .kind(KIND_RELAY_LIST)
            .created_at(Timestamp::from_secs(1));
        for write in writes {
            event = event.tag(Tag::parse(["r", relay(write).as_str(), "write"]).unwrap());
        }
        author
            .sign(event.finalize(author.public_key()).unwrap())
            .await
    }

    #[derive(Clone, Copy)]
    enum RouteKind {
        Publication,
        Read,
    }

    async fn route_with(kind: RouteKind) -> BTreeSet<RelayUrl> {
        route_with_limit_set(None, kind).await
    }

    /// Like `route_with`, then sets the author write limit at runtime, before routing.
    async fn route_with_limit_set(
        set_limit: Option<Option<usize>>,
        kind: RouteKind,
    ) -> BTreeSet<RelayUrl> {
        let transport = MockTransport::new();
        let author = TestAccount::new("author");
        transport
            .relay(&relay("indexer"))
            .store([relay_list(&author, &["one", "two", "three"]).await]);
        let fava = Fava::builder(
            MemoryPublications,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .routers([OutboxRouter::builder([relay("indexer")]).build()])
        .build()
        .unwrap();
        let routing = FavaRouting::new();
        let outbox = fava.router::<OutboxRouter>().unwrap();
        if let Some(limit) = set_limit {
            outbox.set_author_max_write_relays(limit);
            assert_eq!(outbox.author_max_write_relays(), limit);
        }
        routing.install(Routers::new().with(outbox));

        let route = routing.route(match kind {
            RouteKind::Publication => {
                let publication = EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("outbox")
                    .created_at(Timestamp::from_secs(2))
                    .finalize(author.public_key())
                    .unwrap();
                RouteRequest::publication(publication)
            }
            RouteKind::Read => RouteRequest::read([FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .author(author.public_key())]),
        });
        wait_for_reqs(&transport, 1).await;
        assert_eq!(
            transport.reqs()[0].2,
            vec![
                FilterSnapshot::new()
                    .kind(KIND_RELAY_LIST)
                    .author(author.public_key())
            ]
        );
        assert_eq!(transport.reqs()[0].0, relay("indexer"));

        let mut state = route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let relays: BTreeSet<RelayUrl> = state
                    .snapshot()
                    .destinations()
                    .iter()
                    .map(|destination| destination.relay().clone())
                    .collect();
                if !relays.is_empty() {
                    return relays;
                }
                state.changed().await.unwrap();
            }
        })
        .await
        .expect("outbox route updates from ordinary subscription")
    }

    #[tokio::test]
    async fn an_added_indexer_is_asked_for_authors_still_unresolved() {
        let (_fava, outbox, transport) = offline_outbox(CAPACITY);
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));
        let author = TestAccount::new("author");
        let route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]));
        assert!(outbox.relays().snapshot().is_empty());
        assert!(transport.sent().is_empty());
        assert!(!route.snapshot().finished());

        outbox.add(relay("indexer"));
        assert_eq!(
            outbox.relays().snapshot().as_ref(),
            &BTreeSet::from([relay("indexer")])
        );
        wait_for_reqs(&transport, 1).await;
        assert_eq!(transport.reqs()[0].0, relay("indexer"));
    }

    async fn wait_for_reqs(transport: &MockTransport, count: usize) {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while transport.reqs().len() < count {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the indexer is asked");
    }

    #[tokio::test]
    async fn an_indexer_closing_the_request_finishes_the_lookup_without_a_list() {
        let (_fava, outbox, transport) = offline_outbox(CAPACITY);
        // Every relay answers a REQ with CLOSED.
        transport.refuse(true);
        outbox.add(relay("indexer"));
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox));
        let author = TestAccount::new("author");
        let route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]));

        let mut state = route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state.snapshot().finished() {
                state.changed().await.unwrap();
            }
        })
        .await
        .expect("a closed indexer request ends the lookup");
        assert!(state.snapshot().destinations().is_empty());
    }

    #[tokio::test]
    async fn default_uses_every_author_write_relay() {
        assert_eq!(
            route_with(RouteKind::Publication).await,
            BTreeSet::from([relay("one"), relay("two"), relay("three")])
        );
    }

    #[tokio::test]
    async fn removing_selected_list_retains_interest_for_later_replacement() {
        let author = TestAccount::new("author");
        let previous = relay_list(&author, &["old"]).await;
        let replacement = relay_list(&author, &["new"]).await;
        let held = tokio::spawn(std::future::pending::<()>());
        let mut entry = Entry {
            state: State::Pending,
            held: Some(held.abort_handle()),
            lookup: Weak::new(),
            active_routes: 0,
        };

        assert!(entry.apply(change(Some(previous.clone()), None)));
        assert!(entry.apply(change(None, Some(previous.id))));
        assert!(matches!(entry.state, State::NoList));
        assert!(!entry.held.as_ref().unwrap().is_finished());

        assert!(entry.apply(change(Some(replacement.clone()), None)));
        let State::List(selected) = &entry.state else {
            panic!("later addition supplies the relay list");
        };
        assert_eq!(selected.id, replacement.id);
        assert_eq!(selected.write, [relay("new")]);
        assert!(!entry.apply(change(None, Some(previous.id))));
        held.abort();
    }

    #[tokio::test]
    async fn replacement_in_one_change_never_leaves_no_list() {
        let author = TestAccount::new("author");
        let previous = relay_list(&author, &["old"]).await;
        let replacement = relay_list(&author, &["new"]).await;
        let mut entry = Entry {
            state: State::Pending,
            held: None,
            lookup: Weak::new(),
            active_routes: 0,
        };
        assert!(entry.apply(change(Some(previous.clone()), None)));
        assert!(entry.apply(change(Some(replacement.clone()), Some(previous.id))));
        let State::List(selected) = &entry.state else {
            panic!("the replacement is the list");
        };
        assert_eq!(selected.id, replacement.id);
    }

    fn change(added: Option<Event>, removed: Option<EventId>) -> ObservationChange {
        ObservationChange {
            added_or_updated: added.into_iter().map(Arc::new).collect(),
            removed: removed.into_iter().collect(),
        }
    }

    #[tokio::test]
    async fn the_maximum_can_be_set_at_runtime() {
        assert_eq!(
            route_with_limit_set(Some(Some(2)), RouteKind::Publication).await,
            BTreeSet::from([relay("one"), relay("two")])
        );
        assert_eq!(
            route_with_limit_set(Some(None), RouteKind::Publication).await,
            BTreeSet::from([relay("one"), relay("two"), relay("three")])
        );
    }

    fn offline_outbox(capacity: usize) -> (fava::Fava, OutboxRouter, MockTransport) {
        let transport = MockTransport::new();
        let fava = fava::Fava::builder(
            MemoryPublications,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .routers([PreparedRouter::new(move |ctx| {
            OutboxRouter::with_capacity(ctx, capacity, None)
        })])
        .build()
        .unwrap();
        let outbox = fava.router::<OutboxRouter>().unwrap();
        (fava, outbox, transport)
    }

    /// The authors a read work's destinations cover.
    fn covered(work: &dyn RouterWork) -> BTreeSet<PublicKey> {
        work.routes(&[])
            .destinations
            .into_iter()
            .flat_map(|destination| destination.covers)
            .collect()
    }

    #[tokio::test]
    async fn a_route_naming_more_keys_than_the_capacity_keeps_every_key_for_the_next_route() {
        let (_fava, outbox, _pending) = offline_outbox(2);
        let authors: Vec<_> = (0..3)
            .map(|i| TestAccount::new(&format!("capacity-{i}")))
            .collect();
        let keys: Vec<_> = authors.iter().map(TestAccount::public_key).collect();
        let read = |keys: &[PublicKey]| {
            RouteRequest::read([FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .authors(keys.iter().copied())])
        };
        let before = outbox.open(&read(&keys[..2]));
        for author in &authors[..2] {
            let list = relay_list(author, &["one"]).await;
            outbox
                .shared
                .apply(author.public_key(), change(Some(list), None));
        }
        assert_eq!(
            covered(before.as_ref()),
            keys[..2].iter().copied().collect()
        );

        // A follow is added: the new route names three keys, one more than the capacity, while
        // the route it replaces is still open.
        let after = outbox.open(&read(&keys));
        let list = relay_list(&authors[2], &["one"]).await;
        outbox.shared.apply(keys[2], change(Some(list), None));
        drop(before);

        assert_eq!(covered(after.as_ref()), keys.iter().copied().collect());
        // Once no route names them, the cache shrinks back to its capacity on the next lookup.
        drop(after);
        let other = TestAccount::new("capacity-other").public_key();
        let _last = outbox.open(&read(&[other]));
        assert_eq!(outbox.shared.entries.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn remove_and_set_change_the_indexers() {
        let (_fava, outbox, _pending) = offline_outbox(CAPACITY);
        outbox.set([relay("a"), relay("b")]);
        assert_eq!(
            outbox.relays().snapshot().as_ref(),
            &BTreeSet::from([relay("a"), relay("b")])
        );
        outbox.remove(&relay("a"));
        assert_eq!(
            outbox.relays().snapshot().as_ref(),
            &BTreeSet::from([relay("b")])
        );
        outbox.set([relay("c")]);
        assert_eq!(
            outbox.relays().snapshot().as_ref(),
            &BTreeSet::from([relay("c")])
        );
    }

    #[tokio::test]
    async fn removing_the_indexer_still_unanswered_concludes_the_lookup() {
        let transport = MockTransport::new();
        // "a" answers by closing its request; "b" never answers.
        transport.relay(&relay("a")).refuse(true);
        transport.relay(&relay("b")).silent(true);
        let fava = fava::Fava::builder(
            MemoryPublications,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .routers([OutboxRouter::builder([relay("a"), relay("b")]).build()])
        .build()
        .unwrap();
        let outbox = fava.router::<OutboxRouter>().unwrap();
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));
        let author = TestAccount::new("author");
        let route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]));

        // Both indexers are asked; only "a" answers, by closing its request.
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while transport.reqs().len() < 2 {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("both indexers are asked");
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(!route.snapshot().finished(), "b has not answered");

        outbox.remove(&relay("b"));
        let mut state = route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state.snapshot().finished() {
                state.changed().await.unwrap();
            }
        })
        .await
        .expect("every remaining indexer answered");
    }

    #[tokio::test]
    async fn author_write_limit_does_not_cap_read_author_routing() {
        let default = route_with_limit_set(None, RouteKind::Read).await;
        let limited = route_with_limit_set(Some(Some(1)), RouteKind::Read).await;

        assert_eq!(limited, default);
        assert_eq!(limited.len(), RELAYS_PER_AUTHOR);
    }

    #[tokio::test]
    async fn builder_author_max_write_relays_applies_before_restored_publication_delivery_starts() {
        #[derive(Clone, Default)]
        struct SharedPublications(Arc<Mutex<Vec<PublicationRecord>>>);
        impl PublicationStore for SharedPublications {
            fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
                Ok(self.0.lock().unwrap().clone())
            }
            fn save(&self, record: &PublicationRecord) -> Result<(), StoreFailure> {
                let mut records = self.0.lock().unwrap();
                records.retain(|existing| existing.id != record.id);
                records.push(record.clone());
                Ok(())
            }
        }

        let author = TestAccount::new("author");
        let note = author.note("restored with cap", 2).await;
        let store = SharedPublications::default();
        let make_cache = || {
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            ))
        };

        struct PendingRouter;
        impl Router for PendingRouter {
            fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
                struct Work;
                impl RouterWork for Work {
                    fn routes(&self, _: &[Destination]) -> RouterObservation {
                        RouterObservation {
                            destinations: Vec::new(),
                            finished: false,
                        }
                    }
                }
                Box::new(Work)
            }
        }

        // Persist an unfinished routed publication before restarting with OutboxRouter.
        let initial = Fava::builder(
            store.clone(),
            make_cache(),
            FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .routers([fava::PreparedRouter::new(|_| PendingRouter)])
        .build()
        .unwrap();
        let id = initial.publish(note.clone()).start().unwrap();
        drop(initial);

        // Restart with OutboxRouter capped to 1 author write relay before delivery begins.
        let transport = MockTransport::new();
        transport
            .relay(&relay("indexer"))
            .store([relay_list(&author, &["one", "two", "three"]).await]);

        let restarted = Fava::builder(
            store,
            make_cache(),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .routers([OutboxRouter::builder([relay("indexer")])
            .author_max_write_relays(Some(1))
            .build()])
        .build()
        .unwrap();

        assert_eq!(
            restarted
                .router::<OutboxRouter>()
                .unwrap()
                .author_max_write_relays(),
            Some(1)
        );

        let mut progress = restarted.publication(id).expect("restored publication");
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while !progress
                .snapshot()
                .record
                .accepted_relays()
                .contains(&relay("one"))
            {
                progress.changed().await.unwrap();
            }
        })
        .await
        .expect("restored publication delivered to first write relay");

        // Give any spurious deliveries a moment; only `one` should ever receive the note.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(
            progress.snapshot().record.accepted_relays(),
            BTreeSet::from([relay("one")])
        );
        assert!(
            progress
                .snapshot()
                .record
                .targets
                .eq(&BTreeSet::from([relay("one")]))
        );
    }

    #[tokio::test]
    async fn dropping_fava_drops_outbox_shared_synchronously_and_releases_event_cache() {
        let transport = MockTransport::new();
        let author = TestAccount::new("teardown-author");
        transport
            .relay(&relay("indexer"))
            .store([relay_list(&author, &["one", "two"]).await]);

        let cache = Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        ));
        let weak_cache = Arc::downgrade(&cache);

        let fava = fava::Fava::builder(
            MemoryPublications,
            cache as Arc<dyn fava_event_store::EventCache>,
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .auth_policies([fava::AcceptUserRelays::prepare()])
        .routers([OutboxRouter::builder([relay("indexer")]).build()])
        .build()
        .unwrap();

        let weak_shared = {
            let outbox = fava.router::<OutboxRouter>().unwrap();
            Arc::downgrade(&outbox.shared)
        };

        let sub = fava
            .subscribe(
                Filter::new()
                    .kinds(KIND_TEXT_NOTE)
                    .authors(author.public_key()),
            )
            .start();
        wait_for_reqs(&transport, 1).await;
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                if sub
                    .requests()
                    .snapshot()
                    .iter()
                    .any(|r| r.relay.url() == &relay("one"))
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("outbox routed to author's relay");

        sub.stop();
        drop(sub);
        // Let the stopped subscription's aborted refilter task drop its Route and FavaRouting
        // handles before dropping Fava so Fava is the sole remaining owner of OutboxRouter.
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while Arc::strong_count(&weak_shared.upgrade().expect("fava still owns outbox")) > 2 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("stopped subscription's refilter task released its route");
        drop(fava);

        assert!(
            weak_shared.upgrade().is_none(),
            "OutboxRouter::Shared must drop synchronously on drop(fava)"
        );

        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while weak_cache.upgrade().is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("EventCache and FavaEvents worker thread release after aborted held tasks exit");
    }

    #[tokio::test]
    async fn orphaned_outbox_handle_does_not_panic_and_releases_cleanly_on_drop() {
        let transport = MockTransport::new();
        let cache = Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        ));
        let weak_cache = Arc::downgrade(&cache);

        let fava = fava::Fava::builder(
            MemoryPublications,
            cache as Arc<dyn fava_event_store::EventCache>,
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .routers([OutboxRouter::builder([relay("indexer")]).build()])
        .build()
        .unwrap();

        let orphaned = fava.router::<OutboxRouter>().unwrap();
        let weak_shared = Arc::downgrade(&orphaned.shared);
        drop(fava);

        // Calling `add` and `open` on an OutboxRouter handle after Fava drops does not panic.
        orphaned.add(relay("extra"));
        let author = TestAccount::new("orphan-author");
        let work = orphaned.open(&RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]));
        let _ = work.routes(&[]);
        drop(work);
        drop(orphaned);

        assert!(
            weak_shared.upgrade().is_none(),
            "OutboxRouter::Shared must drop once the last OutboxRouter handle drops"
        );
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while weak_cache.upgrade().is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("EventCache releases after orphaned OutboxRouter handle drops");
    }

    async fn read_relay_list(author: &TestAccount, reads: &[&str]) -> Event {
        let mut event = EventBuilder::new()
            .kind(KIND_RELAY_LIST)
            .created_at(Timestamp::from_secs(1));
        for read in reads {
            event = event.tag(Tag::parse(["r", relay(read).as_str(), "read"]).unwrap());
        }
        author
            .sign(event.finalize(author.public_key()).unwrap())
            .await
    }

    #[tokio::test]
    async fn list_kinds_and_five_p_tag_publications_spawn_zero_recipient_lookups() {
        let author = TestAccount::new("author");
        let tagged: Vec<_> = (0..5)
            .map(|i| TestAccount::new(&format!("tagged-{i}")))
            .collect();

        let cases = [
            (
                "kind:3 contact list",
                EventBuilder::new()
                    .kind(KIND_CONTACT_LIST)
                    .add_tags(
                        tagged[..2]
                            .iter()
                            .map(|a| Tag::parse(["p", a.public_key().to_hex().as_str()]).unwrap()),
                    )
                    .finalize(author.public_key())
                    .unwrap(),
                BTreeSet::from([relay("author-write"), relay("indexer")]),
            ),
            (
                "kind:10000 mute list",
                EventBuilder::new()
                    .kind(10_000)
                    .add_tags(
                        tagged[..2]
                            .iter()
                            .map(|a| Tag::parse(["p", a.public_key().to_hex().as_str()]).unwrap()),
                    )
                    .finalize(author.public_key())
                    .unwrap(),
                BTreeSet::from([relay("author-write"), relay("indexer")]),
            ),
            (
                "kind:1 with 5 distinct p tags",
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .add_tags(
                        tagged
                            .iter()
                            .map(|a| Tag::parse(["p", a.public_key().to_hex().as_str()]).unwrap()),
                    )
                    .finalize(author.public_key())
                    .unwrap(),
                BTreeSet::from([relay("author-write")]),
            ),
        ];

        for (label, publication, expected_relays) in cases {
            let transport = MockTransport::new();
            let mut stored = vec![relay_list(&author, &["author-write"]).await];
            for (i, account) in tagged.iter().enumerate() {
                stored.push(read_relay_list(account, &[&format!("recipient-{i}")]).await);
            }
            transport.relay(&relay("indexer")).store(stored);

            let fava = Fava::builder(
                MemoryPublications,
                Arc::new(fava_event_store::EventStore::new(
                    fava_event_store_memory::MemoryStoreBackend::new(
                        std::num::NonZeroUsize::new(1000).unwrap(),
                    ),
                )),
                FavaRelayPools::builder(Arc::new(transport.clone())),
            )
            .routers([OutboxRouter::builder([relay("indexer")]).build()])
            .build()
            .unwrap();
            let outbox = fava.router::<OutboxRouter>().unwrap();
            let routing = FavaRouting::new();
            routing.install(Routers::new().with(outbox.clone()));

            let route = routing.route(RouteRequest::publication(publication));
            let mut state = route.live();
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while !state.snapshot().finished() {
                    state.changed().await.unwrap();
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{label}: route finishes"));

            let destinations: BTreeSet<RelayUrl> = state
                .snapshot()
                .destinations()
                .iter()
                .map(|d| d.relay().clone())
                .collect();
            assert_eq!(destinations, expected_relays, "{label}: destinations");

            for (_, _, filters) in transport.reqs() {
                for filter in filters {
                    assert_eq!(
                        filter.authors,
                        Some(BTreeSet::from([author.public_key()])),
                        "{label}: indexer REQ must only ask for the author"
                    );
                }
            }
            assert_eq!(
                outbox.shared.entries.lock().unwrap().len(),
                1,
                "{label}: zero recipient entries cached or held"
            );
        }
    }

    #[tokio::test]
    async fn nip22_comment_routes_to_uppercase_p_root_author_and_lowercase_p_parent_author() {
        let transport = MockTransport::new();
        let author = TestAccount::new("comment-author");
        let root_author = TestAccount::new("root-author");
        let parent_author = TestAccount::new("parent-author");
        transport.relay(&relay("indexer")).store([
            relay_list(&author, &["author-write"]).await,
            read_relay_list(&root_author, &["root-read"]).await,
            read_relay_list(&parent_author, &["parent-read"]).await,
        ]);

        let fava = Fava::builder(
            MemoryPublications,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .routers([OutboxRouter::builder([relay("indexer")]).build()])
        .build()
        .unwrap();
        let outbox = fava.router::<OutboxRouter>().unwrap();
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox));

        let comment = EventBuilder::new()
            .kind(KIND_COMMENT)
            .set_content("nested reply")
            .add_tags([
                Tag::parse(["P", root_author.public_key().to_hex().as_str()]).unwrap(),
                Tag::parse(["p", parent_author.public_key().to_hex().as_str()]).unwrap(),
            ])
            .finalize(author.public_key())
            .unwrap();

        let route = routing.route(RouteRequest::publication(comment));
        let mut state = route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state.snapshot().finished() {
                state.changed().await.unwrap();
            }
        })
        .await
        .expect("nested NIP-22 comment route finishes");

        let destinations: BTreeSet<RelayUrl> = state
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(
            destinations,
            BTreeSet::from([
                relay("author-write"),
                relay("root-read"),
                relay("parent-read"),
            ])
        );
    }

    async fn seed_cache(
        cache: Arc<fava_event_store::EventStore<fava_event_store_memory::MemoryStoreBackend>>,
        events: Vec<Event>,
    ) {
        let seed_transport = MockTransport::new();
        let seed_relay = relay("seed");
        seed_transport.relay(&seed_relay).store(events);
        let seed_fava = Fava::builder(
            MemoryPublications,
            cache as Arc<dyn fava_event_store::EventCache>,
            FavaRelayPools::builder(Arc::new(seed_transport)),
        )
        .build()
        .unwrap();
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
        let done_tx = Mutex::new(Some(done_tx));
        let sub = seed_fava
            .subscribe(Filter::new().kinds(KIND_RELAY_LIST))
            .only_on_relays([seed_relay])
            .on_eose(move |_, _| {
                if let Some(tx) = done_tx.lock().unwrap().take() {
                    let _ = tx.send(());
                }
            })
            .start();
        tokio::time::timeout(std::time::Duration::from_secs(2), done_rx)
            .await
            .expect("seed cache backfill EOSE")
            .expect("seed channel open");
        drop(sub);
        drop(seed_fava);
    }

    #[tokio::test]
    async fn cold_start_cache_hit_fires_zero_indexer_reqs_and_pins_entry() {
        let cached_author = TestAccount::new("cold-cached");
        let unknown_author = TestAccount::new("cold-unknown");
        let cache = Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        ));
        seed_cache(
            Arc::clone(&cache),
            vec![relay_list(&cached_author, &["cached-one", "cached-two"]).await],
        )
        .await;

        let transport = MockTransport::new();
        transport
            .relay(&relay("indexer"))
            .store([relay_list(&unknown_author, &["remote-one"]).await]);
        let fava = Fava::builder(
            MemoryPublications,
            cache as Arc<dyn fava_event_store::EventCache>,
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .routers([OutboxRouter::builder([relay("indexer")]).build()])
        .build()
        .unwrap();
        let outbox = fava.router::<OutboxRouter>().unwrap();
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));

        // Opening a route for the already-cached author resolves synchronously with zero REQs.
        let cached_route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(cached_author.public_key())]));
        assert!(cached_route.snapshot().finished());
        let cached_relays: BTreeSet<RelayUrl> = cached_route
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(
            cached_relays,
            BTreeSet::from([relay("cached-one"), relay("cached-two")])
        );
        assert_eq!(
            outbox
                .shared
                .entries
                .lock()
                .unwrap()
                .peek(&cached_author.public_key())
                .expect("cached entry present")
                .active_routes,
            1
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            transport.reqs().is_empty(),
            "cached cold-start hit must fire zero indexer REQs, saw {:?}",
            transport.reqs()
        );

        // A mixed route naming both cached and unknown authors queries indexers only for unknown.
        let mixed_route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .authors([cached_author.public_key(), unknown_author.public_key()])]));
        wait_for_reqs(&transport, 1).await;
        assert_eq!(
            transport.reqs()[0].2,
            vec![
                FilterSnapshot::new()
                    .kind(KIND_RELAY_LIST)
                    .author(unknown_author.public_key())
            ]
        );
        let mut mixed_state = mixed_route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !mixed_state.snapshot().finished() {
                mixed_state.changed().await.unwrap();
            }
        })
        .await
        .expect("mixed route finishes");
        let active_while_open = outbox
            .shared
            .entries
            .lock()
            .unwrap()
            .peek(&cached_author.public_key())
            .unwrap()
            .active_routes;
        assert_eq!(active_while_open, 2);

        drop(mixed_state);
        drop(mixed_route);
        drop(cached_route);
        let active_after_drop = outbox
            .shared
            .entries
            .lock()
            .unwrap()
            .peek(&cached_author.public_key())
            .unwrap()
            .active_routes;
        assert_eq!(active_after_drop, 0);
    }

    #[tokio::test]
    async fn same_route_and_concurrent_route_lru_pinning_prevents_eviction_until_routes_drop() {
        let (_fava, outbox, _transport) = offline_outbox(2);
        let accounts: Vec<_> = (0..6)
            .map(|i| TestAccount::new(&format!("pin-{i}")))
            .collect();
        let keys: Vec<_> = accounts.iter().map(TestAccount::public_key).collect();
        let read = |ks: &[PublicKey]| {
            RouteRequest::read([FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .authors(ks.iter().copied())])
        };

        // Populate key_a (keys[0]) and drop the route so its Lookup strong count is 0.
        let warm = outbox.open(&read(&[keys[0]]));
        outbox.shared.apply(
            keys[0],
            change(Some(relay_list(&accounts[0], &["a"]).await), None),
        );
        assert!(warm.routes(&[]).finished);
        drop(warm);
        assert_eq!(
            outbox
                .shared
                .entries
                .lock()
                .unwrap()
                .peek(&keys[0])
                .unwrap()
                .lookup
                .strong_count(),
            0
        );

        // Same-route overflow: {key_a} plus capacity (2) unknown keys must keep key_a pinned.
        let same_route = outbox.open(&read(&[keys[0], keys[1], keys[2]]));
        assert!(
            outbox
                .shared
                .entries
                .lock()
                .unwrap()
                .peek(&keys[0])
                .is_some(),
            "key_a must not be evicted by same-route overflow"
        );
        assert!(covered(same_route.as_ref()).contains(&keys[0]));
        for i in 1..=2 {
            outbox.shared.apply(
                keys[i],
                change(
                    Some(relay_list(&accounts[i], &[&format!("r{i}")]).await),
                    None,
                ),
            );
        }
        assert!(same_route.routes(&[]).finished);
        assert_eq!(
            covered(same_route.as_ref()),
            BTreeSet::from([keys[0], keys[1], keys[2]])
        );

        // Concurrent-route overflow: open a live route holding key_a (after same_route drops its
        // Lookup) while a concurrent route opens capacity (2) other keys.
        drop(same_route);
        let live_a = outbox.open(&read(&[keys[0]]));
        assert!(live_a.routes(&[]).finished);
        let concurrent = outbox.open(&read(&[keys[3], keys[4]]));
        assert!(
            outbox
                .shared
                .entries
                .lock()
                .unwrap()
                .peek(&keys[0])
                .is_some(),
            "key_a must not be evicted while live_a pins it"
        );
        assert!(live_a.routes(&[]).finished);
        assert_eq!(covered(live_a.as_ref()), BTreeSet::from([keys[0]]));
        for i in 3..=4 {
            outbox.shared.apply(
                keys[i],
                change(
                    Some(relay_list(&accounts[i], &[&format!("r{i}")]).await),
                    None,
                ),
            );
        }
        assert!(concurrent.routes(&[]).finished);

        // Once every route referencing the pinned entries drops, opening a new route evicts
        // excess unpinned entries down to capacity and aborts their held tasks.
        drop(concurrent);
        drop(live_a);
        let after_drop = outbox.open(&read(&[keys[5]]));
        let len = outbox.shared.entries.lock().unwrap().len();
        assert_eq!(len, 2);
        drop(after_drop);
    }

    async fn relay_list_at(author: &TestAccount, writes: &[&str], secs: u64) -> Event {
        let mut event = EventBuilder::new()
            .kind(KIND_RELAY_LIST)
            .created_at(Timestamp::from_secs(secs));
        for write in writes {
            event = event.tag(Tag::parse(["r", relay(write).as_str(), "write"]).unwrap());
        }
        author
            .sign(event.finalize(author.public_key()).unwrap())
            .await
    }

    #[tokio::test]
    async fn live_kind_10002_full_and_partial_replacement_adds_new_relays_on_open_route() {
        let (_fava, outbox, _transport) = offline_outbox(CAPACITY);
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));

        // Full replacement: [r1, r2] -> [r3, r4].
        let alice = TestAccount::new("replace-full");
        let full_route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(alice.public_key())]));
        let list_v1 = relay_list_at(&alice, &["r1", "r2"], 1).await;
        outbox
            .shared
            .apply(alice.public_key(), change(Some(list_v1.clone()), None));
        let mut full_state = full_route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while full_state.snapshot().destinations().len() < 2 {
                full_state.changed().await.unwrap();
            }
        })
        .await
        .expect("initial relays picked");
        let relays_v1: BTreeSet<RelayUrl> = full_state
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(relays_v1, BTreeSet::from([relay("r1"), relay("r2")]));

        let list_v2 = relay_list_at(&alice, &["r3", "r4"], 2).await;
        outbox
            .shared
            .apply(alice.public_key(), change(Some(list_v2), Some(list_v1.id)));
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while full_state.snapshot().destinations().len() < 4 {
                full_state.changed().await.unwrap();
            }
        })
        .await
        .expect("full replacement adds r3 and r4 while keeping r1 and r2");
        let relays_v2: BTreeSet<RelayUrl> = full_state
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(
            relays_v2,
            BTreeSet::from([relay("r1"), relay("r2"), relay("r3"), relay("r4")])
        );

        // Partial replacement: [r1, r2] -> [r1, r3].
        let bob = TestAccount::new("replace-partial");
        let partial_route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(bob.public_key())]));
        let bob_v1 = relay_list_at(&bob, &["r1", "r2"], 1).await;
        outbox
            .shared
            .apply(bob.public_key(), change(Some(bob_v1.clone()), None));
        let mut partial_state = partial_route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while partial_state.snapshot().destinations().len() < 2 {
                partial_state.changed().await.unwrap();
            }
        })
        .await
        .expect("initial bob relays picked");

        let bob_v2 = relay_list_at(&bob, &["r1", "r3"], 2).await;
        outbox
            .shared
            .apply(bob.public_key(), change(Some(bob_v2), Some(bob_v1.id)));
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while partial_state.snapshot().destinations().len() < 3 {
                partial_state.changed().await.unwrap();
            }
        })
        .await
        .expect("partial replacement adds r3 while keeping r1 and r2");
        let bob_relays: BTreeSet<RelayUrl> = partial_state
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(
            bob_relays,
            BTreeSet::from([relay("r1"), relay("r2"), relay("r3")])
        );
    }

    #[tokio::test]
    async fn relay_list_parse_deduplicates_normalized_r_tags_before_author_max_write_relays() {
        let author = TestAccount::new("dedup-author");
        let duplicate_list = author
            .sign(
                EventBuilder::new()
                    .kind(KIND_RELAY_LIST)
                    .created_at(Timestamp::from_secs(1))
                    .add_tags([
                        r_tag(&["r", "wss://a.example"]),
                        r_tag(&["r", "wss://a.example/", "write"]),
                        r_tag(&["r", "wss://a.example/", "read"]),
                        r_tag(&["r", "wss://b.example", "write"]),
                        r_tag(&["r", "wss://c.example", "read"]),
                    ])
                    .finalize(author.public_key())
                    .unwrap(),
            )
            .await;

        let parsed = RelayList::parse(&duplicate_list);
        assert_eq!(parsed.write, vec![relay("a"), relay("b")]);
        assert_eq!(parsed.read, vec![relay("a"), relay("c")]);

        let transport = MockTransport::new();
        transport.relay(&relay("indexer")).store([duplicate_list]);
        let fava = Fava::builder(
            MemoryPublications,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            FavaRelayPools::builder(Arc::new(transport)),
        )
        .routers([OutboxRouter::builder([relay("indexer")])
            .author_max_write_relays(Some(2))
            .build()])
        .build()
        .unwrap();
        let outbox = fava.router::<OutboxRouter>().unwrap();
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox));

        let publication = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("dedup check")
            .created_at(Timestamp::from_secs(2))
            .finalize(author.public_key())
            .unwrap();
        let route = routing.route(RouteRequest::publication(publication));
        let mut state = route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state.snapshot().finished() {
                state.changed().await.unwrap();
            }
        })
        .await
        .expect("publication route finishes");
        let relays: BTreeSet<RelayUrl> = state
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(relays, BTreeSet::from([relay("a"), relay("b")]));
    }

    #[tokio::test]
    async fn indexer_closed_finishes_route_without_poisoning_no_list_and_retries_after_drop() {
        let (_fava, outbox, transport) = offline_outbox(CAPACITY);
        transport.refuse(true);
        outbox.add(relay("indexer"));
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));

        let author = TestAccount::new("closed-retry");
        let request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]);

        let route1 = routing.route(request.clone());
        let mut state1 = route1.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state1.snapshot().finished() {
                state1.changed().await.unwrap();
            }
        })
        .await
        .expect("closed indexer finishes active route");
        assert!(state1.snapshot().destinations().is_empty());
        drop(state1);
        drop(route1);

        // Once refusal ends, a later route retries the indexer and resolves the relay list.
        transport.refuse(false);
        transport
            .relay(&relay("indexer"))
            .store([relay_list(&author, &["recovered"]).await]);
        let route2 = routing.route(request);
        let mut state2 = route2.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state2.snapshot().finished() || state2.snapshot().destinations().is_empty() {
                state2.changed().await.unwrap();
            }
        })
        .await
        .expect("retry after CLOSED resolves author's relay list");
        let relays: BTreeSet<RelayUrl> = state2
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(relays, BTreeSet::from([relay("recovered")]));
    }

    #[tokio::test]
    async fn indexer_closed_retries_for_new_route_while_earlier_closed_route_stays_open() {
        let (_fava, outbox, transport) = offline_outbox(CAPACITY);
        transport.refuse(true);
        outbox.add(relay("indexer"));
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));

        let author = TestAccount::new("closed-concurrent-retry");
        let request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]);

        // Route 1 concludes via CLOSED and remains open.
        let route1 = routing.route(request.clone());
        let mut state1 = route1.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state1.snapshot().finished() {
                state1.changed().await.unwrap();
            }
        })
        .await
        .expect("route 1 concludes on CLOSED");
        assert!(state1.snapshot().destinations().is_empty());

        // Refusal ends and route 2 opens while route 1 is still alive.
        transport.refuse(false);
        transport
            .relay(&relay("indexer"))
            .store([relay_list(&author, &["recovered-concurrent"]).await]);

        let route2 = routing.route(request);
        let mut state2 = route2.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state2.snapshot().finished() || state2.snapshot().destinations().is_empty() {
                state2.changed().await.unwrap();
            }
        })
        .await
        .expect("route 2 starts a fresh lookup and resolves relays");
        let relays: BTreeSet<RelayUrl> = state2
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(relays, BTreeSet::from([relay("recovered-concurrent")]));

        drop(state1);
        drop(route1);
        drop(state2);
        drop(route2);
    }

    #[tokio::test]
    async fn indexer_eose_without_list_still_caches_no_list() {
        let (_fava, outbox, transport) = offline_outbox(CAPACITY);
        outbox.add(relay("indexer"));
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));

        let author = TestAccount::new("eose-nolist");
        let request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]);

        let route1 = routing.route(request.clone());
        let mut state1 = route1.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state1.snapshot().finished() {
                state1.changed().await.unwrap();
            }
        })
        .await
        .expect("EOSE concludes NoList");
        assert!(state1.snapshot().destinations().is_empty());
        assert_eq!(transport.reqs().len(), 1);
        drop(state1);
        drop(route1);

        // Even if the indexer later receives an event, State::NoList suppresses a repeat REQ.
        transport
            .relay(&relay("indexer"))
            .store([relay_list(&author, &["too-late"]).await]);
        let route2 = routing.route(request);
        assert!(route2.snapshot().finished());
        assert!(route2.snapshot().destinations().is_empty());
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(transport.reqs().len(), 1);
    }

    #[tokio::test]
    async fn partial_closed_and_eose_concludes_no_list_only_after_removing_closed_indexer() {
        let (_fava, outbox, transport) = offline_outbox(CAPACITY);
        // Indexer A returns EOSE (empty); Indexer B refuses with CLOSED.
        transport.relay(&relay("a")).refuse(false);
        transport.relay(&relay("b")).refuse(true);
        outbox.set([relay("a"), relay("b")]);
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));

        let author = TestAccount::new("partial-closed-eose");
        let request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]);

        let route1 = routing.route(request.clone());
        let mut state1 = route1.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state1.snapshot().finished() {
                state1.changed().await.unwrap();
            }
        })
        .await
        .expect("route finishes once both A (EOSE) and B (CLOSED) answer");
        assert!(state1.snapshot().destinations().is_empty());
        let is_pending = outbox
            .shared
            .entries
            .lock()
            .unwrap()
            .peek(&author.public_key())
            .is_some_and(|entry| matches!(entry.state, State::Pending));
        assert!(
            is_pending,
            "mixed EOSE + CLOSED must not persist State::NoList"
        );

        // Removing the CLOSED indexer leaves only A (which answered EOSE), concluding NoList.
        let reqs_before_remove = transport.reqs().len();
        outbox.remove(&relay("b"));
        let is_no_list = outbox
            .shared
            .entries
            .lock()
            .unwrap()
            .peek(&author.public_key())
            .is_some_and(|entry| matches!(entry.state, State::NoList));
        assert!(
            is_no_list,
            "removing CLOSED indexer B leaves EOSE indexer A, concluding State::NoList"
        );

        drop(state1);
        drop(route1);
        let route2 = routing.route(request);
        assert!(route2.snapshot().finished());
        assert!(route2.snapshot().destinations().is_empty());
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(transport.reqs().len(), reqs_before_remove);
    }

    #[tokio::test]
    async fn adding_an_indexer_after_closed_retries_and_resolves_open_route() {
        let (_fava, outbox, transport) = offline_outbox(CAPACITY);
        transport.relay(&relay("a")).refuse(true);
        let author = TestAccount::new("closed-add-indexer");
        transport
            .relay(&relay("b"))
            .store([relay_list(&author, &["from-b"]).await]);
        outbox.add(relay("a"));
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(outbox.clone()));

        let route = routing.route(RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(author.public_key())]));
        let mut state = route.live();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !state.snapshot().finished() {
                state.changed().await.unwrap();
            }
        })
        .await
        .expect("initial route finishes after indexer a sends CLOSED");
        assert!(state.snapshot().destinations().is_empty());

        outbox.add(relay("b"));
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while state.snapshot().destinations().is_empty() {
                state.changed().await.unwrap();
            }
        })
        .await
        .expect("adding indexer b retries pending author and resolves list");
        let relays: BTreeSet<RelayUrl> = state
            .snapshot()
            .destinations()
            .iter()
            .map(|d| d.relay().clone())
            .collect();
        assert_eq!(relays, BTreeSet::from([relay("from-b")]));
    }

    #[tokio::test]
    async fn tagged_p_reads_populate_covers_on_disjoint_relays() {
        let (_fava, outbox, _transport) = offline_outbox(CAPACITY);
        let alice = TestAccount::new("tagged-p-alice");
        let bob = TestAccount::new("tagged-p-bob");
        let request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .pubkeys([alice.public_key(), bob.public_key()])]);

        let work = outbox.open(&request);
        outbox.shared.apply(
            alice.public_key(),
            change(Some(read_relay_list(&alice, &["alice-read"]).await), None),
        );
        outbox.shared.apply(
            bob.public_key(),
            change(Some(read_relay_list(&bob, &["bob-read"]).await), None),
        );

        let observation = work.routes(&[]);
        assert!(observation.finished);
        assert_eq!(
            observation.destinations,
            vec![
                Destination {
                    relay: relay("alice-read"),
                    filters: vec![
                        FilterSnapshot::new()
                            .kind(KIND_TEXT_NOTE)
                            .pubkey(alice.public_key()),
                    ],
                    covers: BTreeSet::from([alice.public_key()]),
                },
                Destination {
                    relay: relay("bob-read"),
                    filters: vec![
                        FilterSnapshot::new()
                            .kind(KIND_TEXT_NOTE)
                            .pubkey(bob.public_key()),
                    ],
                    covers: BTreeSet::from([bob.public_key()]),
                },
            ]
        );
    }

    #[tokio::test]
    async fn read_with_both_authors_and_tagged_p_routes_by_authors_and_covers_authors() {
        let (_fava, outbox, _transport) = offline_outbox(CAPACITY);
        let alice = TestAccount::new("both-alice");
        let bob = TestAccount::new("both-bob");
        let request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .authors([alice.public_key()])
            .pubkey(bob.public_key())]);

        let work = outbox.open(&request);
        outbox.shared.apply(
            alice.public_key(),
            change(Some(relay_list(&alice, &["alice-write"]).await), None),
        );
        outbox.shared.apply(
            bob.public_key(),
            change(Some(read_relay_list(&bob, &["bob-read"]).await), None),
        );

        let observation = work.routes(&[]);
        assert!(observation.finished);
        assert_eq!(
            observation.destinations,
            vec![Destination {
                relay: relay("alice-write"),
                filters: vec![
                    FilterSnapshot::new()
                        .kind(KIND_TEXT_NOTE)
                        .authors([alice.public_key()])
                        .pubkey(bob.public_key()),
                ],
                covers: BTreeSet::from([alice.public_key()]),
            }]
        );
    }

    #[tokio::test]
    async fn limited_reads_narrow_authors_and_tagged_p_per_relay_preserving_limit() {
        let (_fava, outbox, _transport) = offline_outbox(CAPACITY);
        let alice = TestAccount::new("limited-alice");
        let bob = TestAccount::new("limited-bob");

        let author_request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .authors([alice.public_key(), bob.public_key()])
            .limit(20)]);
        let author_work = outbox.open(&author_request);
        let tagged_request = RouteRequest::read([FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .pubkeys([alice.public_key(), bob.public_key()])
            .limit(20)]);
        let tagged_work = outbox.open(&tagged_request);

        let alice_list = alice
            .sign(
                EventBuilder::new()
                    .kind(KIND_RELAY_LIST)
                    .created_at(Timestamp::from_secs(1))
                    .add_tags([
                        Tag::parse(["r", relay("alice-write").as_str(), "write"]).unwrap(),
                        Tag::parse(["r", relay("alice-read").as_str(), "read"]).unwrap(),
                    ])
                    .finalize(alice.public_key())
                    .unwrap(),
            )
            .await;
        outbox
            .shared
            .apply(alice.public_key(), change(Some(alice_list), None));

        assert_eq!(
            author_work.routes(&[]).destinations,
            vec![Destination {
                relay: relay("alice-write"),
                filters: vec![
                    FilterSnapshot::new()
                        .kind(KIND_TEXT_NOTE)
                        .authors([alice.public_key()])
                        .limit(20),
                ],
                covers: BTreeSet::from([alice.public_key()]),
            }]
        );
        assert_eq!(
            tagged_work.routes(&[]).destinations,
            vec![Destination {
                relay: relay("alice-read"),
                filters: vec![
                    FilterSnapshot::new()
                        .kind(KIND_TEXT_NOTE)
                        .pubkey(alice.public_key())
                        .limit(20),
                ],
                covers: BTreeSet::from([alice.public_key()]),
            }]
        );
    }
}
