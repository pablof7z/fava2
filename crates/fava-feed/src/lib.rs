//! One ordered list of events merged from several sources, with older pages on demand.
#![doc = include_str!("../README.md")]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use fava::{Eose, FilterInput, ObservationChange, RelayRequest, Scope, Scoped, Subscription};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, RelayUrl, Timestamp};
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
            shared,
            sources,
            events,
            _end: end,
            ended,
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
    /// source asks something of. Each relay is asked on its own, from the oldest event the feed
    /// shows from that relay, so a relay with a deeper history is not skipped past by one with a
    /// shallower one. The events join [`events`](Self::events) when they arrive, and pages add up
    /// across calls. A relay whose previous page has not reached EOSE yet is not asked again.
    ///
    /// A deleted event is not replaced by an older one. A source whose live filters change drops
    /// the pages it had, and `load_older` starts again from what the new filters show.
    pub fn load_older(&self, count: usize) {
        for (index, source) in self.inner.sources.iter().enumerate() {
            self.inner.load_older(index, source, count);
        }
    }
}

/// Opens one source: its head subscription and, for live filters, the watch that drops its pages.
fn open(
    shared: &Arc<Shared>,
    ended: &watch::Receiver<()>,
    index: usize,
    source: Source,
) -> OpenSource {
    let pages = Arc::new(Pages::default());
    let head = source
        .scoped
        .subscribe(source.filters.clone(), collector(shared, Key::head(index)));
    // The pages depend on the requests the head sends, which follow a filter change only after
    // the subscription's debounce: the pages are dropped when the requests change, so a page
    // built between the two is dropped too.
    let changes = match &source.filters {
        FilterInput::Live(_) => Some(head.requests().changes()),
        FilterInput::Fixed(_) => None,
    };
    if let Some(mut changes) = changes {
        let (shared, pages, mut ended) = (Arc::clone(shared), Arc::clone(&pages), ended.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = changes.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        pages.drop_all(&shared);
                    }
                    _ = ended.changed() => break,
                }
            }
        });
    }
    OpenSource {
        scoped: source.scoped,
        head,
        pages,
    }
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
    shared: Arc<Shared>,
    sources: Vec<OpenSource>,
    events: Live<Vec<Arc<Event>>>,
    /// Dropped with the feed: the tasks watching `ended` stop.
    _end: watch::Sender<()>,
    ended: watch::Receiver<()>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        for source in &self.sources {
            source.head.stop();
            source.pages.stop_all();
        }
    }
}

