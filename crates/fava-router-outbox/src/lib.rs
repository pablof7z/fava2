//! Outbox routing from selected kind-10002 relay lists.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};

use fava::{Fava, Scope, Sources, Subscription, Update};
use fava_event_model::EventRecord;
use fava_live::{Changes, Live, Value};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork, recipients};
use futures_util::future::join_all;
use lru::LruCache;
use nostr::nips::nip65::{Nip65Tag, RelayMetadata};
use nostr::prelude::{EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag};
use tokio::task::AbortHandle;
use tokio_util::task::TaskTracker;

const CAPACITY: usize = 1_000;
const RELAYS_PER_AUTHOR: usize = 2;

/// Configuration for [`Outbox`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OutboxConfig {
    /// Limits an author's write candidates for publications when set.
    ///
    /// `None` preserves every candidate, in the selected list's order.
    pub author_max_write_relays: Option<usize>,
}

/// Routes through authors' selected NIP-65 relay lists.
pub struct Outbox {
    shared: Arc<Shared>,
}

impl Outbox {
    /// Uses the ordinary scoped subscription consumer twice: first without
    /// relay work to hold selected relay lists, then with fixed indexers for
    /// unresolved authors. Neither subscription can invoke routing.
    pub fn new(
        fava: &Fava,
        indexers: impl IntoIterator<Item = RelayUrl>,
        config: OutboxConfig,
    ) -> Self {
        let indexers: BTreeSet<_> = indexers.into_iter().collect();
        let local = fava.scoped(Scope {
            account: Update::set(None),
            sources: Sources {
                relays: Some(false),
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(None),
                cache: Some(true),
            },
        });
        let on_indexers = fava.scoped(Scope {
            account: Update::set(None),
            sources: Sources {
                relays: Some(true),
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(Some(indexers.clone())),
                cache: Some(true),
            },
        });
        Self {
            shared: Arc::new(Shared {
                local,
                on_indexers,
                indexers,
                author_max_write_relays: config.author_max_write_relays,
                entries: Mutex::new(LruCache::new(
                    NonZeroUsize::new(CAPACITY).expect("outbox capacity is nonzero"),
                )),
                changes: Value::new(0),
                tasks: TaskTracker::new(),
            }),
        }
    }

    fn open_for(&self, wanted: &BTreeSet<PublicKey>) -> Vec<Arc<Lookup>> {
        let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
        let mut retained = Vec::new();
        let mut unknown = BTreeSet::new();
        for key in wanted {
            if let Some(entry) = entries.get(key) {
                if let Some(lookup) = entry.lookup.upgrade() {
                    retained.push(lookup);
                }
            } else {
                unknown.insert(*key);
            }
        }
        if unknown.is_empty() {
            return retained;
        }

        let indexer = self
            .shared
            .on_indexers
            .subscribe(Filter::new().kind(Kind::RelayList).authors(unknown.clone()));
        let lookup = Arc::new(Lookup {
            keys: unknown.clone(),
            shared: Arc::clone(&self.shared),
            _indexer: indexer,
            eose: Mutex::new(None),
        });
        for key in &unknown {
            let held = self
                .shared
                .local
                .subscribe(Filter::new().kind(Kind::RelayList).author(*key));
            let evicted = entries.push(
                *key,
                Entry {
                    state: State::Pending,
                    held: None,
                    lookup: Arc::downgrade(&lookup),
                },
            );
            let shared = Arc::clone(&self.shared);
            let records = held.records();
            if let Some(record) = records.snapshot().iter().find(|record| {
                record.event().kind == Kind::RelayList && record.event().pubkey == *key
            }) && let Some(entry) = entries.get_mut(key)
            {
                entry.state = State::List(Arc::new(RelayList::parse(record)));
            }
            let task = self
                .shared
                .tasks
                .spawn(run_held(shared, *key, records))
                .abort_handle();
            if let Some(entry) = entries.get_mut(key) {
                entry.held = Some(task);
            }
            if let Some((_, entry)) = evicted
                && let Some(held) = entry.held
            {
                held.abort();
            }
        }
        drop(entries);

        let demands = lookup._indexer.demands().snapshot().as_ref().to_vec();
        let shared = Arc::clone(&self.shared);
        let keys = unknown;
        let eose = self
            .shared
            .tasks
            .spawn(async move {
                wait_for_eose(shared, keys, demands).await;
            })
            .abort_handle();
        *lookup
            .eose
            .lock()
            .expect("outbox lookup eose task poisoned") = Some(eose);
        retained.push(lookup);
        self.shared.changed();
        retained
    }
}

