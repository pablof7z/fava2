//! One ordered list of events merged from several subscriptions, with older pages on demand.
#![doc = include_str!("../README.md")]

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use fava::{
    FilterInput, ObservationChange, RelayRequest, ReqState, Scope, SubscribeBuilder, Subscription,
};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, RelayUrl, Timestamp, matches_filter};
use tokio::sync::watch;

/// Where one relay stands in paging one subscription of a feed: what [`Feed::relays`] lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayPaging {
    /// The index of the subscription in the list given to [`Feed::new`].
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

/// A live, ordered list of the events of several subscriptions, and the way to load older ones.
///
/// Cloning shares the feed. The feed's subscriptions end when the last clone and the last
/// [`events`](Self::events) value are dropped. Requires a Tokio runtime.
#[derive(Clone)]
pub struct Feed {
    inner: Arc<Inner>,
}

impl Feed {
    /// Starts the described subscriptions as the feed's own: one per filter of each builder,
    /// under the builder's scope, none grouped with another request. The callbacks a builder
    /// carries run beside the feed's, on every request the feed makes for it, pages included. The
    /// events already known reach [`events`](Self::events) before this returns.
    pub fn new(subscriptions: impl IntoIterator<Item = SubscribeBuilder>) -> Self {
        let (end, ended) = watch::channel(());
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            revision: Value::new(0),
            relay_revision: Value::new(0),
            next_key: AtomicU64::new(1),
        });
        let sources: Vec<Arc<OpenSource>> = subscriptions
            .into_iter()
            .enumerate()
            .map(|(index, builder)| open(&shared, &ended, index, builder))
            .collect();
        let events = shared.revision.live().map({
            let shared = Arc::clone(&shared);
            move |_| shared.state.lock().expect("feed state poisoned").list()
        });
        let relays = shared.relay_revision.live().map({
            let sources = sources.clone();
            move |_| {
                sources
                    .iter()
                    .flat_map(|source| source.relay_rows())
                    .collect::<Vec<_>>()
            }
        });
        let inner = Arc::new(Inner {
            sources,
            events,
            relays,
            _end: end,
        });
        Self { inner }
    }

    /// Where each relay stands in paging each source: a row per source and relay the source asks
    /// something of, sources in the order given to [`new`](Self::new). It follows the relays'
    /// answers, connections and refusals, and the pages. A source with several filters has one
    /// row per relay: its position is the oldest of the filters', and its status the one needing
    /// attention most. Keeping this value keeps the feed open.
    pub fn relays(&self) -> Live<Vec<RelayPaging>> {
        self.inner
            .relays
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
    /// A deleted event is not replaced by an older one. A relay that leaves the source's relays
    /// drops the pages it had. A filter change keeps the pages: each re-reads the cache for its
    /// window, and `load_older` goes on from the relay's cursor. Older events that only the new
    /// filter selects, and only a relay holds, are not fetched into the pages already loaded.
    pub fn load_older(&self, count: usize) {
        for source in &self.inner.sources {
            source.load_older(count);
        }
    }
}