impl Inner {
    fn load_older(&self, index: usize, source: &OpenSource, count: usize) {
        let generation = source.pages.generation();
        let requests = source.head.requests();
        for request in requests.snapshot().iter() {
            let relay = request.relay.url().clone();
            if source.pages.in_flight(&relay) {
                continue;
            }
            let pinned = source
                .scoped
                .scoped(Scope::new().with_exclusive_relays([relay.clone()]));
            let Some((until, shown_again)) = self.cursor(index, &pinned, request) else {
                continue;
            };
            // A filter whose `since` is above the cursor selects nothing older: it gets no page.
            let filters: Vec<_> = request
                .filters
                .iter()
                .filter(|filter| filter.since.is_none_or(|since| since <= until))
                .map(|filter| {
                    let until = filter.until.map_or(until, |held| held.min(until));
                    filter.clone().until(until).limit(count + shown_again)
                })
                .collect();
            if filters.is_empty() {
                continue;
            }
            // The page keeps what it selects: events the cache already holds reach it from its
            // backfill, and the source's head observation, which a held event does not change,
            // would never see them.
            let key = Key {
                source: index,
                page: self.shared.next_page.fetch_add(1, Ordering::Relaxed),
            };
            self.shared
                .state
                .lock()
                .expect("feed state poisoned")
                .open_page(key);
            let subscription = Arc::new(pinned.subscribe(filters, collector(&self.shared, key)));
            let done = Arc::new(AtomicBool::new(false));
            tokio::spawn(close_after_eose(
                Arc::clone(&subscription),
                Arc::clone(&done),
                self.ended.clone(),
            ));
            let page = Page {
                key,
                relay,
                subscription,
                done,
            };
            // The head's requests changed while this page was built: it belongs to filters the
            // source no longer has.
            if let Some(page) = source.pages.add(page, generation) {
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
    }

    /// The latest `created_at` a page from this relay may reach: the oldest event of this source
    /// that the relay has shown. Events the relay holds at that second that did not fit in the
    /// previous page come again with the page; those already shown merge by id, and their number
    /// comes with the cursor so the page can ask for that many more. A relay that showed the
    /// source nothing in the window the source covers is asked from the source's oldest event.
    /// `None` when the source holds no events.
    fn cursor(
        &self,
        index: usize,
        pinned: &Scoped,
        request: &RelayRequest,
    ) -> Option<(Timestamp, usize)> {
        let held = self
            .shared
            .state
            .lock()
            .expect("feed state poisoned")
            .held_by(index);
        let oldest = held.values().min().copied()?;
        let window: Vec<_> = request
            .filters
            .iter()
            .map(|filter| {
                let since = filter.since.map_or(oldest, |since| since.max(oldest));
                filter.clone().since(since).limit(usize::MAX)
            })
            .collect();
        let shown: Vec<_> = pinned
            .query(&window)
            .iter()
            .filter(|event| held.contains_key(&event.id))
            .map(|event| event.created_at)
            .collect();
        let from_relay = shown.iter().min().copied().unwrap_or(oldest);
        let shown_again = shown.iter().filter(|at| **at == from_relay).count().max(1);
        Some((from_relay, shown_again))
    }
}

/// Closes a page's relay demand once its relays have answered, keeping the observation open so a
/// deletion of a paged event still arrives.
async fn close_after_eose(
    subscription: Arc<Subscription>,
    done: Arc<AtomicBool>,
    mut ended: watch::Receiver<()>,
) {
    let eose = subscription.eose();
    let mut changes = eose.changes();
    loop {
        // A page with no relay request has no relay to wait for; its EOSE would read `Waiting`
        // forever and its relay would never be paged again.
        if matches!(*eose.snapshot(), Eose::Received | Eose::Closed { .. })
            || subscription.requests().snapshot().is_empty()
        {
            subscription.close();
            done.store(true, Ordering::Release);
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

struct OpenSource {
    scoped: Scoped,
    /// The source's filters as given: the newest events, then live arrivals.
    head: Subscription,
    pages: Arc<Pages>,
}

struct Page {
    key: Key,
    relay: RelayUrl,
    subscription: Arc<Subscription>,
    /// The page's relay demand is closed: its relay answered.
    done: Arc<AtomicBool>,
}

#[derive(Default)]
struct Pages(Mutex<PageSet>);

#[derive(Default)]
struct PageSet {
    /// Counts the times the pages were dropped.
    generation: u64,
    pages: Vec<Page>,
}

impl Pages {
    /// The count to give [`add`](Self::add) for a page built from what is read now.
    fn generation(&self) -> u64 {
        self.0.lock().expect("feed pages poisoned").generation
    }

    /// Keeps `page`, unless the pages were dropped since `generation`; then it is handed back.
    fn add(&self, page: Page, generation: u64) -> Option<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if set.generation != generation {
            return Some(page);
        }
        set.pages.push(page);
        None
    }

    fn in_flight(&self, relay: &RelayUrl) -> bool {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .pages
            .iter()
            .any(|page| &page.relay == relay && !page.done.load(Ordering::Acquire))
    }

    /// Ends every page: its relay demand and its observation.
    fn stop_all(&self) {
        for page in self.take() {
            page.subscription.stop();
        }
    }

    fn take(&self) -> Vec<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        set.generation += 1;
        std::mem::take(&mut set.pages)
    }

    /// Ends every page and removes what only they held.
    fn drop_all(&self, shared: &Shared) {
        let mut changed = false;
        for page in self.take() {
            page.subscription.stop();
            changed |= shared
                .state
                .lock()
                .expect("feed state poisoned")
                .drop_key(page.key);
        }
        if changed {
            shared.bump();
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

    /// The events any observation of `source` selects, with their times.
    fn held_by(&self, source: usize) -> BTreeMap<EventId, Timestamp> {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.holders.iter().any(|key| key.source == source))
            .map(|(id, entry)| (*id, entry.event.created_at))
            .collect()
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
