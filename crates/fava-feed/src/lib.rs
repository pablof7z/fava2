//! One ordered list of events merged from several sources, with older pages on demand.
#![doc = include_str!("../README.md")]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use fava::{FilterInput, ObservationChange, RelayRequest, Scope, Scoped, Subscription};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, Filter, RelayUrl, Timestamp};
use tokio::sync::watch;

/// One place a feed reads from: a `Scoped` handle, which decides the relays and the account, and
/// the filters read there. Filters that share a scope are one source.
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
    /// Opens every source: one subscription per filter, none grouped with another request. The
    /// events already known reach [`events`](Self::events) before this returns.
    pub fn new(sources: impl IntoIterator<Item = Source>) -> Self {
        let (end, ended) = watch::channel(());
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            revision: Value::new(0),
            next_key: AtomicU64::new(1),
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
    /// source asks something of. Each relay is asked on its own, from the last event it sent
    /// before its EOSE on the source's head request and on earlier pages, whatever else the cache
    /// holds from it, so a relay with a deeper history is not skipped past by one with a
    /// shallower one. The events join [`events`](Self::events) when they arrive, and pages add up
    /// across calls.
    ///
    /// A relay whose head request or previous page has not reached EOSE yet is not asked now: the
    /// call waits for it and asks as soon as it can, and a later call replaces the count of one
    /// still waiting. A relay that repeats its previous page is asked once more one second below
    /// it; if that returns nothing, or a page returns nothing readable, the relay has no older
    /// history for the source and is not asked again.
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

/// Opens one source: a head subscription per filter, and the watch that follows live filters.
fn open(
    shared: &Arc<Shared>,
    ended: &watch::Receiver<()>,
    index: usize,
    source: Source,
) -> Arc<OpenSource> {
    let open = Arc::new(OpenSource {
        shared: Arc::clone(shared),
        ended: ended.clone(),
        index,
        scoped: source.scoped,
        filters: source.filters.clone(),
        heads: Mutex::default(),
        refiltering: Mutex::default(),
        answers: Mutex::default(),
        pages: Pages::default(),
    });
    open.refilter();
    if let FilterInput::Live(live) = &source.filters {
        let (watcher, mut changes, mut ended) = (Arc::clone(&open), live.changes(), ended.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = changes.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        watcher.refilter();
                    }
                    _ = ended.changed() => break,
                }
            }
        });
    }
    open
}

/// The callback that feeds the observation `key` into the feed.
fn collector(shared: &Arc<Shared>, key: Key) -> impl Fn(ObservationChange) + Send + Sync + 'static {
    let shared = Arc::clone(shared);
    move |change| {
        let changed = shared
            .state
            .lock()
            .expect("feed state poisoned")
            .apply(key, change);
        if changed {
            shared.bump();
        }
    }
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
            for head in source.heads.lock().expect("feed heads poisoned").iter() {
                head.subscription.stop();
            }
            source.pages.stop_all();
        }
    }
}

/// One filter of a source, read from every relay the source asks: the newest events, then live
/// arrivals. It is its own request, never grouped, so what a relay sent on it is the answer to
/// this filter alone.
struct Head {
    key: Key,
    filter: Filter,
    subscription: Arc<Subscription>,
}

/// What one relay sent on a head request before its EOSE.
#[derive(Default)]
struct Answer {
    /// The filters of the request the answer belongs to; another set starts a new answer.
    filters: Option<Arc<[Filter]>>,
    /// The ids of the frames in arrival order, until the EOSE.
    ids: Vec<EventId>,
    /// The EOSE arrived for `filters`.
    resolved: bool,
}

struct OpenSource {
    shared: Arc<Shared>,
    ended: watch::Receiver<()>,
    index: usize,
    scoped: Scoped,
    filters: FilterInput,
    heads: Mutex<Vec<Head>>,
    /// Serializes `refilter`.
    refiltering: Mutex<()>,
    /// What each relay answered on each head, by head key.
    answers: Mutex<BTreeMap<Lane, Answer>>,
    pages: Pages,
}

