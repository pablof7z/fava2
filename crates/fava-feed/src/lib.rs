//! One ordered list of events merged from several sources, with older pages on demand.
#![doc = include_str!("../README.md")]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use fava::{Eose, FilterInput, ObservationChange, RelayRequest, Scope, Scoped, Subscription};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, Filter, RelayUrl, Timestamp};
use tokio::sync::watch;

/// One place a feed reads from: a `Scoped` handle, which decides the relays and the account, and
/// the filters read there. Filters that share a scope are one source: their union is read once.
#[derive(Clone)]
pub struct Source {
    scoped: Scoped,
    filters: FilterInput,
}

impl Source {
    /// Reads `filters` under `scoped`. The filters may be live, as for [`Scoped::subscribe`].
    pub fn new(scoped: &Scoped, filters: impl Into<FilterInput>) -> Self {
        Self {
            scoped: scoped.clone(),
            filters: filters.into(),
        }
    }
}

/// A live, ordered list of the events of several sources, and the way to load older ones.
///
/// Cloning shares the feed. The feed's subscriptions end when the last clone and the last
/// [`events`](Self::events) value are dropped. Requires a Tokio runtime.
#[derive(Clone)]
pub struct Feed {
    inner: Arc<Inner>,
}

impl Feed {
    /// Opens every source with [`Scoped::subscribe`]. The events already known reach
    /// [`events`](Self::events) before this returns.
    pub fn new(sources: impl IntoIterator<Item = Source>) -> Self {
        let (end, ended) = watch::channel(());
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            revision: Value::new(0),
            next_page: AtomicU64::new(1),
        });
        let sources = sources
            .into_iter()
            .enumerate()
            .map(|(index, source)| open(&shared, &ended, index, source))
            .collect();
        let events = shared.revision.live().map({
            let shared = Arc::clone(&shared);
            move |_| shared.state.lock().expect("feed state poisoned").list()
        });
        let inner = Arc::new(Inner {
            sources,
            events,
            _end: end,
        });
        Self { inner }
    }

    /// The events, newest first, ties by event id, each event once however many sources and pages
    /// hold it. An event a source stops selecting (replaced, deleted, expired, or no longer
    /// matching a live filter) leaves the list unless another source or page still holds it.
    /// Keeping this value keeps the feed open.
    pub fn events(&self) -> Live<Vec<Arc<Event>>> {
        self.inner
            .events
            .clone()
            .keep_alive(Arc::clone(&self.inner))
    }

    /// Asks for up to `count` events older than what each source shows, from every relay the
    /// source asks something of. Each relay is asked on its own, from the oldest event it returned
    /// to this feed (the source's head request and earlier pages), whatever else the cache holds
    /// from it, so a relay with a deeper history is not skipped past by one with a shallower one
    /// and nothing between what it returned and the page is skipped. The events join
    /// [`events`](Self::events) when they arrive, and pages add up across calls.
    ///
    /// A relay whose head request or previous page has not reached EOSE yet is not asked now: the
    /// call waits for it and asks as soon as it can, and a later call replaces the count of one
    /// still waiting. A relay that repeats its previous page is asked once more one second below
    /// it; if that returns nothing, or a page returns nothing, the relay has no older history for
    /// the source and is not asked again.
    ///
    /// A deleted event is not replaced by an older one. A relay whose request changes (it left
    /// the source's relays, or its filters changed) drops the pages it had, and `load_older`
    /// starts again from what the new request shows.
    pub fn load_older(&self, count: usize) {
        for source in &self.inner.sources {
            source.load_older(count);
        }
    }
}

/// Opens one source: its head subscription and the watch that drops pages whose request changed.
fn open(
    shared: &Arc<Shared>,
    ended: &watch::Receiver<()>,
    index: usize,
    source: Source,
) -> Arc<OpenSource> {
    let head = source
        .scoped
        .subscribe(source.filters.clone(), collector(shared, Key::head(index)));
    // The pages depend on the requests the head sends, which follow a filter change only after
    // the subscription's debounce, and which are set again on a route refresh whether or not
    // they changed: `reconcile` drops the pages whose request is gone or different.
    let mut changes = head.requests().changes();
    let source = Arc::new(OpenSource {
        shared: Arc::clone(shared),
        ended: ended.clone(),
        index,
        scoped: source.scoped,
        head,
        pages: Pages::default(),
    });
    let (watcher, mut ended) = (Arc::clone(&source), ended.clone());
    tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = changes.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    watcher.reconcile();
                }
                _ = ended.changed() => break,
            }
        }
    });
    source
}

