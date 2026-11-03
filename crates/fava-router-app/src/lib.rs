//! The relays an app always wants a route to include.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use fava_live::{Changes, Live, Value};
use fava_primitives::{FilterSnapshot, RelayUrl};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};

/// Puts its relays in every route: with all the filters of a read, and with no filters for a
/// publication. Covers no one, so a later router still covers the pubkeys nothing else covers.
///
/// A cheap handle: clones share one relay list, so the app keeps a clone (or asks
/// `Fava::router::<AppRelays>()`) after installing the router. [`add`](Self::add) and
/// [`set`](Self::set) reach routes already open; routes only grow, so [`remove`](Self::remove)
/// and the relays `set` drops affect only routes opened later.
#[derive(Clone)]
pub struct AppRelays {
    relays: Arc<Value<BTreeSet<RelayUrl>>>,
    changing: Arc<Mutex<()>>,
}

impl std::fmt::Debug for AppRelays {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("AppRelays")
            .field(&*self.relays.snapshot())
            .finish()
    }
}

impl AppRelays {
    /// A router with these relays as its starting list.
    pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self {
            relays: Arc::new(Value::new(relays.into_iter().collect())),
            changing: Arc::new(Mutex::new(())),
        }
    }

    /// The relay list, live.
    pub fn relays(&self) -> Live<BTreeSet<RelayUrl>> {
        self.relays.live()
    }

    /// Adds a relay. Routes already open gain it on their next pass.
    pub fn add(&self, relay: RelayUrl) {
        self.change(|relays| relays.insert(relay));
    }

    /// Removes a relay from the list. Routes already open keep it (routes only grow); routes
    /// opened later do not get it.
    pub fn remove(&self, relay: &RelayUrl) {
        self.change(|relays| relays.remove(relay));
    }

    /// Replaces the relay list. Routes already open gain the relays new to the list and keep the
    /// ones it drops; routes opened later get exactly this list.
    pub fn set(&self, relays: impl IntoIterator<Item = RelayUrl>) {
        let replacement: BTreeSet<_> = relays.into_iter().collect();
        self.change(|relays| {
            let changed = *relays != replacement;
            *relays = replacement;
            changed
        });
    }

    fn change(&self, edit: impl FnOnce(&mut BTreeSet<RelayUrl>) -> bool) {
        let _changing = self.changing.lock().expect("app relays poisoned");
        let mut relays = self.relays.snapshot().as_ref().clone();
        if edit(&mut relays) {
            self.relays
                .set(relays)
                .expect("app relays are never closed");
        }
    }
}

impl Router for AppRelays {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(AppRelaysWork {
            relays: Arc::clone(&self.relays),
            filters: request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default(),
        })
    }
}

struct AppRelaysWork {
    relays: Arc<Value<BTreeSet<RelayUrl>>>,
    filters: Vec<FilterSnapshot>,
}

impl RouterWork for AppRelaysWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self
                .relays
                .snapshot()
                .iter()
                .map(|relay| Destination {
                    relay: relay.clone(),
                    filters: self.filters.clone(),
                    covers: BTreeSet::new(),
                })
                .collect(),
            finished: true,
        }
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.relays.live().changes())
    }
}