impl OpenSource {
    /// Makes the heads the source's current filters: opens a head for each new filter and ends the
    /// head, its pages and the events only they selected, of each filter that went.
    fn refilter(self: &Arc<Self>) {
        let _serial = self.refiltering.lock().expect("feed refiltering poisoned");
        let wanted: Vec<Filter> = {
            let current = match &self.filters {
                FilterInput::Fixed(filters) => filters.to_vec(),
                FilterInput::Live(live) => (*live.snapshot()).clone(),
            };
            let mut unique = Vec::new();
            for filter in current {
                if !unique.contains(&filter) {
                    unique.push(filter);
                }
            }
            unique
        };
        let gone: Vec<Head> = {
            let mut heads = self.heads.lock().expect("feed heads poisoned");
            let (kept, gone) = std::mem::take(&mut *heads)
                .into_iter()
                .partition(|head| wanted.contains(&head.filter));
            *heads = kept;
            gone
        };
        for head in gone {
            self.end_head(head);
        }
        for filter in wanted {
            let held = self
                .heads
                .lock()
                .expect("feed heads poisoned")
                .iter()
                .any(|head| head.filter == filter);
            if !held {
                self.open_head(filter);
            }
        }
    }

    fn open_head(self: &Arc<Self>, filter: Filter) {
        let key = Key {
            source: self.index,
            id: self.shared.next_key.fetch_add(1, Ordering::Relaxed),
        };
        self.shared
            .state
            .lock()
            .expect("feed state poisoned")
            .open(key);
        // The hooks look the head's subscription up here: it exists once `start` returned.
        let slot: Arc<OnceLock<Weak<Subscription>>> = Arc::default();
        let (seen_in, seen_slot, eose_in) = (
            Arc::downgrade(self),
            Arc::clone(&slot),
            Arc::downgrade(self),
        );
        let subscription = Arc::new(
            self.scoped
                .subscribe(filter.clone())
                .on_change(collector(&self.shared, key))
                .groupable(false)
                .on_event_seen(move |id, relay| {
                    if let Some(source) = seen_in.upgrade() {
                        source.head_event_seen(key, &seen_slot, id, relay);
                    }
                })
                .on_eose(move |subscription, relay| {
                    if let Some(source) = eose_in.upgrade() {
                        source.head_eose(key, subscription, relay);
                    }
                })
                .start(),
        );
        let _ = slot.set(Arc::downgrade(&subscription));
        // The pages depend on the requests the head sends, which follow a filter change only after
        // the subscription's debounce, and which are set again on a route refresh whether or not
        // they changed: `reconcile` drops the pages whose request is gone or different.
        let mut changes = subscription.requests().changes();
        self.heads.lock().expect("feed heads poisoned").push(Head {
            key,
            filter,
            subscription,
        });
        let (watcher, mut ended) = (Arc::clone(self), self.ended.clone());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = changes.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        watcher.reconcile(key);
                    }
                    _ = ended.changed() => break,
                }
            }
        });
    }

    /// Ends a head that left the source: its request, its pages, what it answered and the events
    /// only they selected.
    fn end_head(&self, head: Head) {
        head.subscription.stop();
        for page in self.pages.take_head(head.key) {
            self.discard(page);
        }
        self.answers
            .lock()
            .expect("feed answers poisoned")
            .retain(|lane, _| lane.head != head.key);
        let mut state = self.shared.state.lock().expect("feed state poisoned");
        if state.drop_key(head.key) {
            drop(state);
            self.shared.bump();
        }
    }

    /// The request of `head` to `relay`, if it has one.
    fn request_of(subscription: &Subscription, relay: &RelayUrl) -> Option<RelayRequest> {
        subscription
            .requests()
            .snapshot()
            .iter()
            .find(|request| request.relay.url() == relay)
            .cloned()
    }

    /// Notes a frame of the head's answer, while the request has not reached its EOSE.
    fn head_event_seen(
        &self,
        key: Key,
        slot: &OnceLock<Weak<Subscription>>,
        id: EventId,
        relay: &RelayUrl,
    ) {
        let request = slot
            .get()
            .and_then(Weak::upgrade)
            .and_then(|subscription| Self::request_of(&subscription, relay));
        if request
            .as_ref()
            .is_some_and(|request| request.progress.snapshot().eose)
        {
            return;
        }
        let mut answers = self.answers.lock().expect("feed answers poisoned");
        let answer = answers
            .entry(Lane {
                head: key,
                relay: relay.clone(),
            })
            .or_default();
        if let Some(request) = request {
            answer.restart_unless(&request.filters);
        }
        answer.ids.push(id);
    }

    /// The head's relay answered: its cursor is now known, so a page that waited for it goes out.
    fn head_eose(self: &Arc<Self>, key: Key, subscription: &Subscription, relay: &RelayUrl) {
        let Some(request) = Self::request_of(subscription, relay) else {
            return;
        };
        let lane = Lane {
            head: key,
            relay: relay.clone(),
        };
        {
            let mut answers = self.answers.lock().expect("feed answers poisoned");
            let answer = answers.entry(lane.clone()).or_default();
            answer.restart_unless(&request.filters);
            answer.resolved = true;
        }
        self.retry(&lane);
    }

    fn head_subscription(&self, key: Key) -> Option<Arc<Subscription>> {
        self.heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .find(|head| head.key == key)
            .map(|head| Arc::clone(&head.subscription))
    }

    fn load_older(self: &Arc<Self>, count: usize) {
        let heads: Vec<_> = self
            .heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .map(|head| (head.key, Arc::clone(&head.subscription)))
            .collect();
        for (key, subscription) in heads {
            for request in subscription.requests().snapshot().iter() {
                self.page_relay(key, request, count);
            }
        }
    }

    /// The `created_at` of the newest-to-oldest answer's last event the feed holds: the relay's
    /// last readable frame. An id the feed does not hold (rejected, deleted) is passed over for
    /// the one before it. `None` when the answer is empty or none of it is readable.
    fn last_readable(&self, ids: &[EventId]) -> Option<Timestamp> {
        let state = self.shared.state.lock().expect("feed state poisoned");
        ids.iter()
            .rev()
            .find_map(|id| state.entries.get(id).map(|entry| entry.event.created_at))
    }

    /// Where the next page to `lane`'s relay starts.
    fn cursor(&self, lane: &Lane, request: &RelayRequest) -> Cursor {
        if !request.progress.snapshot().eose {
            return Cursor::Waiting;
        }
        // The last frame of a request that asks several filters says nothing about the others.
        let [_] = request.filters.as_ref() else {
            return Cursor::End;
        };
        let head = {
            let answers = self.answers.lock().expect("feed answers poisoned");
            match answers.get(lane) {
                Some(answer)
                    if answer.resolved && answer.filters.as_ref() == Some(&request.filters) =>
                {
                    answer.ids.clone()
                }
                _ => return Cursor::Waiting,
            }
        };
        let head = self.last_readable(&head);
        let (exhausted, paged) = self.pages.answered(lane);
        if exhausted {
            return Cursor::End;
        }
        [head, paged]
            .into_iter()
            .flatten()
            .min()
            .map_or(Cursor::End, Cursor::At)
    }

    /// Asks `request`'s relay for its next page, or remembers `count` to ask when the relay can
    /// be: its head request has not reached EOSE, or its previous page is in flight.
    fn page_relay(self: &Arc<Self>, head: Key, request: &RelayRequest, count: usize) {
        let lane = Lane {
            head,
            relay: request.relay.url().clone(),
        };
        // This call replaces an earlier one that was waiting.
        self.pages.take_wanted(&lane);
        if self.pages.in_flight(&lane) {
            self.pages.want(&lane, count);
            return;
        }
        let cursor = match self.cursor(&lane, request) {
            Cursor::At(cursor) => cursor,
            Cursor::End => return,
            Cursor::Waiting => {
                self.pages.want(&lane, count);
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
        if self.pages.asked(&lane) == Some((until, limit)) {
            let Some(below) = until.as_secs().checked_sub(1) else {
                return;
            };
            until = Timestamp::from_secs(below);
            limit = limit_at(until);
        }
        let pinned = self
            .scoped
            .scoped(Scope::new().with_exclusive_relays([lane.relay.clone()]));
        // The request has one filter (the cursor says so). A filter whose `since` is above the
        // cursor selects nothing older: it gets no page.
        let filter = request.filters[0].clone();
        if filter.since.is_some_and(|since| since > until) {
            return;
        }
        let filter = {
            let until = filter.until.map_or(until, |held| held.min(until));
            filter.until(until).limit(limit)
        };
        // The page keeps what it selects: events the cache already holds reach it from its
        // backfill, and the head observation, which a held event does not change, would never see
        // them.
        let key = Key {
            source: self.index,
            id: self.shared.next_key.fetch_add(1, Ordering::Relaxed),
        };
        self.shared
            .state
            .lock()
            .expect("feed state poisoned")
            .open(key);
        let slot: Arc<OnceLock<Arc<Subscription>>> = Arc::default();
        let done = Arc::new(AtomicBool::new(false));
        // The head's request to this relay changed while this page was built: it belongs to
        // filters the source no longer has. Registered before the page starts, so its answer
        // finds it.
        let page = Page {
            key,
            lane: lane.clone(),
            base: Arc::clone(&request.filters),
            subscription: Arc::clone(&slot),
            done: Arc::clone(&done),
        };
        let Some(subscription) = self.head_subscription(head) else {
            self.discard(page);
            return;
        };
        if let Some(page) = self.pages.add(page, &subscription.requests()) {
            self.discard(page);
            return;
        }
        let ids: Arc<Mutex<Vec<EventId>>> = Arc::default();
        let seen = Arc::clone(&ids);
        let (on_eose, on_closed) = (Arc::downgrade(self), Arc::downgrade(self));
        let (eose_lane, closed_lane) = (lane.clone(), lane);
        let (eose_ids, closed_ids) = (Arc::clone(&ids), ids);
        let (eose_done, closed_done) = (Arc::clone(&done), done);
        let page_subscription = Arc::new(
            pinned
                .subscribe(filter)
                .on_change(collector(&self.shared, key))
                .groupable(false)
                .on_event_seen(move |id, _| seen.lock().expect("feed page poisoned").push(id))
                .on_eose(move |subscription, _| {
                    if let Some(source) = on_eose.upgrade() {
                        source.page_answered(
                            (key, &eose_lane),
                            subscription,
                            (&eose_ids, &eose_done),
                            Some((until, limit)),
                        );
                    }
                })
                .on_closed(move |subscription, _, _| {
                    if let Some(source) = on_closed.upgrade() {
                        source.page_answered(
                            (key, &closed_lane),
                            subscription,
                            (&closed_ids, &closed_done),
                            None,
                        );
                    }
                })
                .start(),
        );
        let _ = slot.set(page_subscription);
        // Dropped by a change of the head's request while it started: end it now.
        if !self.pages.holds(key) {
            if let Some(subscription) = slot.get() {
                subscription.stop();
            }
            self.drop_page_key(key);
        }
    }

    /// Records what the page `key` to `lane` answered and closes its request, keeping its
    /// observation so a deletion of a paged event still arrives. `asked` is the page's `until` and
    /// `limit`, given when the relay reached EOSE: a page the relay refused is not recorded as
    /// asked, so it is asked again. An answer to a page dropped since is not recorded.
    fn page_answered(
        self: &Arc<Self>,
        (key, lane): (Key, &Lane),
        subscription: &Subscription,
        (ids, done): (&Mutex<Vec<EventId>>, &AtomicBool),
        asked: Option<(Timestamp, usize)>,
    ) {
        // The hooks run one at a time on the event worker, so this check needs no swap.
        if done.load(Ordering::Acquire) {
            return;
        }
        let ids = std::mem::take(&mut *ids.lock().expect("feed page poisoned"));
        let oldest = self.last_readable(&ids);
        self.pages.record(key, lane, oldest, asked);
        subscription.close();
        done.store(true, Ordering::Release);
        if asked.is_some() {
            self.retry(lane);
        }
    }

    /// Sends the page that `lane` was waiting for, if it was.
    fn retry(self: &Arc<Self>, lane: &Lane) {
        let Some(count) = self.pages.take_wanted(lane) else {
            return;
        };
        let Some(subscription) = self.head_subscription(lane.head) else {
            return;
        };
        for request in subscription.requests().snapshot().iter() {
            if request.relay.url() == &lane.relay {
                self.page_relay(lane.head, request, count);
            }
        }
    }

    /// Drops the pages of `head` whose relay left its requests or whose filters differ from the
    /// ones the page was built from, and the events only they selected; the other pages stay.
    fn reconcile(self: &Arc<Self>, head: Key) {
        let Some(subscription) = self.head_subscription(head) else {
            return;
        };
        for page in self.pages.retain(head, &subscription.requests()) {
            self.discard(page);
        }
        for lane in self.pages.wanted_lanes(head) {
            self.retry(&lane);
        }
    }

    /// Ends `page` and removes what only it held.
    fn discard(&self, page: Page) {
        if let Some(subscription) = page.subscription.get() {
            subscription.stop();
        }
        self.drop_page_key(page.key);
    }

    fn drop_page_key(&self, key: Key) {
        if self
            .shared
            .state
            .lock()
            .expect("feed state poisoned")
            .drop_key(key)
        {
            self.shared.bump();
        }
    }
}

impl Answer {
    /// Starts a new answer when the request's filters are not the ones this one belongs to.
    fn restart_unless(&mut self, filters: &Arc<[Filter]>) {
        if self.filters.as_ref() != Some(filters) {
            *self = Answer {
                filters: Some(Arc::clone(filters)),
                ..Answer::default()
            };
        }
    }
}

/// One relay's request of one head: the unit a cursor belongs to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Lane {
    head: Key,
    relay: RelayUrl,
}

