//! The relays an app always wants a route to include.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use fava::PreparedRouter;
use fava_live::{Changes, Live, Value};
use fava_primitives::{FilterSnapshot, RelayUrl};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};

/// Puts its relays in every route: with all the filters of a read, and with no filters for a
/// publication. Covers no one, so a later router still covers the pubkeys nothing else covers.
///
/// A cheap handle: clones share one relay list, so the app asks `Fava::router::<AppRouter>()`
/// after installing the router. [`add`](Self::add) and
/// [`set`](Self::set) reach routes already open; routes only grow, so [`remove`](Self::remove)
/// and the relays `set` drops affect only routes opened later.
#[derive(Clone)]
pub struct AppRouter {
    relays: Arc<Value<BTreeSet<RelayUrl>>>,
    changing: Arc<Mutex<()>>,
}

impl std::fmt::Debug for AppRouter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("AppRouter")
            .field(&*self.relays.snapshot())
            .finish()
    }
}

impl AppRouter {
    /// A router with these relays as its starting list, for
    /// [`FavaBuilder::routers`](fava::FavaBuilder::routers). `fava.router::<AppRouter>()` hands
    /// back the installed handle.
    pub fn build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter {
        let relays: Vec<_> = relays.into_iter().collect();
        PreparedRouter::new(move |_| Self::new(relays.clone()))
    }

    fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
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

impl Router for AppRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(AppWork {
            relays: Arc::clone(&self.relays),
            filters: request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default(),
        })
    }
}

struct AppWork {
    relays: Arc<Value<BTreeSet<RelayUrl>>>,
    filters: Vec<FilterSnapshot>,
}

impl RouterWork for AppWork {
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

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
