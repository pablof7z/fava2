//! Outbox routing: each pubkey's relays from its NIP-65 kind-10002 relay
//! list, held in one bounded map. Once a pubkey has an entry, routing reads
//! only the map for it: no indexer request and no cache read.
#![doc = include_str!("../README.md")]
use fava::{
    EventRecord, Fava, FavaHandle, Item, LiveFilter, Request, Scope, Sources, SubscribeError,
    Subscription, Update,
};
use fava_live::{Changes, Value};
use fava_routing::{Destination, RouteRequest, Router, RouterWork};
use lru::LruCache;
use nostr::nips::nip65::{Nip65Tag, RelayMetadata};
use nostr::prelude::{EventId, Filter, Kind, PublicKey, RelayUrl, SingleLetterTag, Timestamp};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use tokio::task::AbortHandle;
use tokio_util::task::TaskTracker;

/// Router memory bound: at most this many pubkeys' relay-list knowledge held.
const CAPACITY: usize = 1_000;
/// How many relays Outbox aims to read each author from.
const RELAYS_PER_AUTHOR: usize = 2;

/// Routes to each pubkey's own relays: reads to authors' write relays,
/// publications to the author's write relays and each recipient's read
/// relays. Keeps one bounded map of what it knows about each pubkey's relay
/// list; asks the indexers only about pubkeys it has no entry for.
pub struct Outbox {
    shared: Arc<Shared>,
}

impl Outbox {
    /// Builds the router's neutral and fixed-indexer views, opens its
    /// retained held observation, and starts its background task. Fails only
    /// if opening that retained observation fails.
    pub fn new(
        fava: &Fava,
        indexers: impl IntoIterator<Item = RelayUrl>,
    ) -> Result<Self, SubscribeError> {
        let indexers: BTreeSet<RelayUrl> = indexers.into_iter().collect();
        let local = fava
            .scoped(Scope {
                account: Update::set(None),
                sources: Sources {
                    exclusive_relays: Update::set(None),
                    cache: Some(true),
                    ..Sources::default()
                },
            })
            .expect("the outbox local metadata scope is valid");
        let on_indexers = fava
            .scoped(Scope {
                account: Update::set(None),
                sources: Sources {
                    relays: Some(true),
                    on_relays: Some(indexers.clone()),
                    exclusive_relays: Update::set(None),
                    cache: Some(true),
                    routing: Some(false),
                },
            })
            .expect("the outbox fixed-indexer scope is valid");

        let held_authors = Value::new(BTreeSet::<PublicKey>::new());
        let held = local.watch(Request::new([LiveFilter::from(
            Filter::new().kind(Kind::RelayList),
        )
        .authors(held_authors.live())]))?;

        let shared = Arc::new(Shared {
            indexers,
            local,
            on_indexers,
            held_authors,
            changes: Value::new(0_u64),
            lists: Mutex::new(Lists::default()),
            tasks: TaskTracker::new(),
            held_task: OnceLock::new(),
        });

        let task_shared = Arc::clone(&shared);
        let handle = shared
            .tasks
            .spawn(run_held(task_shared, held))
            .abort_handle();
        shared
            .held_task
            .set(handle)
            .unwrap_or_else(|_| panic!("held task set exactly once, at construction"));

        Ok(Self { shared })
    }

