//! One ordered list of events merged from several subscriptions, with older pages on demand.
#![doc = include_str!("../README.md")]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use fava::{
    Connection, Filter, ObservationChange, RelayRequest, ReqState, SubscribeBuilder, Subscription,
};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, RelayUrl, Timestamp, matches_filter};
use tokio::sync::{Notify, watch};

mod sources;
#[doc(hidden)]
pub use sources::FeedSources;
use sources::Sources;

#[cfg(feature = "uniffi")]
mod uniffi;

/// Where one relay stands in paging one subscription of a feed: what [`Feed::relays`] lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayPaging {
    /// The source's index, assigned when it joins the feed and retained while it stays.
    pub subscription: usize,
    pub relay: RelayUrl,
    /// The relay's `EOSE` on the source's head request arrived. Without it the relay is not paged
    /// yet.
    pub head_answered: bool,
    /// How many older pages the relay has answered with `EOSE`.
    pub pages: usize,
    /// The `created_at` the next page asks up to: the second of the oldest event the relay has
    /// sent for this source, or now when the source's request asked for no stored events
    /// (`limit: 0`). `None` while the relay has not answered, and once it has no older history or
    /// is not paged.
    pub cursor: Option<Timestamp>,
    pub status: RelayStatus,
}

/// What a relay is doing for a source, as far as paging goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayStatus {
    /// No connection to the relay is open.
    NotConnected,
    /// The relay has not answered the head request, or a page is in flight.
    Loading,
    /// The relay answered and the next [`Feed::load_older`] asks it for a page.
    Ready,
    /// The relay has no older history for the source; `load_older` stops asking it.
    Ended,
    /// The relay's request asks several filters at once (routing can narrow one), so its last
    /// frame says nothing about the others: `load_older` does not page it.
    Unpaged,
    /// The relay closed a request with this `CLOSED` message: the head, or the latest page. A
    /// refused page is asked again by the next `load_older`.
    Closed(String),
}

impl RelayStatus {
    /// Which of several filters' statuses of one relay the relay shows: the one that needs the
    /// reader's attention most.
    fn rank(&self) -> u8 {
        match self {
            Self::Ended => 0,
            Self::Unpaged => 1,
            Self::Ready => 2,
            Self::Loading => 3,
            Self::NotConnected => 4,
            Self::Closed(_) => 5,
        }
    }
}

/// One step of the feed's list, in positions of the newest-first list.
///
/// Applied with [`apply`](Self::apply), in this order, to the list before the step, it gives the
/// list after it. The positions come from the transition the feed made, never from comparing two
/// lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedChange {
    /// Positions in the list before the step whose event left, highest first.
    pub removed: Vec<usize>,
    /// Positions in the list after the step whose event joined, lowest first, with that event.
    pub inserted: Vec<(usize, Arc<Event>)>,
    /// Positions in the list after the step whose event was replaced by its same-id upgrade.
    pub updated: Vec<(usize, Arc<Event>)>,
}

impl FeedChange {
    /// Turns the list before the step into the list after it.
    ///
    /// # Panics
    ///
    /// If `list` is not the list this change was made for.
    pub fn apply(&self, list: &mut Vec<Arc<Event>>) {
        for position in &self.removed {
            list.remove(*position);
        }
        for (position, event) in &self.inserted {
            list.insert(*position, Arc::clone(event));
        }
        for (position, event) in &self.updated {
            list[*position] = Arc::clone(event);
        }
    }
}

/// The steps of a feed's list as they happen: what [`Feed::changes`] returns.
///
/// Keeping this value keeps the feed open. Changes wait here until [`next`](Self::next) takes
/// them, so a value nobody awaits holds every change since the last call.
pub struct FeedChanges {
    queue: Arc<Queue>,
    _feed: Arc<Inner>,
}

impl FeedChanges {
    /// Waits until the list has changed, then takes every change waiting, in the order they
    /// happened. Applying them in turn to the list the previous call left (empty at first) gives
    /// the feed's list. The first call returns the whole list as insertions, as soon as it has an
    /// event. The vector is never empty.
    pub async fn next(&mut self) -> Vec<FeedChange> {
        loop {
            let waiting =
                std::mem::take(&mut *self.queue.waiting.lock().expect("feed queue poisoned"));
            if !waiting.is_empty() {
                return waiting;
            }
            self.queue.wake.notified().await;
        }
    }
}

/// A live, ordered list of the events of several subscriptions, and the way to load older ones.
///
/// Cloning shares the feed. The feed's subscriptions end when the last clone and the last
/// [`events`](Self::events) value are dropped. Requires a Tokio runtime.
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct Feed {
    inner: Arc<Inner>,
}

impl Feed {
    /// Starts the described subscriptions as the feed's own: one per filter of each builder,
    /// under the builder's scope, none grouped with another request. The callbacks a builder
    /// carries run beside the feed's, on every request the feed makes for it, pages included. The
    /// events already known reach [`events`](Self::events) before this returns.
    ///
    /// Takes an iterable of fixed builders or a lazy [`fava::SubscriptionSet`]. A changing set
    /// retains unchanged sources and their pages, opens new sources, and removes only the
    /// holders belonging to sources that left.
    pub fn new<I, K>(subscriptions: I) -> Self
    where
        I: FeedSources<K>,
    {
        subscriptions.into_feed()
    }