impl Router for Outbox {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let wanted = pubkeys(request);
        Box::new(OutboxWork {
            shared: Arc::clone(&self.shared),
            request: request.clone(),
            _lookups: self.open_for(&wanted),
            picked: Mutex::new(vec![
                BTreeMap::new();
                request.as_read().map_or(1, |read| read.filters().len())
            ]),
        })
    }

    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.shared.stop();
        self.shared.tasks.close();
        let tasks = self.shared.tasks.clone();
        Box::pin(async move { tasks.wait().await })
    }
}

struct Shared {
    local: fava::Scoped,
    on_indexers: fava::Scoped,
    indexers: BTreeSet<RelayUrl>,
    author_max_write_relays: Option<usize>,
    entries: Mutex<LruCache<PublicKey, Entry>>,
    changes: Value<u64>,
    tasks: TaskTracker,
}

impl Shared {
    fn stop(&self) {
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

    fn changed(&self) {
        self.changes
            .set(self.changes.snapshot().wrapping_add(1))
            .expect("outbox changes are open");
    }

    fn list(&self, key: PublicKey, list: RelayList) {
        let changed = {
            let mut entries = self.entries.lock().expect("outbox entries poisoned");
            let Some(entry) = entries.get_mut(&key) else {
                return;
            };
            let changed = !matches!(&entry.state, State::List(old) if old.id == list.id);
            entry.state = State::List(Arc::new(list));
            changed
        };
        if changed {
            self.changed();
        }
    }

    fn removed(&self, key: PublicKey, id: EventId) {
        let held = {
            let mut entries = self.entries.lock().expect("outbox entries poisoned");
            let is_current = entries
                .peek(&key)
                .is_some_and(|entry| matches!(&entry.state, State::List(list) if list.id == id));
            is_current
                .then(|| entries.pop(&key).and_then(|entry| entry.held))
                .flatten()
        };
        let changed = held.is_some();
        if let Some(held) = held {
            held.abort();
        }
        if changed {
            self.changed();
        }
    }

    fn no_list(&self, key: PublicKey) {
        let changed = {
            let mut entries = self.entries.lock().expect("outbox entries poisoned");
            let Some(entry) = entries.get_mut(&key) else {
                return;
            };
            if !matches!(entry.state, State::Pending) {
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
    _indexer: Subscription,
    eose: Mutex<Option<AbortHandle>>,
}

impl Drop for Lookup {
    fn drop(&mut self) {
        if let Some(eose) = self
            .eose
            .lock()
            .expect("outbox lookup eose task poisoned")
            .take()
        {
            eose.abort();
        }
        let mut removed = Vec::new();
        {
            let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
            for key in &self.keys {
                let pending = entries
                    .peek(key)
                    .is_some_and(|entry| matches!(entry.state, State::Pending));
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
}

enum State {
    Pending,
    List(Arc<RelayList>),
    NoList,
}

async fn run_held(shared: Arc<Shared>, key: PublicKey, mut records: Live<Arc<[EventRecord]>>) {
    let mut current = None;
    loop {
        let next = records
            .snapshot()
            .iter()
            .find(|record| record.event().kind == Kind::RelayList && record.event().pubkey == key)
            .map(RelayList::parse);
        let next_id = next.as_ref().map(|list| list.id);
        if next_id != current {
            if let Some(list) = next {
                shared.list(key, list);
            }
            if let Some(id) = current.filter(|_| next_id.is_none()) {
                shared.removed(key, id);
            }
            current = next_id;
        }
        if records.changed().await.is_err() {
            return;
        }
    }
}

async fn wait_for_eose(shared: Arc<Shared>, keys: BTreeSet<PublicKey>, demands: Vec<fava::Demand>) {
    join_all(demands.into_iter().map(|demand| async move {
        let mut progress = demand.progress;
        while !progress.snapshot().eose {
            if progress.changed().await.is_err() {
                return false;
            }
        }
        true
    }))
    .await;
    for key in keys {
        shared.no_list(key);
    }
}

struct OutboxWork {
    shared: Arc<Shared>,
    request: RouteRequest,
    _lookups: Vec<Arc<Lookup>>,
    picked: Mutex<Vec<BTreeMap<RelayUrl, BTreeSet<PublicKey>>>>,
}

impl RouterWork for OutboxWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let mut entries = self.shared.entries.lock().expect("outbox entries poisoned");
        let finished = pubkeys(&self.request).iter().all(|key| {
            entries
                .peek(key)
                .is_some_and(|entry| !matches!(entry.state, State::Pending))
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
                            covers: matches!(basis, Basis::Authors)
                                .then(|| served.clone())
                                .unwrap_or_default(),
                        });
                    }
                }
            }
            RouteRequest::Publication(event) => {
                let mut covers = BTreeMap::<RelayUrl, BTreeSet<PublicKey>>::new();
                if let Some(author) = list(&mut entries, event.pubkey) {
                    for relay in writes(&author, self.shared.author_max_write_relays) {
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
                    for indexer in &self.shared.indexers {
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

fn basis(filter: &Filter) -> (Basis, BTreeSet<PublicKey>) {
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
            .filter_map(|value| PublicKey::parse(value).ok())
            .collect(),
    )
}

fn narrow(filter: &Filter, basis: Basis, served: &BTreeSet<PublicKey>) -> Filter {
    let mut narrowed = filter.clone();
    if filter.limit.is_none() {
        match basis {
            Basis::Authors => narrowed.authors = Some(served.clone()),
            Basis::Tagged => {
                narrowed.generic_tags.insert(
                    SingleLetterTag::LOWERCASE_P,
                    served.iter().map(PublicKey::to_hex).collect(),
                );
            }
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
                .values()
                .filter(|authors| authors.contains(author))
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

fn goes_to_indexers(kind: Kind) -> bool {
    matches!(kind.as_u16(), 0 | 3 | 10_000..=19_999)
}

struct RelayList {
    id: EventId,
    read: Vec<RelayUrl>,
    write: Vec<RelayUrl>,
}
impl RelayList {
    fn parse(record: &EventRecord) -> Self {
        let mut list = Self {
            id: record.event().id,
            read: Vec::new(),
            write: Vec::new(),
        };
        for (relay, metadata) in record.event().tags.iter().filter_map(|tag| {
            let Nip65Tag::RelayMetadata {
                relay_url,
                metadata,
            } = Nip65Tag::try_from(tag).ok()?;
            Some((relay_url, metadata))
        }) {
            if !matches!(metadata, Some(RelayMetadata::Write)) {
                list.read.push(relay.clone());
            }
            if !matches!(metadata, Some(RelayMetadata::Read)) {
                list.write.push(relay);
            }
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_routing::Routers;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag, Timestamp};
    use tokio::sync::{mpsc, oneshot};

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

    #[derive(Clone)]
    struct TestTransport(mpsc::UnboundedSender<(RelayUrl, oneshot::Sender<TransportSession>)>);
    impl Transport for TestTransport {
        fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let (sender, receiver) = oneshot::channel();
            self.0
                .send((relay, sender))
                .expect("test receives connection");
            Box::pin(async move {
                receiver
                    .await
                    .map_err(|_| TransportError::new("test connection dropped"))
            })
        }

        fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Err(TransportError::new("test transport has no document")) })
        }
    }

    struct Writer(mpsc::UnboundedSender<OutboundFrame>);
    impl TransportWriter for Writer {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame).is_ok();
            Box::pin(async move {
                sent.then_some(())
                    .ok_or_else(|| TransportError::new("test writer dropped"))
            })
        }
    }

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    fn relay_list(author: &Keys, writes: &[&str]) -> nostr::prelude::Event {
        let mut event =
            EventBuilder::new(Kind::RelayList, "").custom_created_at(Timestamp::from_secs(1));
        for write in writes {
            event = event.tag(Tag::parse(["r", relay(write).as_str(), "write"]).unwrap());
        }
        event.finalize(author).unwrap()
    }

    #[derive(Clone, Copy)]
    enum RouteKind {
        Publication,
        Read,
    }

    async fn route_with(config: OutboxConfig, kind: RouteKind) -> BTreeSet<RelayUrl> {
        let (connections, mut pending) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublications,
            None,
            Arc::new(TestTransport(connections)),
        )
        .unwrap();
        let routing = fava.routing();
        routing.install(Routers::new().with(Outbox::new(&fava, [relay("indexer")], config)));

        let author = Keys::generate();
        let route = routing.route(match kind {
            RouteKind::Publication => {
                let publication: Event = EventBuilder::new(Kind::TextNote, "outbox")
                    .custom_created_at(Timestamp::from_secs(2))
                    .finalize(&author)
                    .unwrap()
                    .into();
                RouteRequest::publication(publication)
            }
            RouteKind::Read => RouteRequest::read(
                [Filter::new()
                    .kind(Kind::TextNote)
                    .author(author.public_key())],
                [],
            ),
        });
        let (connected, session) = pending.recv().await.expect("indexer connection");
        assert_eq!(connected, relay("indexer"));
        let (writes, mut written) = mpsc::unbounded_channel();
        let (incoming, receiver) = mpsc::channel(2);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(Writer(writes)),
                    incoming: receiver,
                    completion: Box::pin(async {}),
                })
                .is_ok()
        );
        let request = written.recv().await.expect("relay-list REQ");
        let subscription_id = match request {
            OutboundFrame::Req {
                subscription_id,
                filters,
            } => {
                assert_eq!(
                    filters,
                    vec![
                        Filter::new()
                            .kind(Kind::RelayList)
                            .author(author.public_key())
                    ]
                );
                subscription_id
            }
            other => panic!("expected REQ, got {other:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id,
                event: relay_list(&author, &["one", "two", "three"]),
            }))
            .await
            .unwrap();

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
    async fn default_uses_every_author_write_relay() {
        assert_eq!(
            route_with(OutboxConfig::default(), RouteKind::Publication).await,
            BTreeSet::from([relay("one"), relay("two"), relay("three")])
        );
    }

    #[tokio::test]
    async fn configured_maximum_limits_author_write_relays() {
        assert_eq!(
            route_with(
                OutboxConfig {
                    author_max_write_relays: Some(2),
                },
                RouteKind::Publication,
            )
            .await,
            BTreeSet::from([relay("one"), relay("two")])
        );
    }

    #[tokio::test]
    async fn author_write_limit_does_not_cap_read_author_routing() {
        let default = route_with(OutboxConfig::default(), RouteKind::Read).await;
        let limited = route_with(
            OutboxConfig {
                author_max_write_relays: Some(1),
            },
            RouteKind::Read,
        )
        .await;

        assert_eq!(limited, default);
        assert_eq!(limited.len(), RELAYS_PER_AUTHOR);
    }

    #[tokio::test]
    async fn shutdown_releases_held_subscriptions() {
        let (connections, _pending) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublications,
            None,
            Arc::new(TestTransport(connections)),
        )
        .unwrap();
        let routing = fava.routing();
        routing.install(Routers::new().with(Outbox::new(
            &fava,
            [relay("indexer")],
            OutboxConfig::default(),
        )));
        let author = Keys::generate();
        let event: Event = EventBuilder::new(Kind::TextNote, "outbox")
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&author)
            .unwrap()
            .into();
        let route = routing.route(RouteRequest::publication(event));
        drop(route);
        tokio::time::timeout(std::time::Duration::from_secs(2), routing.shutdown())
            .await
            .expect("routing shutdown releases Outbox work");
    }
}