    /// Resolves every requested pubkey against the map, joining any live
    /// lookup already covering it and starting one for the rest. Runs under
    /// one lock so two routes can never start a duplicate lookup for the
    /// same pubkey.
    fn open_for(&self, requested: &BTreeSet<PublicKey>) -> Vec<Arc<Lookup>> {
        let mut lists = self.shared.lists.lock().expect("outbox lists poisoned");
        let mut retained: Vec<Arc<Lookup>> = Vec::new();
        let mut unresolved: BTreeSet<PublicKey> = BTreeSet::new();
        for pubkey in requested {
            if lists.entries.contains(pubkey) {
                continue;
            }
            if let Some(lookup) = lists.lookups.get(pubkey).and_then(Weak::upgrade) {
                retained.push(lookup);
                continue;
            }
            unresolved.insert(*pubkey);
        }
        if unresolved.is_empty() {
            return retained;
        }

        // Step 3: take what the current event level already has in hand.
        let mut still_unknown = unresolved.clone();
        let mut changed = false;
        if let Ok(in_hand) = self.shared.local.watch(Request::new([Filter::new()
            .kind(Kind::RelayList)
            .authors(unresolved.clone())]))
        {
            let snapshot = in_hand.live().snapshot();
            for record in snapshot.events.values() {
                if record.event().kind != Kind::RelayList {
                    continue;
                }
                let pubkey = record.event().pubkey;
                if !still_unknown.remove(&pubkey) {
                    continue;
                }
                lists.set_known(pubkey, Known::List(Arc::new(RelayList::parse(record))));
                changed = true;
            }
            drop(in_hand);
        }
        // A failed in-hand read (`SubscribeError::Store`) leaves every
        // pubkey in `still_unknown`, asked of the indexers below.

        // Step 4: ask the indexers about whatever is still unknown.
        if !still_unknown.is_empty()
            && !self.shared.indexers.is_empty()
            && let Ok(subscription) =
                self.shared
                    .on_indexers
                    .subscribe(Request::new([Filter::new()
                        .kind(Kind::RelayList)
                        .authors(still_unknown.clone())]))
        {
            let task_shared = Arc::clone(&self.shared);
            let task_pubkeys = still_unknown.clone();
            let handle = self
                .shared
                .tasks
                .spawn(run_lookup(task_shared, task_pubkeys, subscription))
                .abort_handle();
            let lookup = Arc::new(Lookup {
                pubkeys: still_unknown.clone(),
                shared: Arc::clone(&self.shared),
                task: handle,
            });
            for pubkey in &still_unknown {
                lists.lookups.insert(*pubkey, Arc::downgrade(&lookup));
            }
            changed = true;
            retained.push(lookup);
        }
        // A failed subscribe leaves these pubkeys unresolved; a later route
        // retries them.

        if changed {
            self.shared.commit(lists);
        }
        retained
    }
}

impl Router for Outbox {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let requested = pubkeys(request);
        let retained = self.open_for(&requested);
        let slots = request.as_read().map_or(1, |read| read.filters().len());
        Box::new(OutboxWork {
            shared: Arc::clone(&self.shared),
            request: request.clone(),
            _retained: retained,
            finished: AtomicBool::new(false),
            picked: Mutex::new(vec![BTreeMap::new(); slots]),
        })
    }

    /// Aborts `held` and awaits every tracked task's actual completion, so
    /// the retained `FavaHandle`s they captured — and the `Publications`
    /// and store handles reachable through them — are dropped before this
    /// future resolves. `open`'s own routes are always closed first (by the
    /// routing engine), dropping any still-live lookup before this runs.
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        if let Some(handle) = self.shared.held_task.get() {
            handle.abort();
        }
        let tasks = self.shared.tasks.clone();
        Box::pin(async move {
            tasks.close();
            tasks.wait().await;
        })
    }
}

struct Shared {
    indexers: BTreeSet<RelayUrl>,
    /// Relay-free, account-free, cache-enabled: observes the neutral public
    /// event level for held lists and in-hand reads.
    local: FavaHandle,
    /// Account-free, cache-enabled, relay work fixed to the indexers, not
    /// routed: the only handle that ever creates relay demand.
    on_indexers: FavaHandle,
    /// Every pubkey in the map or currently being looked up.
    held_authors: Value<BTreeSet<PublicKey>>,
    /// Bumped whenever `lists` changes in a way that can change `routes()`.
    changes: Value<u64>,
    lists: Mutex<Lists>,
    /// `held`'s task, and each lookup's, so `Router::shutdown` can await
    /// their actual completion instead of merely signalling it.
    tasks: TaskTracker,
    held_task: OnceLock<AbortHandle>,
}
impl Shared {
    /// Recomputes held authors and bumps the change counter if `lists`
    /// changed, then releases the lock before waking any attached view.
    fn commit(&self, lists: MutexGuard<'_, Lists>) {
        let wanted = lists.wanted_authors();
        let authors_note = if *self.held_authors.snapshot() != wanted {
            self.held_authors.replace(wanted).ok()
        } else {
            None
        };
        let next = self.changes.snapshot().wrapping_add(1);
        let changes_note = self.changes.replace(next).ok();
        drop(lists);
        if let Some(note) = authors_note {
            note.notify();
        }
        if let Some(note) = changes_note {
            note.notify();
        }
    }
}