/// The callback that feeds the observation `key` into the feed.
fn collector(shared: &Arc<Shared>, key: Key) -> Arc<dyn Fn(ObservationChange) + Send + Sync> {
    let shared = Arc::clone(shared);
    Arc::new(move |change| {
        let changed = shared
            .state
            .lock()
            .expect("feed state poisoned")
            .apply(key, change);
        if changed {
            shared.bump();
        }
    })
}

struct Inner {
    sources: Vec<Arc<OpenSource>>,
    events: Live<Vec<Arc<Event>>>,
    /// Dropped with the feed: the tasks watching it stop.
    _end: watch::Sender<()>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        for source in &self.sources {
            source.head.stop();
            source.pages.stop_all();
        }
    }
}

struct OpenSource {
    shared: Arc<Shared>,
    ended: watch::Receiver<()>,
    index: usize,
    scoped: Scoped,
    /// The source's filters as given: the newest events, then live arrivals.
    head: Subscription,
    pages: Pages,
}

impl OpenSource {
    fn load_older(self: &Arc<Self>, count: usize) {
        for request in self.head.requests().snapshot().iter() {
            self.page_relay(request, count);
        }
    }

    /// Asks `request`'s relay for its next page, or remembers `count` to ask when the relay can
    /// be: its head request has not reached EOSE, or its previous page is in flight.
    fn page_relay(self: &Arc<Self>, request: &RelayRequest, count: usize) {
        let relay = request.relay.url().clone();
        // This call replaces an earlier one that was waiting.
        self.pages.take_wanted(&relay);
        if self.pages.in_flight(&relay) {
            self.pages.want(&relay, count);
            return;
        }
        let cursor = match self.pages.cursor(&relay, request) {
            Cursor::At(cursor) => cursor,
            Cursor::End => return,
            Cursor::Waiting => {
                self.pages.want(&relay, count);
                self.wait_for_head(request);
                return;
            }
        };
        // The page includes the cursor second: events the relay holds there that did not fit in
        // the previous page come with it, and those already held merge by id, so the limit grows
        // by their number.
        let limit_at = |until| {
            count
                + self
                    .shared
                    .state
                    .lock()
                    .expect("feed state poisoned")
                    .held_at(self.index, until)
        };
        let (mut until, mut limit) = (cursor, limit_at(cursor));
        // The previous page asked exactly this and nothing new came. A relay that caps `limit`
        // below what it holds at this second looks the same, so ask once one second below it: if
        // that returns nothing, the relay has no more.
        if self.pages.asked(&relay) == Some((until, limit)) {
            let Some(below) = until.as_secs().checked_sub(1) else {
                return;
            };
            until = Timestamp::from_secs(below);
            limit = limit_at(until);
        }
        let pinned = self
            .scoped
            .scoped(Scope::new().with_exclusive_relays([relay.clone()]));
        // A filter whose `since` is above the cursor selects nothing older: it gets no page.
        let filters: Vec<_> = request
            .filters
            .iter()
            .filter(|filter| filter.since.is_none_or(|since| since <= until))
            .map(|filter| {
                let until = filter.until.map_or(until, |held| held.min(until));
                filter.clone().until(until).limit(limit)
            })
            .collect();
        if filters.is_empty() {
            return;
        }
        // The page keeps what it selects: events the cache already holds reach it from its
        // backfill, and the source's head observation, which a held event does not change, would
        // never see them.
        let key = Key {
            source: self.index,
            page: self.shared.next_page.fetch_add(1, Ordering::Relaxed),
        };
        self.shared
            .state
            .lock()
            .expect("feed state poisoned")
            .open_page(key);
        let subscription = Arc::new(pinned.subscribe(filters, collector(&self.shared, key)));
        let done = Arc::new(AtomicBool::new(false));
        let page = Page {
            key,
            relay: relay.clone(),
            base: Arc::clone(&request.filters),
            subscription: Arc::clone(&subscription),
            done: Arc::clone(&done),
        };
        // The head's request to this relay changed while this page was built: it belongs to
        // filters the source no longer has.
        if let Some(page) = self.pages.add(page, &self.head.requests()) {
            self.discard(page);
            return;
        }
        tokio::spawn(close_after_eose(
            Arc::clone(self),
            (key, relay),
            subscription,
            done,
            (until, limit),
        ));
    }

