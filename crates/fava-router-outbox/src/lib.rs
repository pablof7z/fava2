//! Outbox routing: each pubkey's relays from its NIP-65 kind-10002 relay list.
use fava::Fava;
use fava_events::{Change, Clock, EventStore, RelayUrl, SystemClock, Watch};
use fava_live::Changes;
use fava_publications::PublicationStore;
use fava_relay::Req;
use fava_relay_pools::RelayPool;
use fava_routing::{Destination, RouteRequest, Router, RouterWork};
use nostr::nips::nip65::{RelayMetadata, extract_relay_list};
use nostr::prelude::{Event, EventId, Filter, Kind, PublicKey};
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

/// Parsed relay lists kept in memory.
const LIST_CAPACITY: usize = 1000;
/// How many relays Outbox aims to read each author from.
const RELAYS_PER_AUTHOR: usize = 2;

/// Routes to each pubkey's own relays: reads to authors' write relays,
/// publications to the author's write relays and each recipient's read relays.
/// Asks the indexers only about pubkeys with no cached relay list.
pub struct Outbox<S: EventStore, C: Clock = SystemClock> {
    shared: Arc<Shared>,
    _events: PhantomData<fn() -> (S, C)>,
}
struct Shared {
    relays: RelayPool,
    indexers: BTreeSet<RelayUrl>,
    /// Every kind-10002 in the local cache. A watch asks no relay, and any
    /// relay list accepted later arrives through it.
    cached: Option<Watch>,
    lists: Mutex<Lists>,
}
impl<S: EventStore, C: Clock> Outbox<S, C> {
    pub fn new<P: PublicationStore>(
        fava: &Fava<P, S, C>,
        indexers: impl IntoIterator<Item = RelayUrl>,
    ) -> Self {
        let cached = fava
            .events()
            .watch(vec![Filter::new().kind(Kind::RelayList)])
            .ok();
        let mut lists = Lists::default();
        for record in cached.iter().flat_map(Watch::current) {
            lists.cache(record.event_arc());
        }
        Self {
            shared: Arc::new(Shared {
                relays: fava.relays().clone(),
                indexers: indexers.into_iter().collect(),
                cached,
                lists: Mutex::new(lists),
            }),
            _events: PhantomData,
        }
    }
    pub fn indexers(&self) -> &BTreeSet<RelayUrl> {
        &self.shared.indexers
    }
}
impl Shared {
    /// The relay lists, brought up to date with the cache.
    fn lists(&self) -> std::sync::MutexGuard<'_, Lists> {
        let mut lists = self.lists.lock().expect("outbox lists poisoned");
        for change in self.cached.iter().flat_map(Watch::drain) {
            match change {
                Change::Added(record) => lists.cache(record.event_arc()),
                Change::Removed(id) => lists.uncache(id),
            }
        }
        lists
    }
}
impl<S: EventStore, C: Clock> Router for Outbox<S, C> {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let unknown: BTreeSet<PublicKey> = {
            let mut lists = self.shared.lists();
            pubkeys(request)
                .into_iter()
                .filter(|pubkey| lists.find(pubkey).is_none())
                .collect()
        };
        // Ask the indexers about pubkeys with no cached list; what they send
        // is stored and reaches the watch.
        let lookups = if unknown.is_empty() {
            Vec::new()
        } else {
            self.shared
                .indexers
                .iter()
                .map(|indexer| {
                    self.shared
                        .relays
                        .relay(indexer.clone())
                        .req([Filter::new().kind(Kind::RelayList).authors(unknown.clone())])
                })
                .collect()
        };
        let filters = request.as_read().map_or(0, |read| read.filters().len());
        Box::new(OutboxWork {
            shared: Arc::clone(&self.shared),
            request: request.clone(),
            _lookups: lookups,
            picked: Mutex::new(vec![BTreeMap::new(); filters]),
        })
    }
}

struct OutboxWork {
    shared: Arc<Shared>,
    request: RouteRequest,
    /// Held while the route is open.
    _lookups: Vec<Req>,
    /// For each read filter, the relays already picked and the authors each serves.
    picked: Mutex<Vec<BTreeMap<RelayUrl, BTreeSet<PublicKey>>>>,
}
impl RouterWork for OutboxWork {
    fn routes(&self, _: &[Destination]) -> Vec<Destination> {
        let mut lists = self.shared.lists();
        let mut destinations = Vec::new();
        match &self.request {
            RouteRequest::Read(read) => {
                let mut picked = self.picked.lock().expect("outbox picks poisoned");
                for (filter, picked) in read.filters().iter().zip(picked.iter_mut()) {
                    let mut candidates = BTreeMap::new();
                    for author in filter.authors.iter().flatten() {
                        if let Some(list) = lists.find(author) {
                            candidates.insert(*author, list.write.clone());
                        }
                    }
                    pick_relays(picked, &candidates);
                    for (relay, authors) in picked.iter() {
                        destinations.push(Destination {
                            relay: relay.clone(),
                            filters: vec![narrow(filter, authors)],
                            covers: authors.clone(),
                        });
                    }
                }
            }
            RouteRequest::Publication(publication) => {
                let mut covers: BTreeMap<RelayUrl, BTreeSet<PublicKey>> = BTreeMap::new();
                let author = publication.author();
                if let Some(list) = lists.find(&author) {
                    for relay in &list.write {
                        covers.entry(relay.clone()).or_default().insert(author);
                    }
                }
                for recipient in publication.recipients() {
                    if let Some(list) = lists.find(&recipient) {
                        for relay in &list.read {
                            covers.entry(relay.clone()).or_default().insert(recipient);
                        }
                    }
                }
                destinations.extend(covers.into_iter().map(|(relay, covers)| Destination {
                    relay,
                    filters: Vec::new(),
                    covers,
                }));
            }
        }
        destinations
    }
    fn changes(&self) -> Option<Changes> {
        self.shared.cached.as_ref().map(Watch::changes)
    }
}