struct Page {
    key: Key,
    lane: Lane,
    /// The filters of the head's request to the relay that the page was built from.
    base: Arc<[Filter]>,
    /// Set once the page's subscription has started.
    subscription: Arc<OnceLock<Arc<Subscription>>>,
    /// The page's relay demand is closed: its relay answered.
    done: Arc<AtomicBool>,
}

#[derive(Default)]
struct Pages(Mutex<PageSet>);

#[derive(Default)]
struct PageSet {
    pages: Vec<Page>,
    /// What the relays answered to this source's pages, dropped with the pages.
    lanes: BTreeMap<Lane, Answered>,
    /// The count of the latest `load_older` that could not be sent yet, per lane.
    wanted: BTreeMap<Lane, usize>,
}

/// What one lane's pages have answered.
#[derive(Default)]
struct Answered {
    /// The `created_at` of the last readable event of its latest page, the oldest of them all.
    oldest: Option<Timestamp>,
    /// Its latest page reached EOSE with nothing readable: it has nothing older for this source.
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
    /// Whether the lane's pages ended its history, and the oldest event they returned.
    fn answered(&self, lane: &Lane) -> (bool, Option<Timestamp>) {
        let set = self.0.lock().expect("feed pages poisoned");
        set.lanes.get(lane).map_or((false, None), |answered| {
            (answered.exhausted, answered.oldest)
        })
    }