    /// Sends the page that `relay` was waiting for, if it was.
    fn retry(self: &Arc<Self>, relay: &RelayUrl) {
        let Some(count) = self.pages.take_wanted(relay) else {
            return;
        };
        for request in self.head.requests().snapshot().iter() {
            if request.relay.url() == relay {
                self.page_relay(request, count);
            }
        }
    }

    /// Retries `request`'s relay once its head request reaches EOSE, again after a reconnect has
    /// reset it.
    fn wait_for_head(self: &Arc<Self>, request: &RelayRequest) {
        let relay = request.relay.url().clone();
        let Some(token) = self.pages.start_waiting(&relay, &request.filters) else {
            return;
        };
        let source = Arc::clone(self);
        let progress = request.progress.clone();
        let mut changes = progress.changes();
        let mut ended = self.ended.clone();
        tokio::spawn(async move {
            // Ends too when the request is gone (its progress closes): the relay then retries
            // against the request that replaced it, if any.
            while !progress.snapshot().eose {
                tokio::select! {
                    changed = changes.changed() => {
                        if changed.is_err() {
                            break;
                        }
                    }
                    _ = ended.changed() => return,
                }
            }
            source.pages.stop_waiting(&relay, token);
            source.retry(&relay);
        });
    }

    /// Drops the pages whose relay left the head's requests or whose filters differ from the ones
    /// the page was built from, and the events only they selected; the other pages stay.
    fn reconcile(self: &Arc<Self>) {
        for page in self.pages.retain(&self.head.requests()) {
            self.discard(page);
        }
        for relay in self.pages.wanted_relays() {
            self.retry(&relay);
        }
    }

    /// Ends `page` and removes what only it held.
    fn discard(&self, page: Page) {
        page.subscription.stop();
        if self
            .shared
            .state
            .lock()
            .expect("feed state poisoned")
            .drop_key(page.key)
        {
            self.shared.bump();
        }
    }
}

/// Closes a page's relay demand once its relays have answered, keeping the observation open so a
/// deletion of a paged event still arrives.
///
/// What the relay answered goes into the source's [`Pages`] before the page counts as done, so
/// the next `load_older` pages from there. `asked` is the `until` and `limit` of the page: it is
/// recorded only when the relay reached EOSE, so a page the relay refused is asked again. An
/// answer to a page dropped since is not recorded.
async fn close_after_eose(
    source: Arc<OpenSource>,
    (key, relay): (Key, RelayUrl),
    subscription: Arc<Subscription>,
    done: Arc<AtomicBool>,
    asked: (Timestamp, usize),
) {
    let eose = subscription.eose();
    let mut changes = eose.changes();
    let mut ended = source.ended.clone();
    loop {
        // A page with no relay request has no relay to wait for; its EOSE would read `Waiting`
        // forever and its relay would never be paged again.
        if matches!(*eose.snapshot(), Eose::Received | Eose::Closed { .. })
            || subscription.requests().snapshot().is_empty()
        {
            let answers: Vec<_> = subscription
                .requests()
                .snapshot()
                .iter()
                .filter(|request| request.relay.url() == &relay)
                .map(|request| request.progress.snapshot())
                .collect();
            // A page nobody answered, with no request to its relay, records nothing: the same
            // page is built again by the next call.
            let reached = !answers.is_empty() && answers.iter().all(|answer| answer.eose);
            if !answers.is_empty() {
                source.pages.record(
                    key,
                    &relay,
                    answers
                        .iter()
                        .filter_map(|answer| answer.oldest_created_at)
                        .min(),
                    reached.then_some(asked),
                );
            }
            subscription.close();
            done.store(true, Ordering::Release);
            if reached {
                source.retry(&relay);
            }
            return;
        }
        tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            _ = ended.changed() => return,
        }
    }
}

struct Page {
    key: Key,
    relay: RelayUrl,
    /// The filters of the head's request to `relay` that the page was built from.
    base: Arc<[Filter]>,
    subscription: Arc<Subscription>,
    /// The page's relay demand is closed: its relay answered.
    done: Arc<AtomicBool>,
}

#[derive(Default)]
struct Pages(Mutex<PageSet>);

#[derive(Default)]
struct PageSet {
    pages: Vec<Page>,
    /// What the relays answered to this source's pages, dropped with the pages.
    relays: BTreeMap<RelayUrl, Answered>,
    /// The count of the latest `load_older` that could not be sent yet, per relay.
    wanted: BTreeMap<RelayUrl, usize>,
    /// The relays with a task waiting for their head request's EOSE: its token and the filters of
    /// the request it watches.
    waiting: BTreeMap<RelayUrl, (u64, Arc<[Filter]>)>,
    next_waiter: u64,
}