fn pubkeys(request: &RouteRequest) -> BTreeSet<PublicKey> {
    match request {
        RouteRequest::Read(read) => read
            .filters()
            .iter()
            .flat_map(|filter| filter.authors.iter().flatten().copied())
            .collect(),
        RouteRequest::Publication(publication) => {
            let mut pubkeys = publication.recipients();
            pubkeys.insert(publication.author());
            pubkeys
        }
    }
}

/// A limited filter stays whole: splitting it changes what it returns.
fn narrow(filter: &Filter, authors: &BTreeSet<PublicKey>) -> Filter {
    let mut narrow = filter.clone();
    if filter.limit.is_none() {
        narrow.authors = Some(authors.clone());
    }
    narrow
}

/// Adds relays until each author with a known list is on `RELAYS_PER_AUTHOR`
/// relays or has none left, each time taking the relay that serves the most
/// authors still short (ties go to the lowest relay URL). Earlier picks stay.
fn pick_relays(
    picked: &mut BTreeMap<RelayUrl, BTreeSet<PublicKey>>,
    candidates: &BTreeMap<PublicKey, Vec<RelayUrl>>,
) {
    loop {
        let mut serves: BTreeMap<&RelayUrl, BTreeSet<PublicKey>> = BTreeMap::new();
        for (author, relays) in candidates {
            let on = picked
                .values()
                .filter(|authors| authors.contains(author))
                .count();
            if on >= RELAYS_PER_AUTHOR {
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

struct RelayList {
    read: Vec<RelayUrl>,
    write: Vec<RelayUrl>,
}
impl RelayList {
    fn parse(event: &Event) -> Arc<Self> {
        let mut list = Self {
            read: Vec::new(),
            write: Vec::new(),
        };
        for (relay, metadata) in extract_relay_list(event) {
            if !matches!(metadata, Some(RelayMetadata::Write)) {
                list.read.push(relay.clone());
            }
            if !matches!(metadata, Some(RelayMetadata::Read)) {
                list.write.push(relay);
            }
        }
        Arc::new(list)
    }
}

/// Least-recently-used parsed relay lists, kept in step with the local cache.
#[derive(Default)]
struct Lists {
    entries: BTreeMap<PublicKey, (Arc<RelayList>, u64)>,
    by_use: BTreeMap<u64, PublicKey>,
    tick: u64,
    /// The newest cached relay-list event of each pubkey.
    cached: BTreeMap<PublicKey, Arc<Event>>,
}
impl Lists {
    /// A relay list the cache holds. A newer one replaces a held list.
    fn cache(&mut self, event: Arc<Event>) {
        let newest = self
            .cached
            .get(&event.pubkey)
            .is_none_or(|held| held.created_at < event.created_at);
        if !newest {
            return;
        }
        if self.entries.contains_key(&event.pubkey) {
            self.put(event.pubkey, RelayList::parse(&event));
        }
        self.cached.insert(event.pubkey, event);
    }

    /// A relay list the cache no longer shows: deleted or expired.
    fn uncache(&mut self, id: EventId) {
        let Some(pubkey) = self
            .cached
            .iter()
            .find(|(_, event)| event.id == id)
            .map(|(pubkey, _)| *pubkey)
        else {
            return;
        };
        self.cached.remove(&pubkey);
        if let Some((_, used)) = self.entries.remove(&pubkey) {
            self.by_use.remove(&used);
        }
    }

    /// `pubkey`'s parsed list, parsed from the cache when it is not held.
    fn find(&mut self, pubkey: &PublicKey) -> Option<Arc<RelayList>> {
        if let Some((list, _)) = self.entries.get(pubkey) {
            let list = Arc::clone(list);
            self.put(*pubkey, Arc::clone(&list));
            return Some(list);
        }
        let list = RelayList::parse(self.cached.get(pubkey)?);
        self.put(*pubkey, Arc::clone(&list));
        Some(list)
    }
    fn put(&mut self, pubkey: PublicKey, list: Arc<RelayList>) {
        self.tick += 1;
        if let Some((_, used)) = self.entries.insert(pubkey, (list, self.tick)) {
            self.by_use.remove(&used);
        }
        self.by_use.insert(self.tick, pubkey);
        while self.entries.len() > LIST_CAPACITY {
            let Some((_, oldest)) = self.by_use.pop_first() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}
