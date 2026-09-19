//! Outbox routing: each pubkey's relays from its NIP-65 kind-10002 relay list.
use fava::{EventRecord, Fava, Request, Scope, Sources, Subscription, Update};
use fava_live::Changes;
use fava_publications::PublicationStore;
use fava_relay::Req;
use fava_relay_pools::RelayPool;
use fava_routing::{Destination, RouteRequest, Router, RouterWork};
use nostr::nips::nip65::{Nip65Tag, RelayMetadata};
use nostr::prelude::{EventId, Filter, Kind, PublicKey, RelayUrl};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// Parsed relay lists kept in memory.
const LIST_CAPACITY: usize = 1000;
/// How many relays Outbox aims to read each author from.
const RELAYS_PER_AUTHOR: usize = 2;

/// Routes to each pubkey's own relays: reads to authors' write relays,
/// publications to the author's write relays and each recipient's read relays.
/// Asks the indexers only about pubkeys with no cached relay list.
pub struct Outbox {
    shared: Arc<Shared>,
}
struct Shared {
    relays: RelayPool,
    indexers: BTreeSet<RelayUrl>,
    /// Every kind-10002 in the local cache. This watch asks no relay.
    cached: Subscription,
    lists: Mutex<Lists>,
}
impl Outbox {
    pub fn new<P: PublicationStore>(
        fava: &Fava<P>,
        indexers: impl IntoIterator<Item = RelayUrl>,
    ) -> Self {
        let local = fava
            .scoped(Scope {
                account: Update::set(None),
                sources: Sources {
                    exclusive_relays: Update::set(None),
                    cache: Some(true),
                    ..Sources::default()
                },
            })
            .expect("the metadata router's local scope is valid");
        let cached = local
            .watch(Request::new([Filter::new().kind(Kind::RelayList)]))
            .expect("the local relay-list observation is valid");
        Self {
            shared: Arc::new(Shared {
                relays: fava.relays().clone(),
                indexers: indexers.into_iter().collect(),
                cached,
                lists: Mutex::new(Lists::default()),
            }),
        }
    }
    pub fn indexers(&self) -> &BTreeSet<RelayUrl> {
        &self.shared.indexers
    }
}
impl Shared {
    /// Current author-to-list mapping, parsed once per current event id.
    fn lists(&self) -> BTreeMap<PublicKey, Arc<RelayList>> {
        let current = self.cached.live().snapshot();
        let mut lists = self.lists.lock().expect("outbox lists poisoned");
        lists.current(current.events.iter())
    }
}
impl Router for Outbox {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let unknown: BTreeSet<PublicKey> = {
            let lists = self.shared.lists();
            pubkeys(request)
                .into_iter()
                .filter(|pubkey| !lists.contains_key(pubkey))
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
        let lists = self.shared.lists();
        let mut destinations = Vec::new();
        match &self.request {
            RouteRequest::Read(read) => {
                let mut picked = self.picked.lock().expect("outbox picks poisoned");
                for (filter, picked) in read.filters().iter().zip(picked.iter_mut()) {
                    let mut candidates = BTreeMap::new();
                    for author in filter.authors.iter().flatten() {
                        if let Some(list) = lists.get(author) {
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
                if let Some(list) = lists.get(&author) {
                    for relay in &list.write {
                        covers.entry(relay.clone()).or_default().insert(author);
                    }
                }
                for recipient in publication.recipients() {
                    if let Some(list) = lists.get(&recipient) {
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
        Some(self.shared.cached.live().changes())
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
    fn parse(record: &EventRecord) -> Arc<Self> {
        let mut list = Self {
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
        Arc::new(list)
    }
}

/// Least-recently-used parsed relay lists for the current subscription level.
#[derive(Default)]
struct Lists {
    entries: BTreeMap<EventId, (Arc<RelayList>, u64)>,
    by_use: BTreeMap<u64, EventId>,
    tick: u64,
}
impl Lists {
    fn current<'a>(
        &mut self,
        events: impl IntoIterator<Item = (&'a EventId, &'a EventRecord)>,
    ) -> BTreeMap<PublicKey, Arc<RelayList>> {
        let events: Vec<_> = events.into_iter().collect();
        let current_ids: BTreeSet<_> = events.iter().map(|(id, _)| **id).collect();
        self.entries.retain(|id, (_, used)| {
            let keep = current_ids.contains(id);
            if !keep {
                self.by_use.remove(used);
            }
            keep
        });
        let mut current = BTreeMap::new();
        for (id, event) in events
            .into_iter()
            .filter(|(_, record)| record.event().kind == Kind::RelayList)
        {
            let list = self
                .entries
                .get(id)
                .map(|(list, _)| Arc::clone(list))
                .unwrap_or_else(|| RelayList::parse(event));
            self.put(*id, Arc::clone(&list));
            current.insert(event.event().pubkey, list);
        }
        current
    }
    fn put(&mut self, id: EventId, list: Arc<RelayList>) {
        self.tick += 1;
        if let Some((_, used)) = self.entries.insert(id, (list, self.tick)) {
            self.by_use.remove(&used);
        }
        self.by_use.insert(self.tick, id);
        while self.entries.len() > LIST_CAPACITY {
            let Some((_, oldest)) = self.by_use.pop_first() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}