    fn create(
        open_sources: impl FnOnce(&Arc<Shared>, &watch::Receiver<()>) -> Arc<dyn Sources>,
    ) -> Self {
        let (end, ended) = watch::channel(());
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            revision: Value::new(0),
            relay_revision: Value::new(0),
            next_key: AtomicU64::new(1),
            boundary: Value::new(None),
            waiting: Mutex::new(None),
            sources: OnceLock::new(),
            phase: AtomicU8::new(OPEN),
        });
        let sources = open_sources(&shared, &ended);
        let _ = shared.sources.set(Arc::downgrade(&sources));
        shared.bump_relays();
        let events = shared.revision.live().map({
            let shared = Arc::clone(&shared);
            move |_| shared.state.lock().expect("feed state poisoned").list()
        });
        let relays = shared.relay_revision.live().map({
            let shared = Arc::clone(&shared);
            move |_| {
                shared
                    .sources()
                    .into_iter()
                    .flat_map(|source| source.relay_rows())
                    .collect::<Vec<_>>()
            }
        });
        let boundary = shared.boundary.live();
        // A row that appeared while no relay could page is paged for as soon as one can (A24).
        let (waker, mut ended) = (Arc::clone(&shared), ended.clone());
        let mut moved = boundary.changes();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = moved.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        waker.page_waiting();
                    }
                    _ = ended.changed() => break,
                }
            }
        });
        let inner = Arc::new(Inner {
            shared,
            sources,
            events,
            relays,
            boundary,
            _end: end,
        });
        Self { inner }
    }

    /// Where each relay stands in paging each source: a row per source and relay the source asks
    /// something of, sources by their stable index and relays by URL. It follows the relays'
    /// answers, connections and refusals, and the pages. A source with several filters has one
    /// row per relay: its position is the oldest of the filters', and its status the one needing
    /// attention most. Keeping this value keeps the feed open.
    pub fn relays(&self) -> Live<Vec<RelayPaging>> {
        self.inner
            .relays
            .clone()
            .keep_alive(Arc::clone(&self.inner))
    }

    /// The `created_at` of the row whose appearance means the list needs older events (A22): the
    /// newest cursor among the relays that can page, which is the oldest event that relay sent.
    /// [`load_older`](Self::load_older) asks those relays, and
    /// [`row_appeared`](Self::row_appeared) is the call that compares a row with it: each page
    /// moves the boundary to the next relay. `None` when no relay can page now. Keeping this value
    /// keeps the feed open.
    pub fn boundary(&self) -> Live<Option<Timestamp>> {
        self.inner
            .boundary
            .clone()
            .keep_alive(Arc::clone(&self.inner))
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

    /// The steps of the list, for a holder of a copy of it that applies them. [`events`](Self::events)
    /// is the list to read and compose; this is the list to keep elsewhere, at a cost that follows
    /// what changed.
    pub fn changes(&self) -> FeedChanges {
        let queue = self
            .inner
            .shared
            .state
            .lock()
            .expect("feed state poisoned")
            .listen();
        FeedChanges {
            queue,
            _feed: Arc::clone(&self.inner),
        }
    }

    /// Asks for up to `count` events older than the [`boundary`](Self::boundary), from the relays
    /// at it (the ones whose oldest event is the newest). Each relay is asked on its own, from the
    /// last event it sent before its EOSE on the source's head request and on earlier pages,
    /// whatever else the cache holds from it, so a relay with a deeper history is not skipped past
    /// by one with a shallower one. The list keeps every event received, sorted by time: a page
    /// from a relay whose events are older than another relay's boundary lands below it. The events join [`events`](Self::events) when they arrive, and pages add up
    /// across calls.
    ///
    /// A relay whose head request or previous page has not reached EOSE yet is not asked now: the
    /// call waits for it and asks as soon as it can, and a later call replaces the count of one
    /// still waiting. A relay that repeats its previous page is asked once more one second below
    /// it; if that returns nothing, or a page returns nothing readable, the relay has no older
    /// history for the source and is not asked again.
    ///
    /// A deleted event is not replaced by an older one. A relay that leaves the source's relays
    /// drops the pages it had. A filter change keeps the pages: each is replaced by one that
    /// re-reads the cache for its window and keeps the events it held that still match, and
    /// `load_older` goes on from the relay's cursor. Older events that only the new filter
    /// selects, and only a relay holds, are not fetched into the pages already loaded.
    pub fn load_older(&self, count: usize) {
        self.inner.shared.load_older(count);
    }

    /// Closes discovery, heads and pages to relay work. Their observations keep following
    /// locally available events. A source that joins later also starts without relay work.
    pub fn close(&self) {
        if self
            .inner
            .shared
            .phase
            .compare_exchange(OPEN, CLOSED, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        self.inner.sources.close();
        self.inner.shared.bump_relays();
    }

    /// Stops discovery and every head and page, retaining the last list. Later source changes
    /// and paging calls do nothing. Valid after [`close`](Self::close).
    pub fn stop(&self) {
        if self.inner.shared.phase.swap(STOPPED, Ordering::AcqRel) == STOPPED {
            return;
        }
        self.inner.sources.stop();
        self.inner.shared.bump_relays();
    }

    /// The one call a view makes when a row appears on screen (A24): `created_at` is the row's
    /// `created_at` and `page_size` the `count` of the page it may ask for. When the row is at or
    /// older than the [`boundary`](Self::boundary) this is [`load_older`](Self::load_older)
    /// `(page_size)`. When no relay can page yet it is remembered, and the first boundary that
    /// appears after it is compared with the oldest row remembered, so a list that fits the screen
    /// before its relays answer still pages. A row newer than the boundary does nothing.
    pub fn row_appeared(&self, created_at: Timestamp, page_size: usize) {
        let shared = &self.inner.shared;
        if !shared.is_open() {
            return;
        }
        let boundary = {
            let mut waiting = shared.waiting.lock().expect("feed waiting poisoned");
            // Under the lock, so a boundary that appears now finds the row.
            let boundary = shared.boundary_now();
            if boundary.is_none() {
                let oldest = waiting.map_or(created_at, |(oldest, _)| oldest.min(created_at));
                *waiting = Some((oldest, page_size));
            }
            boundary
        };
        if boundary.is_some_and(|boundary| created_at <= boundary) {
            shared.load_older(page_size);
        }
    }
}

/// Opens one builder: a head subscription per filter handle the caller gave, each riding that
/// handle, so a change the caller makes moves the head with nothing else to do.
fn open(
    shared: &Arc<Shared>,
    ended: &watch::Receiver<()>,
    index: usize,
    builder: SubscribeBuilder,
) -> Arc<OpenSource> {
    // The feed needs every relay's answer to page from, and a relay skipped for a recent check
    // sends nothing: heads and pages are never grouped and never skip a relay.
    let builder = builder.groupable(false).without_accepted_staleness();
    let filters = builder.filters().to_vec();
    let open = Arc::new(OpenSource {
        shared: Arc::clone(shared),
        ended: ended.clone(),
        index,
        builder,
        heads: Mutex::default(),
        answers: Mutex::default(),
        pages: Pages::default(),
        active: AtomicBool::new(true),
        watching: Mutex::default(),
    });
    for filter in filters {
        open.open_head(filter);
    }
    open
}

/// `filter` limited to a page's window: up to `until`, the newest `limit`.
fn bounded(filter: &FilterSnapshot, until: Timestamp, limit: usize) -> FilterSnapshot {
    let until = filter.until.map_or(until, |held| held.min(until));
    filter.clone().until(until).limit(limit)
}

/// What a page replaced after its relay's request changed reads for the `request` filters: each
/// bounded to the page's window, and for each an unlimited copy restricted to the events the page
/// already held, so held events that still match stay (A21).
fn replacement(
    request: &[FilterSnapshot],
    until: Timestamp,
    limit: usize,
    held: &BTreeSet<EventId>,
) -> Vec<FilterSnapshot> {
    let mut filters = Vec::new();
    for filter in request {
        filters.push(bounded(filter, until, limit));
        let kept: BTreeSet<EventId> = match &filter.ids {
            Some(ids) => ids.intersection(held).copied().collect(),
            None => held.clone(),
        };
        if !kept.is_empty() {
            let mut copy = filter.clone();
            copy.until = Some(filter.until.map_or(until, |held| held.min(until)));
            copy.limit = Some(kept.len());
            copy.ids = Some(kept);
            filters.push(copy);
        }
    }
    filters
}

/// A fixed `Filter` for each one-instant filter: every set field through the setter of its name.
fn handles(filters: &[FilterSnapshot]) -> Vec<Filter> {
    filters
        .iter()
        .map(|snapshot| {
            let filter = Filter::new();
            if let Some(ids) = &snapshot.ids {
                filter.ids(ids.clone());
            }
            if let Some(authors) = &snapshot.authors {
                filter.authors(authors.clone());
            }
            if let Some(kinds) = &snapshot.kinds {
                filter.kinds(kinds.clone());
            }
            for (letter, values) in &snapshot.generic_tags {
                filter.custom_tags(*letter, values.clone());
            }
            if let Some(since) = snapshot.since {
                filter.since(since);
            }
            if let Some(until) = snapshot.until {
                filter.until(until);
            }
            if let Some(limit) = snapshot.limit {
                filter.limit(limit);
            }
            filter
        })
        .collect()
}

/// The callback that feeds the observation `key` into the feed.
fn collector(shared: &Arc<Shared>, key: Key) -> impl Fn(ObservationChange) + Send + Sync + 'static {
    let shared = Arc::clone(shared);
    move |change| {
        if shared.is_stopped() {
            return;
        }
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
    shared: Arc<Shared>,
    sources: Arc<dyn Sources>,
    events: Live<Vec<Arc<Event>>>,
    relays: Live<Vec<RelayPaging>>,
    boundary: Live<Option<Timestamp>>,
    /// Dropped with the feed: the tasks watching it stop.
    _end: watch::Sender<()>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shared.phase.store(STOPPED, Ordering::Release);
        self.sources.stop();
    }
}

