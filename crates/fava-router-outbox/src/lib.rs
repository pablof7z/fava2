//! Outbox routing from selected kind-10002 relay lists.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, Weak};

use fava::{Fava, ObservationChange, Scope, Sources, Subscription, Update};
use fava_live::{Changes, Value};
use fava_primitives::{Event, EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag, Tag};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork, recipients};
use futures_util::future::join_all;
use lru::LruCache;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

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
                use_relays: Some(false),
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(None),
            },
        });
        let on_indexers = fava.scoped(Scope {
            account: Update::set(None),
            sources: Sources {
                use_relays: Some(true),
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(Some(indexers.clone())),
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

        let indexer = self.shared.on_indexers.subscribe(
            Filter::new()
                .kind(Kind::RELAY_LIST)
                .authors(unknown.clone()),
            Arc::new(|_| {}),
        );
        let lookup = Arc::new(Lookup {
            keys: unknown.clone(),
            shared: Arc::clone(&self.shared),
            _indexer: indexer,
            eose: Mutex::new(None),
        });
        for key in &unknown {
            let (send, mut changes) = mpsc::unbounded_channel();
            let held = self.shared.local.subscribe(
                Filter::new().kind(Kind::RELAY_LIST).author(*key),
                Arc::new(move |change| {
                    let _ = send.send(change);
                }),
            );
            let evicted = entries.push(
                *key,
                Entry {
                    state: State::Pending,
                    held: None,
                    lookup: Arc::downgrade(&lookup),
                },
            );
            // Apply the synchronous backfill before the first routing pass.
            while let Ok(change) = changes.try_recv() {
                if let Some(entry) = entries.get_mut(key) {
                    entry.apply(change);
                }
            }
            let task = tokio::spawn(run_held(Arc::downgrade(&self.shared), *key, held, changes))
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

        let demands = lookup._indexer.requests().snapshot().as_ref().to_vec();
        let shared = Arc::clone(&self.shared);
        let keys = unknown;
        let eose = tokio::spawn(async move {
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
}

struct Shared {
    local: fava::Scoped,
    on_indexers: fava::Scoped,
    indexers: BTreeSet<RelayUrl>,
    author_max_write_relays: Option<usize>,
    entries: Mutex<LruCache<PublicKey, Entry>>,
    changes: Value<u64>,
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

impl Entry {
    fn apply(&mut self, change: ObservationChange) -> bool {
        match change {
            ObservationChange::AddedOrUpdated(event) => {
                if matches!(&self.state, State::List(list) if list.id == event.id) {
                    return false;
                }
                self.state = State::List(Arc::new(RelayList::parse(&event)));
                true
            }
            ObservationChange::Removed(id) => {
                if matches!(&self.state, State::List(list) if list.id == id) {
                    self.state = State::NoList;
                    true
                } else {
                    false
                }
            }
        }
    }
}

enum State {
    Pending,
    List(Arc<RelayList>),
    NoList,
}

/// Holds only a `Weak<Shared>`: `Shared.local`/`on_indexers` reach back through
/// `fava`/`fava-routing` to the engine that installed this `Outbox`, so a
/// strong `Arc<Shared>` held here for this task's whole (unbounded) lifetime
/// would keep that engine alive forever. `Shared`'s own `Drop` aborts this
/// task via its tracked `AbortHandle`; the `Weak` upgrade below only guards
/// against the brief window where that abort race loses.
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

async fn wait_for_eose(
    shared: Arc<Shared>,
    keys: BTreeSet<PublicKey>,
    demands: Vec<fava::RelayRequest>,
) {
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
            .filter_map(|value| PublicKey::from_hex(value).ok())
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
    fn parse(record: &Event) -> Self {
        let mut list = Self {
            id: record.id,
            read: Vec::new(),
            write: Vec::new(),
        };
        for (relay, marker) in record.tags.iter().filter_map(nip65_relay) {
            if marker != Marker::Write {
                list.read.push(relay.clone());
            }
            if marker != Marker::Read {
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

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_primitives::Event;
    use fava_primitives::Timestamp;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_routing::Routers;
    use fava_test_support::TestAccount;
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

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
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
            .kind(Kind::RELAY_LIST)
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

    async fn route_with(config: OutboxConfig, kind: RouteKind) -> BTreeSet<RelayUrl> {
        let (connections, mut pending) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublications,
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            Arc::new(TestTransport(connections)),
        )
        .unwrap();
        let routing = fava.routing();
        routing.install(Routers::new().with(Outbox::new(&fava, [relay("indexer")], config)));

        let author = TestAccount::new("author");
        let route = routing.route(match kind {
            RouteKind::Publication => {
                let publication = EventBuilder::new()
                    .kind(Kind::TEXT_NOTE)
                    .content("outbox")
                    .created_at(Timestamp::from_secs(2))
                    .finalize(author.public_key())
                    .unwrap();
                RouteRequest::publication(publication)
            }
            RouteKind::Read => RouteRequest::read([Filter::new()
                .kind(Kind::TEXT_NOTE)
                .author(author.public_key())]),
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
                            .kind(Kind::RELAY_LIST)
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
                event: relay_list(&author, &["one", "two", "three"]).await,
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
    async fn removing_selected_list_retains_interest_for_later_replacement() {
        let author = TestAccount::new("author");
        let previous = relay_list(&author, &["old"]).await;
        let replacement = relay_list(&author, &["new"]).await;
        let held = tokio::spawn(std::future::pending::<()>());
        let mut entry = Entry {
            state: State::Pending,
            held: Some(held.abort_handle()),
            lookup: Weak::new(),
        };

        assert!(entry.apply(ObservationChange::AddedOrUpdated(Arc::new(
            previous.clone()
        ))));
        assert!(entry.apply(ObservationChange::Removed(previous.id)));
        assert!(matches!(entry.state, State::NoList));
        assert!(!entry.held.as_ref().unwrap().is_finished());

        assert!(entry.apply(ObservationChange::AddedOrUpdated(Arc::new(
            replacement.clone()
        ))));
        let State::List(selected) = &entry.state else {
            panic!("later addition supplies the relay list");
        };
        assert_eq!(selected.id, replacement.id);
        assert_eq!(selected.write, [relay("new")]);
        assert!(!entry.apply(ObservationChange::Removed(previous.id)));
        held.abort();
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
}
