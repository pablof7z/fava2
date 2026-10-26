//! The ordinary last router for routes earlier routers leave uncovered.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;

use fava_primitives::{Filter, PublicKey, RelayUrl};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork, recipients};

/// Covers request pubkeys no earlier router covers. List it last.
pub struct Fallback(BTreeSet<RelayUrl>);

impl Fallback {
    pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self(relays.into_iter().collect())
    }
}

impl Router for Fallback {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(FallbackWork {
            relays: self.0.clone(),
            request: request.clone(),
        })
    }
}

struct FallbackWork {
    relays: BTreeSet<RelayUrl>,
    request: RouteRequest,
}

impl RouterWork for FallbackWork {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation {
        let covered = earlier
            .iter()
            .flat_map(|destination| destination.covers.iter().copied())
            .collect::<BTreeSet<_>>();
        let mut destinations = Vec::new();
        let mut include = |filters: Vec<Filter>, covers: BTreeSet<PublicKey>| {
            for relay in &self.relays {
                destinations.push(Destination {
                    relay: relay.clone(),
                    filters: filters.clone(),
                    covers: covers.clone(),
                });
            }
        };

        match &self.request {
            RouteRequest::Read(read) => {
                for filter in read.filters() {
                    match &filter.authors {
                        Some(authors) => {
                            let remaining: BTreeSet<_> =
                                authors.difference(&covered).copied().collect();
                            if remaining.is_empty() {
                                continue;
                            }
                            let mut narrowed = filter.clone();
                            if filter.limit.is_none() {
                                narrowed.authors = Some(remaining.clone());
                            }
                            include(vec![narrowed], remaining);
                        }
                        None => {
                            if !earlier
                                .iter()
                                .any(|destination| destination.filters.contains(filter))
                            {
                                include(vec![filter.clone()], BTreeSet::new());
                            }
                        }
                    }
                }
            }
            RouteRequest::Publication(event) => {
                let mut pubkeys = recipients(event);
                pubkeys.insert(event.pubkey);
                let remaining: BTreeSet<_> = pubkeys.difference(&covered).copied().collect();
                if !remaining.is_empty() {
                    include(Vec::new(), remaining);
                }
            }
        }

        RouterObservation {
            destinations,
            finished: true,
        }
    }
}