/// One filter of a source, read from every relay the source asks: the newest events, then live
/// arrivals. It is its own request, never grouped, so what a relay sent on it is the answer to
/// this filter alone.
struct Head {
    key: Key,
    subscription: Arc<Subscription>,
}

/// Wakes [`Feed::relays`] when a request's progress or its relay's connection changes, which no
/// callback reports. Dropping it ends the watching.
struct RequestWatch(Vec<tokio::task::JoinHandle<()>>);

impl RequestWatch {
    fn of(shared: &Arc<Shared>, requests: &[RelayRequest]) -> Self {
        Self(
            requests
                .iter()
                .map(|request| {
                    let shared = Arc::clone(shared);
                    let (mut progress, mut connection) = (
                        request.progress.changes(),
                        request.relay.connection().changes(),
                    );
                    tokio::spawn(async move {
                        loop {
                            let ended = tokio::select! {
                                changed = progress.changed() => changed.is_err(),
                                changed = connection.changed() => changed.is_err(),
                            };
                            if ended {
                                break;
                            }
                            shared.bump_relays();
                        }
                    })
                })
                .collect(),
        )
    }
}

impl Drop for RequestWatch {
    fn drop(&mut self) {
        for watch in &self.0 {
            watch.abort();
        }
    }
}

/// What one relay sent on a head request before its EOSE.
#[derive(Default)]
struct Answer {
    /// The filters of the request the answer belongs to; another set starts a new answer.
    filters: Option<Arc<[FilterSnapshot]>>,
    /// The `created_at` of the last verified event the relay sent that matches the request's
    /// filter, until the EOSE.
    last: Option<Timestamp>,
    /// The EOSE arrived for `filters`.
    resolved: bool,
}