/// Opens one builder: a head subscription per filter, and the watch that follows live filters.
fn open(
    shared: &Arc<Shared>,
    ended: &watch::Receiver<()>,
    index: usize,
    builder: SubscribeBuilder,
) -> Arc<OpenSource> {
    // The feed needs every relay's answer to page from, and a relay skipped for a recent check
    // sends nothing: heads and pages are never grouped and never skip a relay.
    let builder = builder.groupable(false).without_accepted_staleness();
    let filters = builder.filter_input().clone();
    let open = Arc::new(OpenSource {
        shared: Arc::clone(shared),
        ended: ended.clone(),
        index,
        builder,
        heads: Mutex::default(),
        refiltering: Mutex::default(),
        answers: Mutex::default(),
        pages: Pages::default(),
    });
    open.refilter();
    let live = filters.filters();
    // Nothing to watch when the filters can never change.
    if !live.is_closed() {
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

/// `filter` limited to a page's window: up to `until`, the newest `limit`.
fn bounded(filter: &FilterSnapshot, until: Timestamp, limit: usize) -> FilterSnapshot {
    let until = filter.until.map_or(until, |held| held.min(until));
    filter.clone().until(until).limit(limit)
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
    relays: Live<Vec<RelayPaging>>,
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
    /// The source's filter the head follows now.
    filter: FilterSnapshot,
    /// What the head's subscription reads: `filter`, moved when the source's filter changes.
    input: Value<Vec<FilterSnapshot>>,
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
                    let (mut progress, mut connected) = (
                        request.progress.changes(),
                        request.relay.connected().changes(),
                    );
                    tokio::spawn(async move {
                        loop {
                            let ended = tokio::select! {
                                changed = progress.changed() => changed.is_err(),
                                changed = connected.changed() => changed.is_err(),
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
    /// Serializes `refilter`.
    refiltering: Mutex<()>,
    /// What each relay answered on each head, by head key.
    answers: Mutex<BTreeMap<Lane, Answer>>,
    pages: Pages,
}

impl OpenSource {
    /// Makes the heads the source's current filters. A head whose filter is still in the list keeps
    /// it. The other heads take the filters that no head holds, by position, and keep their pages
    /// (A20): their subscriptions follow. A filter left over opens a head; a head left over ends,
    /// with its pages and the events only they selected.
    fn refilter(self: &Arc<Self>) {
        let _serial = self.refiltering.lock().expect("feed refiltering poisoned");
        let wanted: Vec<FilterSnapshot> = {
            let current = (*self.builder.filter_input().filters().snapshot()).clone();
            let mut unique = Vec::new();
            for filter in current {
                if !unique.contains(&filter) {
                    unique.push(filter);
                }
            }
            unique
        };
        let mut free = wanted;
        let (gone, moved): (Vec<Head>, Vec<(Value<_>, FilterSnapshot)>) = {
            let mut heads = self.heads.lock().expect("feed heads poisoned");
            let mut loose = Vec::new();
            for (index, head) in heads.iter().enumerate() {
                match free.iter().position(|filter| *filter == head.filter) {
                    Some(at) => {
                        free.remove(at);
                    }
                    None => loose.push(index),
                }
            }
            let mut moved = Vec::new();
            let mut surplus = Vec::new();
            for (order, index) in loose.into_iter().enumerate() {
                if order < free.len() {
                    heads[index].filter = free[order].clone();
                    moved.push((heads[index].input.clone(), free[order].clone()));
                } else {
                    surplus.push(index);
                }
            }
            free.drain(..free.len().min(moved.len()));
            let mut gone = Vec::new();
            for index in surplus.into_iter().rev() {
                gone.push(heads.remove(index));
            }
            (gone, moved)
        };
        for (input, filter) in moved {
            input
                .set(vec![filter])
                .expect("a head's filter input stays open while the head exists");
        }
        for head in gone {
            self.end_head(head);
        }
        for filter in free {
            self.open_head(filter);
        }
    }

    fn open_head(self: &Arc<Self>, filter: FilterSnapshot) {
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
        let input = Value::new(vec![filter.clone()]);
        let subscription = Arc::new(
            self.builder
                .clone()
                .with_filters(FilterInput::live(input.live()))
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
                })
                .start(),
        );
        let _ = slot.set(Arc::downgrade(&subscription));
        // The pages depend on the requests the head sends, which follow a filter change only after
        // the subscription's debounce, and which are set again on a route refresh whether or not
        // they changed: `reconcile` drops the pages whose relay left and closes the ones still
        // waiting for a relay that now has other filters.
        let mut changes = subscription.requests().changes();
        let mut _watching = RequestWatch::of(&self.shared, &subscription.requests().snapshot());
        self.heads.lock().expect("feed heads poisoned").push(Head {
            key,
            filter,
            input,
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
                        if let Some(subscription) = watcher.head_subscription(key) {
                            _watching =
                                RequestWatch::of(&watcher.shared, &subscription.requests().snapshot());
                        }
                        watcher.shared.bump_relays();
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

    /// Notes a verified event of the head's answer, while the request has not reached its EOSE.
    /// An event the request's filters do not select says nothing of how far the relay got.
    fn head_event_seen(
        &self,
        key: Key,
        slot: &OnceLock<Weak<Subscription>>,
        event: &Event,
        relay: &RelayUrl,
    ) {
        let Some(request) = slot
            .get()
            .and_then(Weak::upgrade)
            .and_then(|subscription| Self::request_of(&subscription, relay))
        else {
            return;
        };
        if request.progress.snapshot().eose
            || !request
                .filters
                .iter()
                .any(|filter| matches_filter(event, filter))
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
        answer.restart_unless(&request.filters);
        answer.last = Some(event.created_at);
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
                Some(answer)
                    if answer.resolved && answer.filters.as_ref() == Some(&request.filters) =>
                {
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

    /// What one head's request to one relay shows of paging.
    fn lane_facts(&self, lane: &Lane, request: &RelayRequest) -> LaneFacts {
        let progress = request.progress.snapshot();
        let cursor = self.cursor(lane, request);
        let answered = !matches!(cursor, Cursor::Waiting);
        let (pages, refused) = self.pages.facts(lane);
        let status = if !*request.relay.connected().snapshot() {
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
            Cursor::Ended | Cursor::Unpaged => return,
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
        let slot: Arc<OnceLock<Arc<Subscription>>> = Arc::default();
        let done = Arc::new(Done::default());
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
        self.shared.bump_relays();
        // The last verified event the page's relay sent that the page selects.
        let last: Arc<Mutex<Option<Timestamp>>> = Arc::default();
        let seen = Arc::clone(&last);
        let selects = filter.clone();
        let (on_eose, on_closed) = (Arc::downgrade(self), Arc::downgrade(self));
        let pinned = Scope::new().with_exclusive_relays([lane.relay.clone()]);
        // The page's window follows its relay's request: when the head's filter changes, the page
        // re-reads the cache for the same `until` and `limit` (A20).
        // While the page waits for its relay it keeps the filters it asked: following the head's
        // new request would send one more REQ before `reconcile` closes the page. Once it is
        // done, it follows.
        let window = {
            let relay = lane.relay.clone();
            let (base, done) = (Arc::clone(&request.filters), Arc::clone(&done));
            FilterInput::live(subscription.requests().zip(&done.gate.live()).map(
                move |(requests, _)| {
                    requests
                        .iter()
                        .find(|request| request.relay.url() == &relay)
                        .map(|request| {
                            let filters = if done.is_set() {
                                &request.filters
                            } else {
                                &base
                            };
                            filters
                                .iter()
                                .map(|filter| bounded(filter, until, limit))
                                .collect()
                        })
                        .unwrap_or_default()
                },
            ))
        };
        let (eose_lane, closed_lane) = (lane.clone(), lane);
        let (eose_ids, closed_ids) = (Arc::clone(&last), last);
        let done_check = Arc::clone(&done);
        let (eose_done, closed_done) = (Arc::clone(&done), done);
        let page_subscription = Arc::new(
            self.builder
                .clone()
                .scoped(pinned)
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
        } else if done.is_set() {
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
        self.pages.record(key, lane, last, answer);
        subscription.close();
        done.flag.store(true, Ordering::Release);
        done.wake();
        self.shared.bump_relays();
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
        for (stale, done) in self
            .pages
            .take_stale_in_flight(head, &subscription.requests())
        {
            if let Some(page) = stale.get() {
                page.close();
            }
            // A page still starting is closed by `page_relay` when its slot is set.
            done.wake();
        }
        self.shared.bump_relays();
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
    fn restart_unless(&mut self, filters: &Arc<[FilterSnapshot]>) {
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
    base: Arc<[FilterSnapshot]>,
    /// Set once the page's subscription has started.
    subscription: Arc<OnceLock<Arc<Subscription>>>,
    /// The page's relay demand is closed: its relay answered.
    done: Arc<Done>,
}

/// Whether a page's relay demand is closed. `gate` changes when it is, so the page's window
/// starts following the head's request.
struct Done {
    flag: AtomicBool,
    gate: Value<bool>,
}

impl Default for Done {
    fn default() -> Self {
        Self {
            flag: AtomicBool::new(false),
            gate: Value::new(false),
        }
    }
}

impl Done {
    fn is_set(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }

    fn wake(&self) {
        let _ = self.gate.set(true);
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

    /// Marks done the pages of `head` still waiting for their relay whose relay now has other
    /// filters than the page was built from, and hands them back to be closed: their REQ asked the
    /// old filters. Nothing is recorded for them, so the next `load_older` asks the relay again.
    fn take_stale_in_flight(
        &self,
        head: Key,
        requests: &Live<Arc<[RelayRequest]>>,
    ) -> Vec<(Arc<OnceLock<Arc<Subscription>>>, Arc<Done>)> {
        let set = self.0.lock().expect("feed pages poisoned");
        let current = requests.snapshot();
        set.pages
            .iter()
            .filter(|page| page.lane.head == head)
            .filter(|page| {
                current.iter().any(|request| {
                    request.relay.url() == &page.lane.relay && request.filters != page.base
                })
            })
            .filter(|page| !page.done.flag.swap(true, Ordering::AcqRel))
            .map(|page| (Arc::clone(&page.subscription), Arc::clone(&page.done)))
            .collect()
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
    /// Changes when anything [`Feed::relays`] shows may have.
    relay_revision: Value<u64>,
    next_key: AtomicU64,
}

impl Shared {
    /// The list changed (a cursor can follow it).
    fn bump(&self) {
        self.revision
            .set(self.revision.snapshot().wrapping_add(1))
            .expect("the feed's revision stays open while the feed exists");
        self.bump_relays();
    }

    /// What a relay shows changed.
    fn bump_relays(&self) {
        self.relay_revision
            .set(self.relay_revision.snapshot().wrapping_add(1))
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
