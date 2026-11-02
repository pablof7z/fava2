//! The relays an app always wants a route to include.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;

use fava_primitives::RelayUrl;
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};

/// Puts its relays in every route: with all the filters of a read, and with no filters for a
/// publication. Covers no one, so a later router still covers the pubkeys nothing else covers.
#[derive(Debug, Clone)]
pub struct AppRelays(BTreeSet<RelayUrl>);

impl AppRelays {
    /// A router with these relays, fixed for its lifetime.
    pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self(relays.into_iter().collect())
    }
}

impl Router for AppRelays {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let filters = request
            .as_read()
            .map(|read| read.filters().to_vec())
            .unwrap_or_default();
        Box::new(AppRelaysWork(
            self.0
                .iter()
                .map(|relay| Destination {
                    relay: relay.clone(),
                    filters: filters.clone(),
                    covers: BTreeSet::new(),
                })
                .collect(),
        ))
    }
}

struct AppRelaysWork(Vec<Destination>);

impl RouterWork for AppRelaysWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.0.clone(),
            finished: true,
        }
    }
}