struct OpenSource {
    shared: Arc<Shared>,
    ended: watch::Receiver<()>,
    index: usize,
    /// The caller's description: its scope, its filters and the callbacks that run beside the
    /// feed's. Every head and page starts from a clone of it.
    builder: SubscribeBuilder,
    heads: Mutex<Vec<Head>>,
    /// What each relay answered on each head, by head key.
    answers: Mutex<BTreeMap<Lane, Answer>>,
    pages: Pages,
    active: AtomicBool,
    watching: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl OpenSource {
    /// Opens the head that rides `filter`, the caller's own handle.
    fn open_head(self: &Arc<Self>, filter: Filter) {
        if self.shared.is_stopped() || !self.active.load(Ordering::Acquire) {
            return;
        }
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
        let builder = self
            .builder
            .clone()
            .with_filters(filter)
            .on_change(collector(&self.shared, key))
            .on_event_seen(move |event, relay| {
                if let Some(source) = seen_in.upgrade() {
                    source.head_event_seen(key, &seen_slot, event, relay);
                }
            })
            .on_eose(move |subscription, relay| {
                if let Some(source) = eose_in.upgrade() {
                    source.head_eose(key, subscription, relay);
                }
            });
        let subscription = Arc::new(if self.shared.is_open() {
            builder.start()
        } else {
            builder.start_closed()
        });
        let _ = slot.set(Arc::downgrade(&subscription));
        // The pages depend on the requests the head sends, which follow a filter change only after
        // the subscription's debounce, and which are set again on a route refresh whether or not
        // they changed: `reconcile` drops the pages whose relay left and closes the ones still
        // waiting for a relay that now has other filters.
        let mut changes = subscription.requests().changes();
        let mut selected = subscription.filters().changes();
        let mut requests_open = true;
        let mut _watching = RequestWatch::of(&self.shared, &subscription.requests().snapshot());
        self.heads.lock().expect("feed heads poisoned").push(Head {
            key,
            subscription: Arc::clone(&subscription),
        });
        if self.shared.is_stopped() || !self.active.load(Ordering::Acquire) {
            subscription.stop();
        } else if !self.shared.is_open() {
            subscription.close();
        }
        let (watcher, mut ended) = (Arc::downgrade(self), self.ended.clone());
        let watching = tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = changes.changed(), if requests_open => {
                        if changed.is_err() {
                            requests_open = false;
                            continue;
                        }
                        let Some(watcher) = watcher.upgrade() else { break; };
                        if !watcher.active.load(Ordering::Acquire) { break; }
                        watcher.reconcile(key);
                        if let Some(subscription) = watcher.head_subscription(key) {
                            _watching =
                                RequestWatch::of(&watcher.shared, &subscription.requests().snapshot());
                        }
                        watcher.shared.bump_relays();
                    }
                    changed = selected.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let Some(watcher) = watcher.upgrade() else { break; };
                        if !watcher.active.load(Ordering::Acquire) { break; }
                        watcher.reconcile_closed(key);
                    }
                    _ = ended.changed() => break,
                }
            }
        });
        self.watching
            .lock()
            .expect("feed watchers poisoned")
            .push(watching);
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

    /// Notes a verified event of the head's answer, while the request has not reached its EOSE.
    /// An event the request's filters do not select says nothing of how far the relay got.
    ///
    /// A relay on the same machine can answer before the subscription publishes the request, or
    /// before `open_head` has set `slot`. The event is then noted for the request's first filters,
    /// which the answer adopts once the request is known ([`Answer::restart_unless`]): the only
    /// filters it can belong to.
    fn head_event_seen(
        &self,
        key: Key,
        slot: &OnceLock<Weak<Subscription>>,
        event: &Event,
        relay: &RelayUrl,
    ) {
        let request = slot
            .get()
            .and_then(Weak::upgrade)
            .and_then(|subscription| Self::request_of(&subscription, relay));
        if let Some(request) = &request
            && (request.progress.snapshot().eose
                || !request
                    .filters
                    .iter()
                    .any(|filter| matches_filter(event, filter)))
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
        if let Some(request) = &request {
            answer.restart_unless(&request.filters);
        }
        answer.last = Some(event.created_at);
    }

    /// The head's relay answered: its cursor is now known, so a page that waited for it goes out.
    /// The request may not be published yet, as in [`Self::head_event_seen`].
    fn head_eose(self: &Arc<Self>, key: Key, subscription: &Subscription, relay: &RelayUrl) {
        let request = Self::request_of(subscription, relay);
        let lane = Lane {
            head: key,
            relay: relay.clone(),
        };
        {
            let mut answers = self.answers.lock().expect("feed answers poisoned");
            let answer = answers.entry(lane.clone()).or_default();
            if let Some(request) = &request {
                answer.restart_unless(&request.filters);
            }
            answer.resolved = true;
        }
        self.shared.bump_relays();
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

    fn load_older(self: &Arc<Self>, count: usize, boundary: Option<Timestamp>) {
        let heads: Vec<_> = self
            .heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .map(|head| (head.key, Arc::clone(&head.subscription)))
            .collect();
        for (key, subscription) in heads {
            for request in subscription.requests().snapshot().iter() {
                self.page_relay(key, request, count, boundary);
            }
        }
    }

    /// Where the next page to `lane`'s relay starts.
    fn cursor(&self, lane: &Lane, request: &RelayRequest) -> Cursor {
        if !request.progress.snapshot().eose {
            return Cursor::Waiting;
        }
        // The last frame of a request that asks several filters says nothing about the others.
        let [filter] = request.filters.as_ref() else {
            return Cursor::Unpaged;
        };
        let head = {
            let answers = self.answers.lock().expect("feed answers poisoned");
            match answers.get(lane) {
                Some(answer) if answer.resolved && answer.belongs_to(&request.filters) => {
                    answer.last
                }
                _ => return Cursor::Waiting,
            }
        };
        // A request that asked for no stored events (`limit: 0`) says nothing of older history:
        // its relay is paged down from now.
        let head = head.or_else(|| (filter.limit == Some(0)).then(Timestamp::now));
        let (exhausted, paged) = self.pages.answered(lane);
        if exhausted {
            return Cursor::Ended;
        }
        [head, paged]
            .into_iter()
            .flatten()
            .min()
            .map_or(Cursor::Ended, Cursor::At)
    }

    /// The rows of [`Feed::relays`] for this source: one per relay any head asks.
    fn relay_rows(&self) -> Vec<RelayPaging> {
        let heads: Vec<_> = self
            .heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .map(|head| (head.key, Arc::clone(&head.subscription)))
            .collect();
        let mut lanes: BTreeMap<RelayUrl, Vec<LaneFacts>> = BTreeMap::new();
        for (key, subscription) in heads {
            let requests = subscription.requests().snapshot();
            for request in requests.iter() {
                let lane = Lane {
                    head: key,
                    relay: request.relay.url().clone(),
                };
                lanes
                    .entry(lane.relay.clone())
                    .or_default()
                    .push(self.lane_facts(&lane, request));
            }
        }
        lanes
            .into_iter()
            .map(|(relay, lanes)| {
                let status = lanes
                    .iter()
                    .map(|lane| &lane.status)
                    .max_by_key(|status| status.rank())
                    .cloned()
                    .unwrap_or(RelayStatus::Ready);
                RelayPaging {
                    subscription: self.index,
                    relay,
                    head_answered: lanes.iter().all(|lane| lane.answered),
                    pages: lanes.iter().map(|lane| lane.pages).sum(),
                    cursor: lanes.iter().filter_map(|lane| lane.cursor).min(),
                    status,
                }
            })
            .collect()
    }

    /// Adds this source's relays to the boundary (A22): the newest cursor of a relay that can page
    /// now, of one whose last page was refused, and of one with a page in flight.
    fn cursors(&self, votes: &mut Votes) {
        let heads: Vec<_> = self
            .heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .map(|head| (head.key, Arc::clone(&head.subscription)))
            .collect();
        for (key, subscription) in heads {
            for request in subscription.requests().snapshot().iter() {
                let lane = Lane {
                    head: key,
                    relay: request.relay.url().clone(),
                };
                let facts = self.lane_facts(&lane, request);
                let Some(cursor) = facts.cursor else {
                    continue;
                };
                match facts.status {
                    RelayStatus::Ready => votes.ready = votes.ready.max(Some(cursor)),
                    RelayStatus::Closed(_) => votes.refused = votes.refused.max(Some(cursor)),
                    RelayStatus::Loading => votes.in_flight = votes.in_flight.max(Some(cursor)),
                    _ => {}
                }
            }
        }
    }

    /// What one head's request to one relay shows of paging.
    fn lane_facts(&self, lane: &Lane, request: &RelayRequest) -> LaneFacts {
        let progress = request.progress.snapshot();
        let cursor = self.cursor(lane, request);
        let answered = !matches!(cursor, Cursor::Waiting);
        let (pages, refused) = self.pages.facts(lane);
        let status = if *request.relay.connection().snapshot() != Connection::Connected {
            RelayStatus::NotConnected
        } else if let ReqState::Closed(message) = &progress.state {
            RelayStatus::Closed(message.clone())
        } else if self.pages.in_flight(lane) {
            RelayStatus::Loading
        } else if let Some(message) = refused {
            RelayStatus::Closed(message)
        } else if !answered {
            RelayStatus::Loading
        } else {
            match cursor {
                Cursor::At(_) => RelayStatus::Ready,
                Cursor::Unpaged => RelayStatus::Unpaged,
                Cursor::Ended | Cursor::Waiting => RelayStatus::Ended,
            }
        };
        LaneFacts {
            answered,
            pages,
            cursor: match cursor {
                Cursor::At(at) => Some(at),
                _ => None,
            },
            status,
        }
    }

    /// Asks `request`'s relay for its next page, or remembers `count` to ask when the relay can
    /// be: its head request has not reached EOSE, or its previous page is in flight.
    fn page_relay(
        self: &Arc<Self>,
        head: Key,
        request: &RelayRequest,
        count: usize,
        boundary: Option<Timestamp>,
    ) {
        if !self.shared.is_open() || !self.active.load(Ordering::Acquire) {
            return;
        }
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
            Cursor::Ended | Cursor::Unpaged => return,
            Cursor::Waiting => {
                self.pages.want(&lane, count);
                return;
            }
        };
        // Only the relays at the boundary are asked (A22): the others are deeper than the list
        // needs, and wait until they are the newest.
        if boundary != Some(cursor) {
            return;
        }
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
        // The request has one filter (the cursor says so). A filter whose `since` is above the
        // cursor selects nothing older: it gets no page.
        let filter = request.filters[0].clone();
        if filter.since.is_some_and(|since| since > until) {
            return;
        }
        let filter = bounded(&filter, until, limit);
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
        let slot = PageSlot::default();
        let done = Arc::new(Done::default());
        // The head's request to this relay changed while this page was built: it belongs to
        // filters the source no longer has. Registered before the page starts, so its answer
        // finds it.
        let page = Page {
            key,
            lane: lane.clone(),
            base: Arc::clone(&request.filters),
            count,
            until,
            limit,
            subscription: Arc::clone(&slot),
            done: Arc::clone(&done),
        };
        let Some(subscription) = self.head_subscription(head) else {
            self.discard(page);
            return;
        };
        if let Some(page) = self.pages.add(page, &subscription.requests(), &self.active) {
            self.discard(page);
            return;
        }
        self.shared.bump_relays();
        // The last verified event the page's relay sent that the page selects.
        let last: Arc<Mutex<Option<Timestamp>>> = Arc::default();
        let seen = Arc::clone(&last);
        let selects = filter.clone();
        let (on_eose, on_closed) = (Arc::downgrade(self), Arc::downgrade(self));
        let pinned = lane.relay.clone();
        // The page is a fixed list of filters. When the head's request to its relay changes,
        // `reconcile` replaces the page by one over the new request (A21).
        let window = handles(&[filter]);
        let (eose_lane, closed_lane) = (lane.clone(), lane);
        let (eose_ids, closed_ids) = (Arc::clone(&last), last);
        let done_check = Arc::clone(&done);
        let (eose_done, closed_done) = (Arc::clone(&done), done);
        let page_subscription = Arc::new(
            self.builder
                .clone()
                .only_on_relays([pinned])
                .with_filters(window)
                .on_change(collector(&self.shared, key))
                .on_event_seen(move |event, _| {
                    if matches_filter(event, &selects) {
                        *seen.lock().expect("feed page poisoned") = Some(event.created_at);
                    }
                })
                .on_eose(move |subscription, _| {
                    if let Some(source) = on_eose.upgrade() {
                        source.page_answered(
                            (key, &eose_lane),
                            subscription,
                            (&eose_ids, &eose_done),
                            Ok((until, limit)),
                        );
                    }
                })
                .on_closed(move |subscription, _, message| {
                    if let Some(source) = on_closed.upgrade() {
                        source.page_answered(
                            (key, &closed_lane),
                            subscription,
                            (&closed_ids, &closed_done),
                            Err(message.to_owned()),
                        );
                    }
                })
                .start(),
        );
        self.attach(key, (&slot, &done_check), page_subscription);
    }

    /// Hands the started subscription to its page. A change of the head's request while the page
    /// started may have dropped it, or marked it done before the slot was set, so nothing closed
    /// its REQ: do both now.
    fn attach(
        &self,
        key: Key,
        (slot, done): (&OnceLock<Arc<Subscription>>, &Done),
        s: Arc<Subscription>,
    ) {
        let _ = slot.set(s);
        let Some(subscription) = slot.get() else {
            return;
        };
        if !self.pages.holds(key) {
            subscription.stop();
            self.drop_page_key(key);
        } else if self.shared.is_stopped() || !self.active.load(Ordering::Acquire) {
            subscription.stop();
        } else if !self.shared.is_open() || done.is_set() {
            subscription.close();
        }
    }

    /// Records what the page `key` to `lane` answered and closes its request, keeping its
    /// observation so a deletion of a paged event still arrives. `answer` is the page's `until`
    /// and `limit` when the relay reached EOSE, or the relay's `CLOSED` message: a page the relay
    /// refused is not recorded as asked, so it is asked again. An answer to a page dropped since
    /// is not recorded.
    fn page_answered(
        self: &Arc<Self>,
        (key, lane): (Key, &Lane),
        subscription: &Subscription,
        (seen, done): (&Mutex<Option<Timestamp>>, &Done),
        answer: Result<(Timestamp, usize), String>,
    ) {
        // The hooks run one at a time on the event worker, so this check needs no swap.
        if done.is_set() {
            return;
        }
        let last = seen.lock().expect("feed page poisoned").take();
        let reached = answer.is_ok();
        // A page that got no deeper than its own cursor leaves the boundary where it was, and the
        // app pages when the boundary moves: ask again at once (A22). The repeat rule (A8) turns
        // a page that would repeat into the probe one second below, and the probe into the end.
        let stuck = match (&answer, last) {
            (Ok((until, _)), Some(last)) => last >= *until,
            _ => false,
        };
        let count = stuck.then(|| self.pages.count_of(key)).flatten();
        self.pages.record(key, lane, last, answer);
        subscription.close();
        done.flag.store(true, Ordering::Release);
        self.shared.bump_relays();
        if let Some(count) = count {
            self.pages.want(lane, count);
        }
        if reached {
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
                self.page_relay(lane.head, request, count, self.shared.boundary_now());
            }
        }
    }

    /// Drops the pages of `head` whose relay left its requests, and the events only they selected,
    /// and replaces the pages whose relay's filters differ from the ones the page was built from;
    /// the other pages stay.
    fn reconcile(self: &Arc<Self>, head: Key) {
        if !self.shared.is_open() || !self.active.load(Ordering::Acquire) {
            return;
        }
        let Some(subscription) = self.head_subscription(head) else {
            return;
        };
        for page in self.pages.retain(head, &subscription.requests()) {
            self.discard(page);
        }
        for stale in self.pages.take_stale(head, &subscription.requests()) {
            self.replace(stale);
        }
        self.shared.bump_relays();
        for lane in self.pages.wanted_lanes(head) {
            self.retry(&lane);
        }
    }

    /// Closed heads still commit live filter changes. Reapply those criteria to every retained
    /// page at its existing relay and window, independently of the now-empty demand view.
    fn reconcile_closed(&self, head: Key) {
        if self.shared.is_open() || self.shared.is_stopped() || !self.active.load(Ordering::Acquire)
        {
            return;
        }
        let Some(subscription) = self.head_subscription(head) else {
            return;
        };
        let filters = Arc::from(subscription.filters().snapshot().as_slice());
        for stale in self.pages.take_changed_filters(head, filters) {
            self.replace(stale);
        }
    }

    /// Swaps the page `stale.key` for an observation over the new source criteria, in the same
    /// slot: same `until` and `limit`, no relay work, the held events that still match kept
    /// (A21). The replacement starts before the old page stops, so an event both select never
    /// leaves the list. The old page was marked done: a page still waiting for its answer asked
    /// the old filters, so its REQ ends with it and nothing is recorded.
    fn replace(&self, stale: Stale) {
        if !self.active.load(Ordering::Acquire) || self.shared.is_stopped() {
            return;
        }
        let held = self
            .shared
            .state
            .lock()
            .expect("feed state poisoned")
            .held_by(stale.key);
        let filters = replacement(&stale.filters, stale.until, stale.limit, &held);
        let key = Key {
            source: self.index,
            id: self.shared.next_key.fetch_add(1, Ordering::Relaxed),
        };
        self.shared
            .state
            .lock()
            .expect("feed state poisoned")
            .open(key);
        let builder = self
            .builder
            .clone()
            .only_on_relays([stale.lane.relay.clone()])
            .use_relays(false)
            .with_filters(handles(&filters))
            .on_change(collector(&self.shared, key));
        let subscription = Arc::new(if self.shared.is_open() {
            builder.start()
        } else {
            builder.start_closed()
        });
        match self
            .pages
            .swap(stale.key, key, stale.filters, Arc::clone(&subscription))
        {
            Some((old_key, old)) => {
                // A page still starting is stopped by `attach` once its slot is set.
                if let Some(old) = old.get() {
                    old.stop();
                }
                self.drop_page_key(old_key);
            }
            // The page was dropped while the replacement started.
            None => {
                subscription.stop();
                self.drop_page_key(key);
            }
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

    fn close(&self) {
        let heads: Vec<_> = self
            .heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .map(|head| (head.key, Arc::clone(&head.subscription)))
            .collect();
        for (_, subscription) in &heads {
            subscription.close();
        }
        self.pages.close_all();
        for (head, _) in heads {
            self.reconcile_closed(head);
        }
    }

    fn stop(&self) {
        self.active.store(false, Ordering::Release);
        for watching in std::mem::take(&mut *self.watching.lock().expect("feed watchers poisoned"))
        {
            watching.abort();
        }
        let heads: Vec<_> = self
            .heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .map(|head| Arc::clone(&head.subscription))
            .collect();
        for subscription in heads {
            subscription.stop();
        }
        self.pages.stop_all();
    }

    /// Releases a source's membership, without removing any of its events from the cache.
    fn remove(&self) {
        self.active.store(false, Ordering::Release);
        let mut keys: Vec<_> = self
            .heads
            .lock()
            .expect("feed heads poisoned")
            .iter()
            .map(|head| head.key)
            .collect();
        keys.extend(self.pages.keys());
        self.stop();
        let mut changed = false;
        {
            let mut state = self.shared.state.lock().expect("feed state poisoned");
            for key in keys {
                changed |= state.drop_key(key);
            }
        }
        if changed {
            self.shared.bump();
        }
    }
}

impl Drop for OpenSource {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Answer {
    /// Whether the answer is for a request with `filters`: one noted before its request was known
    /// is for the first filters the request has.
    fn belongs_to(&self, filters: &Arc<[FilterSnapshot]>) -> bool {
        self.filters.as_ref().is_none_or(|own| own == filters)
    }

    /// Starts a new answer when the request's filters are not the ones this one belongs to. An
    /// answer noted before its request was known adopts the filters.
    fn restart_unless(&mut self, filters: &Arc<[FilterSnapshot]>) {
        match &self.filters {
            None => self.filters = Some(Arc::clone(filters)),
            Some(own) if own == filters => {}
            Some(_) => {
                *self = Answer {
                    filters: Some(Arc::clone(filters)),
                    ..Answer::default()
                };
            }
        }
    }
}

/// One relay's request of one head: the unit a cursor belongs to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Lane {
    head: Key,
    relay: RelayUrl,
}

/// Where a page's subscription lands once it has started.
type PageSlot = Arc<OnceLock<Arc<Subscription>>>;

struct Page {
    /// The observation that holds the page's events; a replacement takes a new one.
    key: Key,
    lane: Lane,
    /// The unbounded source criteria this page reads under, updated on replacement. While the
    /// feed asks relays these are its relay's request filters; after close they follow the head's
    /// committed observation filters.
    base: Arc<[FilterSnapshot]>,
    /// The window the page reads: up to `until`, the newest `limit`.
    until: Timestamp,
    limit: usize,
    /// The `count` of the `load_older` that asked it.
    count: usize,
    /// Set once the page's subscription has started.
    subscription: PageSlot,
    /// The page's relay demand is closed: its relay answered.
    done: Arc<Done>,
}

/// A page whose source criteria changed, to be replaced by one over `filters`.
struct Stale {
    key: Key,
    lane: Lane,
    filters: Arc<[FilterSnapshot]>,
    until: Timestamp,
    limit: usize,
}

/// Whether a page's relay demand is closed.
#[derive(Default)]
struct Done {
    flag: AtomicBool,
}

impl Done {
    fn is_set(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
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
    /// How many of its pages reached EOSE.
    loaded: usize,
    /// The `CLOSED` message of its latest page, until a later page reaches EOSE.
    refused: Option<String>,
}

/// Where the next page to a relay starts.
enum Cursor {
    /// The head's request has not reached EOSE: the relay has not answered yet.
    Waiting,
    /// The relay has nothing older for this source.
    Ended,
    /// The relay's request asks several filters: it is not paged.
    Unpaged,
    /// The latest `created_at` the page may reach.
    At(Timestamp),
}

/// What one head's request to one relay shows, before the rows of a source fold its heads.
struct LaneFacts {
    answered: bool,
    pages: usize,
    cursor: Option<Timestamp>,
    status: RelayStatus,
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
    /// `answer` is the page's `until` and `limit` when the relay reached EOSE (with nothing
    /// readable it has nothing older), or its `CLOSED` message.
    fn record(
        &self,
        key: Key,
        lane: &Lane,
        oldest: Option<Timestamp>,
        answer: Result<(Timestamp, usize), String>,
    ) {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if !set.pages.iter().any(|page| page.key == key) {
            return;
        }
        let answered = set.lanes.entry(lane.clone()).or_default();
        answered.oldest = [answered.oldest, oldest].into_iter().flatten().min();
        match answer {
            Ok(asked) => {
                answered.exhausted = oldest.is_none();
                answered.asked = Some(asked);
                answered.loaded += 1;
                answered.refused = None;
            }
            Err(message) => {
                answered.exhausted = false;
                answered.refused = Some(message);
            }
        }
    }

    /// How many pages of `lane` reached EOSE, and the `CLOSED` message of its latest page if the
    /// relay refused it.
    fn facts(&self, lane: &Lane) -> (usize, Option<String>) {
        let set = self.0.lock().expect("feed pages poisoned");
        set.lanes.get(lane).map_or((0, None), |answered| {
            (answered.loaded, answered.refused.clone())
        })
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
    fn add(
        &self,
        page: Page,
        requests: &Live<Arc<[RelayRequest]>>,
        active: &AtomicBool,
    ) -> Option<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        if !active.load(Ordering::Acquire)
            || !requests.snapshot().iter().any(|request| {
                request.relay.url() == &page.lane.relay && request.filters == page.base
            })
        {
            return Some(page);
        }
        set.pages.push(page);
        None
    }

    /// Takes out the pages of `head` whose relay is not among `requests`, and what the relays
    /// answered to them. Forgets the waits of relays that left. A relay whose filters changed
    /// keeps its pages (A20).
    fn retain(&self, head: Key, requests: &Live<Arc<[RelayRequest]>>) -> Vec<Page> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        let current = requests.snapshot();
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut set.pages)
            .into_iter()
            .partition(|page| {
                page.lane.head != head
                    || current
                        .iter()
                        .any(|request| request.relay.url() == &page.lane.relay)
            });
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

    /// Marks done the pages of `head` whose relay now has other filters than the page was built
    /// from, and hands them back to be replaced: a page still waiting for its relay asked the old
    /// filters. Nothing is recorded for it, so the next `load_older` asks the relay again.
    fn take_stale(&self, head: Key, requests: &Live<Arc<[RelayRequest]>>) -> Vec<Stale> {
        let set = self.0.lock().expect("feed pages poisoned");
        let current = requests.snapshot();
        set.pages
            .iter()
            .filter(|page| page.lane.head == head)
            .filter_map(|page| {
                let request = current.iter().find(|request| {
                    request.relay.url() == &page.lane.relay
                        && request.filters != page.base
                        && !request.filters.is_empty()
                })?;
                page.done.flag.store(true, Ordering::Release);
                Some(Stale {
                    key: page.key,
                    lane: page.lane.clone(),
                    filters: Arc::clone(&request.filters),
                    until: page.until,
                    limit: page.limit,
                })
            })
            .collect()
    }

    fn take_changed_filters(&self, head: Key, filters: Arc<[FilterSnapshot]>) -> Vec<Stale> {
        let set = self.0.lock().expect("feed pages poisoned");
        set.pages
            .iter()
            .filter(|page| page.lane.head == head && page.base != filters)
            .map(|page| {
                page.done.flag.store(true, Ordering::Release);
                Stale {
                    key: page.key,
                    lane: page.lane.clone(),
                    filters: Arc::clone(&filters),
                    until: page.until,
                    limit: page.limit,
                }
            })
            .collect()
    }

    /// Puts the replacement `subscription` in the page `old`'s place, under the new `key` and
    /// source criteria. Gives back the old key and slot, or `None` if the page is gone.
    fn swap(
        &self,
        old: Key,
        key: Key,
        request: Arc<[FilterSnapshot]>,
        subscription: Arc<Subscription>,
    ) -> Option<(Key, PageSlot)> {
        let mut set = self.0.lock().expect("feed pages poisoned");
        let page = set.pages.iter_mut().find(|page| page.key == old)?;
        page.base = request;
        page.key = key;
        let slot = std::mem::replace(&mut page.subscription, Arc::new(subscription.into()));
        Some((old, slot))
    }

    /// The `until` and `limit` of the latest page to `lane` that reached EOSE.
    fn asked(&self, lane: &Lane) -> Option<(Timestamp, usize)> {
        let set = self.0.lock().expect("feed pages poisoned");
        set.lanes.get(lane).and_then(|answered| answered.asked)
    }

    /// The `count` the page `key` was asked with.
    fn count_of(&self, key: Key) -> Option<usize> {
        let set = self.0.lock().expect("feed pages poisoned");
        set.pages
            .iter()
            .find(|page| page.key == key)
            .map(|page| page.count)
    }

    fn in_flight(&self, lane: &Lane) -> bool {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .pages
            .iter()
            .any(|page| &page.lane == lane && !page.done.is_set())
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
        let pages = std::mem::take(&mut self.0.lock().expect("feed pages poisoned").pages);
        for page in pages {
            if let Some(subscription) = page.subscription.get() {
                subscription.stop();
            }
        }
    }

    fn close_all(&self) {
        let subscriptions: Vec<_> = self
            .0
            .lock()
            .expect("feed pages poisoned")
            .pages
            .iter()
            .filter_map(|page| page.subscription.get().cloned())
            .collect();
        for subscription in subscriptions {
            subscription.close();
        }
    }

    fn keys(&self) -> Vec<Key> {
        self.0
            .lock()
            .expect("feed pages poisoned")
            .pages
            .iter()
            .map(|page| page.key)
            .collect()
    }
}

const OPEN: u8 = 0;
const CLOSED: u8 = 1;
const STOPPED: u8 = 2;

struct Shared {
    state: Mutex<State>,
    revision: Value<u64>,
    /// Changes when anything [`Feed::relays`] shows may have.
    relay_revision: Value<u64>,
    next_key: AtomicU64,
    /// Where the next page starts (A22). Changes with what [`Feed::relays`] shows.
    boundary: Value<Option<Timestamp>>,
    /// The oldest `created_at` of the rows that appeared while no relay could page, with the page
    /// size of the latest such call (A24).
    waiting: Mutex<Option<(Timestamp, usize)>>,
    /// The one registry owns source membership; the feed's views only read it.
    sources: OnceLock<Weak<dyn Sources>>,
    phase: AtomicU8,
}

impl Shared {
    fn sources(&self) -> Vec<Arc<OpenSource>> {
        self.sources
            .get()
            .and_then(Weak::upgrade)
            .map_or_else(Vec::new, |sources| sources.snapshot())
    }

    fn is_open(&self) -> bool {
        self.phase.load(Ordering::Acquire) == OPEN
    }

    fn is_stopped(&self) -> bool {
        self.phase.load(Ordering::Acquire) == STOPPED
    }

    /// Asks the relays at the boundary for `count` older events (`Feed::load_older`).
    fn load_older(&self, count: usize) {
        if !self.is_open() {
            return;
        }
        // One boundary for the whole call: a relay paged first is in flight and no longer counts,
        // which would make the next relay the boundary.
        let boundary = self.boundary_now();
        for source in self.sources() {
            source.load_older(count, boundary);
        }
    }

    /// The boundary moved: pages for the rows that appeared before there was one.
    fn page_waiting(&self) {
        if !self.is_open() {
            return;
        }
        let mut waiting = self.waiting.lock().expect("feed waiting poisoned");
        let Some(boundary) = self.boundary_now() else {
            return;
        };
        let Some((oldest, count)) = waiting.take() else {
            return;
        };
        drop(waiting);
        if oldest <= boundary {
            self.load_older(count);
        }
    }

    /// The list changed (a cursor can follow it).
    fn bump(&self) {
        self.revision
            .set(self.revision.snapshot().wrapping_add(1))
            .expect("the feed's revision stays open while the feed exists");
        self.bump_relays();
    }

    /// What a relay shows changed: so may the boundary.
    fn bump_relays(&self) {
        self.relay_revision
            .set(self.relay_revision.snapshot().wrapping_add(1))
            .expect("the feed's revision stays open while the feed exists");
        let boundary = self.boundary_now();
        if *self.boundary.snapshot() != boundary {
            self.boundary
                .set(boundary)
                .expect("the feed's boundary stays open while the feed exists");
        }
    }

    /// Where the next page starts (A22): the newest cursor among the relays that are `Ready`. When
    /// none is, the newest among relays whose last page was refused (the next call asks again),
    /// and then among relays with a page in flight (the call waits for the answer, A14). A relay
    /// with a page in flight does not hold the boundary while another can page. A relay not
    /// connected, not answered yet, with no older history or not paged does not count.
    fn boundary_now(&self) -> Option<Timestamp> {
        let mut votes = Votes::default();
        for source in self.sources() {
            source.cursors(&mut votes);
        }
        votes.ready.or(votes.refused).or(votes.in_flight)
    }
}

/// The newest cursors the boundary is read from, by what the relay holding them is doing.
#[derive(Default)]
struct Votes {
    ready: Option<Timestamp>,
    refused: Option<Timestamp>,
    in_flight: Option<Timestamp>,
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

/// Where an event sits in the list: the order of [`Feed::events`].
type Slot = (Reverse<Timestamp>, EventId);

/// What one transition of the list did, by slot, before it becomes positions.
#[derive(Default)]
struct Step {
    /// Events that left.
    removed: BTreeSet<Slot>,
    /// Events that joined, with the event now there.
    inserted: BTreeMap<Slot, Arc<Event>>,
    /// Events that stayed and were replaced by their same-id upgrade.
    updated: BTreeMap<Slot, Arc<Event>>,
}

impl Step {
    fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.inserted.is_empty() && self.updated.is_empty()
    }
}

/// The changes waiting for one [`FeedChanges`].
#[derive(Default)]
struct Queue {
    waiting: Mutex<Vec<FeedChange>>,
    wake: Notify,
}

#[derive(Default)]
struct State {
    entries: BTreeMap<EventId, Entry>,
    order: BTreeSet<Slot>,
    /// The observations that are open. A change from one not in it is late and is ignored.
    open: BTreeSet<Key>,
    /// The [`FeedChanges`] that are alive.
    listeners: Vec<Weak<Queue>>,
}

impl State {
    /// Applies one observation's change; whether the list differs afterwards.
    fn apply(&mut self, key: Key, change: ObservationChange) -> bool {
        if !self.open.contains(&key) {
            return false;
        }
        let mut step = Step::default();
        for id in change.removed {
            self.release(key, &id, &mut step);
        }
        for event in change.added_or_updated {
            let slot = (Reverse(event.created_at), event.id);
            match self.entries.get_mut(&event.id) {
                Some(entry) => {
                    entry.holders.insert(key);
                    if !Arc::ptr_eq(&entry.event, &event) {
                        entry.event = Arc::clone(&event);
                        match step.inserted.get_mut(&slot) {
                            Some(inserted) => *inserted = event,
                            None => {
                                step.updated.insert(slot, event);
                            }
                        }
                    }
                }
                None => {
                    self.order.insert(slot);
                    step.inserted.insert(slot, Arc::clone(&event));
                    self.entries.insert(
                        event.id,
                        Entry {
                            event,
                            holders: BTreeSet::from([key]),
                        },
                    );
                }
            }
        }
        self.finish(step)
    }

    fn open(&mut self, key: Key) {
        self.open.insert(key);
    }

    /// Takes `key` off the holders of `id`; the event leaves the list when no holder is left.
    fn release(&mut self, key: Key, id: &EventId, step: &mut Step) {
        let Some(entry) = self.entries.get_mut(id) else {
            return;
        };
        entry.holders.remove(&key);
        if !entry.holders.is_empty() {
            return;
        }
        if let Some(entry) = self.entries.remove(id) {
            let slot = (Reverse(entry.event.created_at), entry.event.id);
            self.order.remove(&slot);
            step.updated.remove(&slot);
            // An event that joined in this same step and left again was never in the list the
            // listeners know.
            if step.inserted.remove(&slot).is_none() {
                step.removed.insert(slot);
            }
        }
    }

    /// Ends a transition: hands its positions to every listener alive. Whether the list differs.
    fn finish(&mut self, step: Step) -> bool {
        if step.is_empty() {
            return false;
        }
        self.listeners.retain(|queue| queue.strong_count() > 0);
        if !self.listeners.is_empty() {
            let change = self.positions(step);
            for queue in self.listeners.iter().filter_map(Weak::upgrade) {
                queue
                    .waiting
                    .lock()
                    .expect("feed queue poisoned")
                    .push(change.clone());
                queue.wake.notify_one();
            }
        }
        true
    }

    /// The positions of a transition, from the order it left: one walk of the list up to the
    /// last slot that changed, so the cost follows how deep the change is and how many slots it
    /// touches, not the length of the list.
    fn positions(&self, step: Step) -> FeedChange {
        let Step {
            removed,
            mut inserted,
            mut updated,
        } = step;
        let slots: BTreeSet<Slot> = removed
            .iter()
            .chain(inserted.keys())
            .chain(updated.keys())
            .copied()
            .collect();
        let mut change = FeedChange::default();
        // Slots of the list now that sort before the one being placed, and how many of the
        // slots that joined and that left sort before it.
        let (mut after, mut joined, mut left) = (0, 0, 0);
        let mut previous: Option<Slot> = None;
        for slot in slots {
            after += match previous {
                None => self.order.range(..slot).count(),
                Some(previous) => {
                    usize::from(self.order.contains(&previous))
                        + self
                            .order
                            .range((Bound::Excluded(previous), Bound::Excluded(slot)))
                            .count()
                }
            };
            previous = Some(slot);
            if removed.contains(&slot) {
                change.removed.push(after - joined + left);
                left += 1;
            }
            if let Some(event) = inserted.remove(&slot) {
                change.inserted.push((after, event));
                joined += 1;
            }
            if let Some(event) = updated.remove(&slot) {
                change.updated.push((after, event));
            }
        }
        change.removed.reverse();
        change
    }

    /// A new listener, whose first change is the whole list as insertions.
    fn listen(&mut self) -> Arc<Queue> {
        let queue = Arc::new(Queue::default());
        let list = self.list();
        if !list.is_empty() {
            queue
                .waiting
                .lock()
                .expect("feed queue poisoned")
                .push(FeedChange {
                    inserted: list.into_iter().enumerate().collect(),
                    ..FeedChange::default()
                });
        }
        self.listeners.push(Arc::downgrade(&queue));
        queue
    }

    /// The events observation `key` selects now.
    fn held_by(&self, key: Key) -> BTreeSet<EventId> {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.holders.contains(&key))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Removes `key` as a holder of everything it held; whether the list differs afterwards.
    fn drop_key(&mut self, key: Key) -> bool {
        self.open.remove(&key);
        let mut step = Step::default();
        for id in self.held_by(key) {
            self.release(key, &id, &mut step);
        }
        self.finish(step)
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

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