/// The one long-lived subscription: kind 10002, authored by every pubkey in
/// the map or being looked up. Consumes the same public `EventRecord` level
/// as apps, so a stored or queued list updates the map with no relay work.
async fn run_held(shared: Arc<Shared>, mut held: Subscription) {
    while let Some(item) = held.next().await {
        match item {
            Item::Event(record) => {
                if record.event().kind != Kind::RelayList {
                    continue;
                }
                let pubkey = record.event().pubkey;
                let list = RelayList::parse(&record);
                let mut lists = shared.lists.lock().expect("outbox lists poisoned");
                if lists.record_list(pubkey, list) {
                    shared.commit(lists);
                }
            }
            Item::Removed(id) => {
                let mut lists = shared.lists.lock().expect("outbox lists poisoned");
                if lists.remove_by_event(id) {
                    shared.commit(lists);
                }
            }
            Item::RelayAdded { .. }
            | Item::RelayRemoved(_)
            | Item::Eose(_)
            | Item::Closed { .. } => {}
        }
    }
}

/// One shared lookup: a fixed-author, fixed-relay subscription on the
/// indexers, released when its last route drops.
struct Lookup {
    pubkeys: BTreeSet<PublicKey>,
    shared: Arc<Shared>,
    task: AbortHandle,
}
impl Drop for Lookup {
    fn drop(&mut self) {
        self.task.abort();
        let mut lists = self.shared.lists.lock().expect("outbox lists poisoned");
        let mut changed = false;
        for pubkey in &self.pubkeys {
            if lists
                .lookups
                .get(pubkey)
                .is_some_and(|weak| weak.upgrade().is_none())
            {
                lists.lookups.remove(pubkey);
                changed = true;
            }
        }
        if changed {
            self.shared.commit(lists);
        }
    }
}

/// One lookup's task: records a relay list as soon as it arrives, and
/// records "none" for whatever an indexer's EOSE leaves unfound.
async fn run_lookup(
    shared: Arc<Shared>,
    pubkeys: BTreeSet<PublicKey>,
    mut subscription: Subscription,
) {
    let mut found: BTreeSet<PublicKey> = BTreeSet::new();
    while let Some(item) = subscription.next().await {
        match item {
            Item::Event(record) => {
                if record.event().kind != Kind::RelayList {
                    continue;
                }
                let pubkey = record.event().pubkey;
                if !pubkeys.contains(&pubkey) {
                    continue;
                }
                found.insert(pubkey);
                let list = RelayList::parse(&record);
                let mut lists = shared.lists.lock().expect("outbox lists poisoned");
                if lists.record_list(pubkey, list) {
                    shared.commit(lists);
                }
            }
            Item::Eose(_) => {
                let mut lists = shared.lists.lock().expect("outbox lists poisoned");
                let mut changed = false;
                for pubkey in pubkeys.iter().filter(|pubkey| !found.contains(*pubkey)) {
                    changed |= lists.record_no_list(*pubkey);
                }
                if changed {
                    shared.commit(lists);
                }
            }
            Item::Closed { .. }
            | Item::Removed(_)
            | Item::RelayAdded { .. }
            | Item::RelayRemoved(_) => {}
        }
    }
}

