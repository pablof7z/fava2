//! Relays the app always wants included.
#![doc = include_str!("../README.md")]
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
use nostr::prelude::RelayUrl;
use std::collections::BTreeSet;

/// Includes the app's relays in every route. They cover no one specific, so
/// they never stop a later router from covering a pubkey.
pub struct AppRelays(BTreeSet<RelayUrl>);
impl AppRelays {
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
        Box::new(Include(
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
struct Include(Vec<Destination>);
impl RouterWork for Include {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.0.clone(),
            finished: true,
        }
    }
}