/// What one relay has answered to this source's pages.
#[derive(Default)]
struct Answered {
    /// The oldest `created_at` among the events its pages returned.
    oldest: Option<Timestamp>,
    /// Its latest page reached EOSE with no event: it has nothing older for this source.
    exhausted: bool,
    /// The `until` and `limit` of its latest page that reached EOSE.
    asked: Option<(Timestamp, usize)>,
}

/// Where the next page to a relay starts.
enum Cursor {
    /// The head's request has not reached EOSE: the relay has not answered yet.
    Waiting,
    /// The relay has nothing older for this source.
    End,
    /// The latest `created_at` the page may reach.
    At(Timestamp),
}

impl Pages {
    /// The oldest event the relay returned to this source, on the head's request and on its
    /// pages.
    fn cursor(&self, relay: &RelayUrl, request: &RelayRequest) -> Cursor {
        let head = request.progress.snapshot();
        if !head.eose {
            return Cursor::Waiting;
        }
        let set = self.0.lock().expect("feed pages poisoned");
        let answered = set.relays.get(relay);
        if answered.is_some_and(|answered| answered.exhausted) {
            return Cursor::End;
        }
        [
            head.oldest_created_at,
            answered.and_then(|answered| answered.oldest),
        ]
        .into_iter()
        .flatten()
        .min()
        .map_or(Cursor::End, Cursor::At)
    }

    /// Records what the page `key` to `relay` answered, unless the page was dropped since.
    /// `asked` is given when the relay reached EOSE on every request; with no event it has
    /// nothing older.
    fn record(
        &self,
        key: Key,
        relay: &RelayUrl,
        oldest: Option<Timestamp>,
        asked: Option<(Timestamp, usize)>,
    ) {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if !set.pages.iter().any(|page| page.key == key) {
            return;
        }
        let answered = set.relays.entry(relay.clone()).or_default();
        answered.oldest = [answered.oldest, oldest].into_iter().flatten().min();
        answered.exhausted = asked.is_some() && oldest.is_none();
        if asked.is_some() {
            answered.asked = asked;
        }
    }

    /// Keeps `page`, unless the head's request to its relay is not the one it was built from; then
    /// it is handed back. Reads the requests under the lock `retain` takes, so a page is either
    /// refused here or dropped there.
    fn add(&self, page: Page, requests: &Live<Arc<[RelayRequest]>>) -> Option<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if !requests
            .snapshot()
            .iter()
            .any(|request| request.relay.url() == &page.relay && request.filters == page.base)
        {
            return Some(page);
        }
        set.pages.push(page);
        None
    }

    /// Takes out the pages whose relay is not among `requests` with the filters they were built
    /// from, and what the relays answered to them. Forgets the waits of relays that left or whose
    /// filters changed.
    fn retain(&self, requests: &Live<Arc<[RelayRequest]>>) -> Vec<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        let current = requests.snapshot();
        let present = |relay: &RelayUrl, filters: &Arc<[Filter]>| {
            current
                .iter()
                .any(|request| request.relay.url() == relay && request.filters == *filters)
        };
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut set.pages)
            .into_iter()
            .partition(|page| present(&page.relay, &page.base));
        set.pages = kept;
        let paged: BTreeSet<RelayUrl> = set.pages.iter().map(|page| page.relay.clone()).collect();
        set.relays.retain(|relay, _| paged.contains(relay));
        set.wanted
            .retain(|relay, _| current.iter().any(|request| request.relay.url() == relay));
        set.waiting
            .retain(|relay, (_, filters)| present(relay, filters));
        dropped
    }

    /// The `until` and `limit` of the latest page to `relay` that reached EOSE.
    fn asked(&self, relay: &RelayUrl) -> Option<(Timestamp, usize)> {
        let set = self.0.lock().expect("feed pages poisoned");
        set.relays.get(relay).and_then(|answered| answered.asked)
    }

    fn in_flight(&self, relay: &RelayUrl) -> bool {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .pages
            .iter()
            .any(|page| &page.relay == relay && !page.done.load(Ordering::Acquire))
    }

    /// Remembers that `relay` is to be paged by `count` when it can be, replacing an earlier
    /// count.
    fn want(&self, relay: &RelayUrl, count: usize) {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .wanted
            .insert(relay.clone(), count);
    }

    fn take_wanted(&self, relay: &RelayUrl) -> Option<usize> {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .wanted
            .remove(relay)
    }

    fn wanted_relays(&self) -> Vec<RelayUrl> {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .wanted
            .keys()
            .cloned()
            .collect()
    }

    /// A token for the task that waits for `relay`'s head request with `filters`, unless one
    /// already does.
    fn start_waiting(&self, relay: &RelayUrl, filters: &Arc<[Filter]>) -> Option<u64> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if set.waiting.contains_key(relay) {
            return None;
        }
        set.next_waiter += 1;
        let token = set.next_waiter;
        set.waiting
            .insert(relay.clone(), (token, Arc::clone(filters)));
        Some(token)
    }

    fn stop_waiting(&self, relay: &RelayUrl, token: u64) {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if set
            .waiting
            .get(relay)
            .is_some_and(|(held, _)| *held == token)
        {
            set.waiting.remove(relay);
        }
    }

    /// Ends every page: its relay demand and its observation.
    fn stop_all(&self) {
        let mut set = self.0.lock().expect("feed pages poisoned");
        for page in std::mem::take(&mut set.pages) {
            page.subscription.stop();
        }
    }
}