struct OutboxWork {
    shared: Arc<Shared>,
    request: RouteRequest,
    /// Held while the route is open; the last route drops each lookup.
    _retained: Vec<Arc<Lookup>>,
    /// Set by `routes`, under the `lists` lock, from the same answer it gives.
    finished: AtomicBool,
    /// For each read filter, or the one publication, the relays already picked
    /// and the pubkeys each serves.
    picked: Mutex<Vec<BTreeMap<RelayUrl, BTreeSet<PublicKey>>>>,
}
impl RouterWork for OutboxWork {
    fn routes(&self, _: &[Destination]) -> Vec<Destination> {
        let mut lists = self.shared.lists.lock().expect("outbox lists poisoned");
        let mut destinations = Vec::new();
        // Finished when every pubkey has a list or a recorded "none", or no
        // lookup is still asking for it (no indexers, or a failed subscribe).
        let done = pubkeys(&self.request).iter().all(|pubkey| {
            lists.entries.contains(pubkey)
                || !lists
                    .lookups
                    .get(pubkey)
                    .is_some_and(|lookup| lookup.strong_count() > 0)
        });
        self.finished.store(done, Ordering::Release);
        match &self.request {
            RouteRequest::Read(read) => {
                let mut picked = self.picked.lock().expect("outbox picks poisoned");
                for (filter, picked) in read.filters().iter().zip(picked.iter_mut()) {
                    let (basis, keys) = basis(filter);
                    let mut candidates: BTreeMap<PublicKey, Vec<RelayUrl>> = BTreeMap::new();
                    for key in &keys {
                        if let Some(list) = lists.routes(key) {
                            candidates.insert(
                                *key,
                                match basis {
                                    Basis::Authors => list.write.clone(),
                                    Basis::Tagged => list.read.clone(),
                                },
                            );
                        }
                    }
                    pick_relays(picked, &candidates);
                    for (relay, served) in picked.iter() {
                        destinations.push(Destination {
                            relay: relay.clone(),
                            filters: vec![narrow(filter, basis, served)],
                            covers: match basis {
                                Basis::Authors => served.clone(),
                                Basis::Tagged => BTreeSet::new(),
                            },
                        });
                    }
                }
            }
            RouteRequest::Publication(publication) => {
                let mut covers: BTreeMap<RelayUrl, BTreeSet<PublicKey>> = BTreeMap::new();
                let author = publication.author();
                if let Some(list) = lists.routes(&author) {
                    for relay in &list.write {
                        covers.entry(relay.clone()).or_default().insert(author);
                    }
                }
                let mut candidates: BTreeMap<PublicKey, Vec<RelayUrl>> = BTreeMap::new();
                for recipient in publication.recipients() {
                    if let Some(list) = lists.routes(&recipient) {
                        candidates.insert(recipient, list.read.clone());
                    }
                }
                let mut picked = self.picked.lock().expect("outbox picks poisoned");
                pick_relays(&mut picked[0], &candidates);
                for (relay, recipients) in picked[0].iter() {
                    covers
                        .entry(relay.clone())
                        .or_default()
                        .extend(recipients.iter().copied());
                }
                if goes_to_indexers(publication.kind()) {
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
        destinations
    }
    fn changes(&self) -> Option<Changes> {
        Some(self.shared.changes.live().changes())
    }
    fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
}

/// Profiles (0), contact lists (3) and replaceable events (1xxxx) are what
/// others look up on the indexers, so the indexers get them.
fn goes_to_indexers(kind: Kind) -> bool {
    matches!(kind.as_u16(), 0 | 3 | 10_000..=19_999)
}

fn pubkeys(request: &RouteRequest) -> BTreeSet<PublicKey> {
    match request {
        RouteRequest::Read(read) => read
            .filters()
            .iter()
            .flat_map(|filter| basis(filter).1)
            .collect(),
        RouteRequest::Publication(publication) => {
            let mut pubkeys = publication.recipients();
            pubkeys.insert(publication.author());
            pubkeys
        }
    }
}

/// Which of a read filter's pubkeys pick its relays.
#[derive(Clone, Copy)]
enum Basis {
    /// The filter's `authors`, read from their write relays.
    Authors,
    /// The filter's `#p` pubkeys, read from their read relays. Used only when
    /// the filter names no authors.
    Tagged,
}

/// The pubkeys that route a read filter: its authors, or without authors its
/// `#p` values.
fn basis(filter: &Filter) -> (Basis, BTreeSet<PublicKey>) {
    if let Some(authors) = &filter.authors {
        return (Basis::Authors, authors.clone());
    }
    let tagged = filter
        .generic_tags
        .get(&SingleLetterTag::LOWERCASE_P)
        .into_iter()
        .flatten()
        .filter_map(|value| PublicKey::parse(value).ok())
        .collect();
    (Basis::Tagged, tagged)
}

/// A limited filter stays whole: splitting it changes what it returns.
fn narrow(filter: &Filter, basis: Basis, served: &BTreeSet<PublicKey>) -> Filter {
    let mut narrow = filter.clone();
    if filter.limit.is_none() {
        match basis {
            Basis::Authors => narrow.authors = Some(served.clone()),
            Basis::Tagged => {
                narrow.generic_tags.insert(
                    SingleLetterTag::LOWERCASE_P,
                    served.iter().map(PublicKey::to_hex).collect(),
                );
            }
        }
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

/// One pubkey's parsed relay list, kept beside the event it came from.
struct RelayList {
    id: EventId,
    created_at: Timestamp,
    read: Vec<RelayUrl>,
    write: Vec<RelayUrl>,
}
impl RelayList {
    fn parse(record: &EventRecord) -> Self {
        let event = record.event();
        let mut list = Self {
            id: event.id,
            created_at: event.created_at,
            read: Vec::new(),
            write: Vec::new(),
        };
        for (relay, metadata) in event.tags.iter().filter_map(|tag| {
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

/// What the router knows about one pubkey's relay list.
enum Known {
    /// Its newest relay list.
    List(Arc<RelayList>),
    /// Looked up, and no relay list was found.
    NoList,
}

/// The router's bounded memory: pubkey to `Known`, least recently used
/// evicted, plus the bookkeeping needed to keep it current.
struct Lists {
    entries: LruCache<PublicKey, Known>,
    /// Maps a held list's event id back to its pubkey, so removing that id
    /// removes the right entry.
    by_event: BTreeMap<EventId, PublicKey>,
    /// Live lookups shared by the routes that need them.
    lookups: BTreeMap<PublicKey, Weak<Lookup>>,
}
impl Default for Lists {
    fn default() -> Self {
        Self {
            entries: LruCache::new(
                NonZeroUsize::new(CAPACITY).expect("outbox capacity is not zero"),
            ),
            by_event: BTreeMap::new(),
            lookups: BTreeMap::new(),
        }
    }
}
impl Lists {
    fn wanted_authors(&self) -> BTreeSet<PublicKey> {
        self.entries
            .iter()
            .map(|(pubkey, _)| *pubkey)
            .chain(self.lookups.keys().copied())
            .collect()
    }

    fn tracked(&self, pubkey: &PublicKey) -> bool {
        self.entries.contains(pubkey) || self.lookups.contains_key(pubkey)
    }

    /// Sets a pubkey's entry unconditionally. Used only when the pubkey is
    /// newly entering the map, so there is nothing to compare against. Over
    /// capacity, the least recently used entry goes, and its event id with it.
    fn set_known(&mut self, pubkey: PublicKey, known: Known) {
        if let Some(Known::List(old)) = self.entries.peek(&pubkey) {
            self.by_event.remove(&old.id);
        }
        let new_id = match &known {
            Known::List(list) => Some(list.id),
            Known::NoList => None,
        };
        if let Some((_, Known::List(gone))) = self.entries.push(pubkey, known) {
            self.by_event.remove(&gone.id);
        }
        if let Some(id) = new_id {
            self.by_event.insert(id, pubkey);
        }
    }

    /// Records a relay list for an already-tracked pubkey, if it is newer
    /// than what is held. Returns whether the entry changed.
    fn record_list(&mut self, pubkey: PublicKey, list: RelayList) -> bool {
        if !self.tracked(&pubkey) {
            return false;
        }
        let newer = match self.entries.peek(&pubkey) {
            Some(Known::List(existing)) => list.created_at > existing.created_at,
            Some(Known::NoList) | None => true,
        };
        if !newer {
            return false;
        }
        self.set_known(pubkey, Known::List(Arc::new(list)));
        true
    }

    /// Records that a pubkey's lookup found nothing, only if it still has no
    /// entry. Returns whether the entry changed.
    fn record_no_list(&mut self, pubkey: PublicKey) -> bool {
        if self.entries.contains(&pubkey) {
            return false;
        }
        self.set_known(pubkey, Known::NoList);
        true
    }

    /// Removes the entry whose current list has this event id, if any.
    /// Returns whether an entry was removed.
    fn remove_by_event(&mut self, id: EventId) -> bool {
        let Some(pubkey) = self.by_event.remove(&id) else {
            return false;
        };
        self.entries.pop(&pubkey).is_some()
    }

    /// The relay list for routing, touching the entry for LRU purposes.
    /// `NoList` and no entry both give `None`.
    fn routes(&mut self, pubkey: &PublicKey) -> Option<Arc<RelayList>> {
        match self.entries.get(pubkey)? {
            Known::List(list) => Some(Arc::clone(list)),
            Known::NoList => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::{Keys, SecretKey};

    fn relay(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    fn event_id(value: u32) -> EventId {
        let mut bytes = [0u8; 32];
        bytes[28..].copy_from_slice(&value.to_be_bytes());
        EventId::from_slice(&bytes).unwrap()
    }

    /// A valid, deterministic public key: cheaper than `Keys::generate()`.
    fn pubkey(seed: u64) -> PublicKey {
        let mut bytes = [0u8; 32];
        bytes[24..].copy_from_slice(&(seed + 1).to_be_bytes());
        Keys::new(SecretKey::from_slice(&bytes).unwrap()).public_key()
    }

    fn list(id: EventId, time: u64, write: &[&str]) -> RelayList {
        RelayList {
            id,
            created_at: Timestamp::from_secs(time),
            read: Vec::new(),
            write: write.iter().map(|name| relay(name)).collect(),
        }
    }

    fn write_relays(lists: &Lists, pubkey: &PublicKey) -> Option<Vec<RelayUrl>> {
        match lists.entries.peek(pubkey) {
            Some(Known::List(list)) => Some(list.write.clone()),
            _ => None,
        }
    }

    #[test]
    fn a_newer_list_replaces_a_held_list_and_an_older_one_changes_nothing() {
        let mut lists = Lists::default();
        let alice = pubkey(1);
        lists.set_known(
            alice,
            Known::List(Arc::new(list(event_id(1), 100, &["old"]))),
        );

        assert!(
            !lists.record_list(alice, list(event_id(2), 50, &["older"])),
            "an older list changes nothing"
        );
        assert_eq!(write_relays(&lists, &alice), Some(vec![relay("old")]));

        assert!(
            lists.record_list(alice, list(event_id(3), 200, &["new"])),
            "a newer list replaces the held one"
        );
        assert_eq!(write_relays(&lists, &alice), Some(vec![relay("new")]));
    }

    #[test]
    fn a_newer_list_replaces_nolist() {
        let mut lists = Lists::default();
        let alice = pubkey(2);
        lists.set_known(alice, Known::NoList);

        assert!(lists.record_list(alice, list(event_id(1), 100, &["new"])));
        assert_eq!(write_relays(&lists, &alice), Some(vec![relay("new")]));
    }

    #[test]
    fn removing_a_held_lists_id_removes_its_entry_and_an_unknown_id_changes_nothing() {
        let mut lists = Lists::default();
        let alice = pubkey(3);
        lists.set_known(alice, Known::List(Arc::new(list(event_id(1), 100, &["r"]))));

        assert!(
            !lists.remove_by_event(event_id(2)),
            "removing an unknown id changes nothing"
        );
        assert!(lists.entries.contains(&alice));

        assert!(lists.remove_by_event(event_id(1)));
        assert!(!lists.entries.contains(&alice));
        assert!(!lists.by_event.contains_key(&event_id(1)));
    }

    #[test]
    fn eviction_removes_the_least_recently_used_entry_and_its_by_event_id() {
        let mut lists = Lists::default();
        let pubkeys: Vec<PublicKey> = (0..=CAPACITY as u64).map(pubkey).collect();
        for (i, key) in pubkeys.iter().enumerate() {
            lists.set_known(
                *key,
                Known::List(Arc::new(list(event_id(i as u32), 100, &["r"]))),
            );
        }

        assert_eq!(lists.entries.len(), CAPACITY);
        assert!(
            !lists.entries.contains(&pubkeys[0]),
            "the least recently used entry was evicted"
        );
        assert!(!lists.by_event.contains_key(&event_id(0)));
        assert!(lists.entries.contains(&pubkeys[CAPACITY]));
    }

    #[test]
    fn a_list_with_no_write_relays_stays_list() {
        let mut lists = Lists::default();
        let bob = pubkey(4);
        lists.set_known(
            bob,
            Known::List(Arc::new(RelayList {
                id: event_id(1),
                created_at: Timestamp::from_secs(1),
                read: vec![relay("inbox")],
                write: Vec::new(),
            })),
        );

        assert!(matches!(lists.entries.peek(&bob), Some(Known::List(_))));
    }
}