    /// Records what the page `key` to `lane` answered, unless the page was dropped since.
    /// `asked` is given when the relay reached EOSE; with nothing readable it has nothing older.
    fn record(
        &self,
        key: Key,
        lane: &Lane,
        oldest: Option<Timestamp>,
        asked: Option<(Timestamp, usize)>,
    ) {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if !set.pages.iter().any(|page| page.key == key) {
            return;
        }
        let answered = set.lanes.entry(lane.clone()).or_default();
        answered.oldest = [answered.oldest, oldest].into_iter().flatten().min();
        answered.exhausted = asked.is_some() && oldest.is_none();
        if asked.is_some() {
            answered.asked = asked;
        }
    }

    fn holds(&self, key: Key) -> bool {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .pages
            .iter()
            .any(|page| page.key == key)
    }

    /// Keeps `page`, unless the head's request to its relay is not the one it was built from; then
    /// it is handed back. Reads the requests under the lock `retain` takes, so a page is either
    /// refused here or dropped there.
    fn add(&self, page: Page, requests: &Live<Arc<[RelayRequest]>>) -> Option<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if !requests
            .snapshot()
            .iter()
            .any(|request| request.relay.url() == &page.lane.relay && request.filters == page.base)
        {
            return Some(page);
        }
        set.pages.push(page);
        None
    }

    /// Takes out the pages of `head` whose relay is not among `requests` with the filters they
    /// were built from, and what the relays answered to them. Forgets the waits of relays that
    /// left.
    fn retain(&self, head: Key, requests: &Live<Arc<[RelayRequest]>>) -> Vec<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        let current = requests.snapshot();
        let present = |lane: &Lane, filters: &Arc<[Filter]>| {
            current
                .iter()
                .any(|request| request.relay.url() == &lane.relay && request.filters == *filters)
        };
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut set.pages)
            .into_iter()
            .partition(|page| page.lane.head != head || present(&page.lane, &page.base));
        set.pages = kept;
        let paged: BTreeSet<Lane> = set.pages.iter().map(|page| page.lane.clone()).collect();
        set.lanes
            .retain(|lane, _| lane.head != head || paged.contains(lane));
        set.wanted.retain(|lane, _| {
            lane.head != head
                || current
                    .iter()
                    .any(|request| request.relay.url() == &lane.relay)
        });
        dropped
    }

    /// Takes out every page of `head` and what its relays answered.
    fn take_head(&self, head: Key) -> Vec<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut set.pages)
            .into_iter()
            .partition(|page| page.lane.head == head);
        set.pages = kept;
        set.lanes.retain(|lane, _| lane.head != head);
        set.wanted.retain(|lane, _| lane.head != head);
        gone
    }

    /// The `until` and `limit` of the latest page to `lane` that reached EOSE.
    fn asked(&self, lane: &Lane) -> Option<(Timestamp, usize)> {
        let set = self.0.lock().expect("feed pages poisoned");
        set.lanes.get(lane).and_then(|answered| answered.asked)
    }

    fn in_flight(&self, lane: &Lane) -> bool {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .pages
            .iter()
            .any(|page| &page.lane == lane && !page.done.load(Ordering::Acquire))
    }

    /// Remembers that `lane` is to be paged by `count` when it can be, replacing an earlier
    /// count.
    fn want(&self, lane: &Lane, count: usize) {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .wanted
            .insert(lane.clone(), count);
    }

    fn take_wanted(&self, lane: &Lane) -> Option<usize> {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .wanted
            .remove(lane)
    }

    fn wanted_lanes(&self, head: Key) -> Vec<Lane> {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .wanted
            .keys()
            .filter(|lane| lane.head == head)
            .cloned()
            .collect()
    }

    /// Ends every page: its relay demand and its observation.
    fn stop_all(&self) {
        let mut set = self.0.lock().expect("feed pages poisoned");
        for page in std::mem::take(&mut set.pages) {
            if let Some(subscription) = page.subscription.get() {
                subscription.stop();
            }
        }
    }
}

struct Shared {
    state: Mutex<State>,
    revision: Value<u64>,
    next_key: AtomicU64,
}

impl Shared {
    fn bump(&self) {
        self.revision
            .set(self.revision.snapshot().wrapping_add(1))
            .expect("the feed's revision stays open while the feed exists");
    }
}

/// Which observation selected an event: one of a source's heads or one of its pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    id: u64,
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
    /// The observations that are open. A change from one not in it is late and is ignored.
    open: BTreeSet<Key>,
}

impl State {
    /// Applies one observation's change; whether the list differs afterwards.
    fn apply(&mut self, key: Key, change: ObservationChange) -> bool {
        if !self.open.contains(&key) {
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

    fn open(&mut self, key: Key) {
        self.open.insert(key);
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
        self.open.remove(&key);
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