struct Shared {
    state: Mutex<State>,
    revision: Value<u64>,
    next_page: AtomicU64,
}

impl Shared {
    fn bump(&self) {
        self.revision
            .set(self.revision.snapshot().wrapping_add(1))
            .expect("the feed's revision stays open while the feed exists");
    }
}

/// Which observation selected an event: a source's head (`page` 0) or one of its pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    page: u64,
}

impl Key {
    fn head(source: usize) -> Self {
        Self { source, page: 0 }
    }
}

struct Entry {
    event: Arc<Event>,
    /// The observations that currently select the event.
    holders: BTreeSet<Key>,
}

#[derive(Default)]
struct State {
    entries: BTreeMap<EventId, Entry>,
    order: BTreeSet<(Reverse<Timestamp>, EventId)>,
    /// The pages that are open. A change from a page not in it is late and is ignored.
    open_pages: BTreeSet<Key>,
}

impl State {
    /// Applies one observation's change; whether the list differs afterwards.
    fn apply(&mut self, key: Key, change: ObservationChange) -> bool {
        if key.page != 0 && !self.open_pages.contains(&key) {
            return false;
        }
        let mut changed = false;
        for id in change.removed {
            changed |= self.release(key, &id);
        }
        for event in change.added_or_updated {
            match self.entries.get_mut(&event.id) {
                Some(entry) => {
                    entry.holders.insert(key);
                    if !Arc::ptr_eq(&entry.event, &event) {
                        entry.event = event;
                        changed = true;
                    }
                }
                None => {
                    self.order.insert((Reverse(event.created_at), event.id));
                    self.entries.insert(
                        event.id,
                        Entry {
                            event,
                            holders: BTreeSet::from([key]),
                        },
                    );
                    changed = true;
                }
            }
        }
        changed
    }

    fn open_page(&mut self, key: Key) {
        self.open_pages.insert(key);
    }

    fn release(&mut self, key: Key, id: &EventId) -> bool {
        let Some(entry) = self.entries.get_mut(id) else {
            return false;
        };
        entry.holders.remove(&key);
        if !entry.holders.is_empty() {
            return false;
        }
        if let Some(entry) = self.entries.remove(id) {
            self.order
                .remove(&(Reverse(entry.event.created_at), entry.event.id));
        }
        true
    }

    /// Removes `key` as a holder of everything it held; whether the list differs afterwards.
    fn drop_key(&mut self, key: Key) -> bool {
        self.open_pages.remove(&key);
        let held: Vec<EventId> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.holders.contains(&key))
            .map(|(id, _)| *id)
            .collect();
        held.iter()
            .fold(false, |changed, id| self.release(key, id) | changed)
    }

    /// How many events any observation of `source` selects at second `at`.
    fn held_at(&self, source: usize, at: Timestamp) -> usize {
        let first = (Reverse(at), EventId::from_byte_array([0; 32]));
        let last = (Reverse(at), EventId::from_byte_array([u8::MAX; 32]));
        self.order
            .range(first..=last)
            .filter_map(|(_, id)| self.entries.get(id))
            .filter(|entry| entry.holders.iter().any(|key| key.source == source))
            .count()
    }

    fn list(&self) -> Vec<Arc<Event>> {
        self.order
            .iter()
            .filter_map(|(_, id)| self.entries.get(id))
            .map(|entry| Arc::clone(&entry.event))
            .collect()
    }
}

#[cfg(test)]
mod tests;
