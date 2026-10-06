//! The last router: fixed relays for whatever the routers before it left uncovered.
#![doc = include_str!("../README.md")]
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork, recipients};
use nostr::prelude::RelayUrl;
use std::collections::BTreeSet;

/// Covers every pubkey no earlier router covered. List it last.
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
        let covered: BTreeSet<_> = earlier
            .iter()
            .flat_map(|destination| destination.covers.iter().copied())
            .collect();
        let mut picks = Vec::new();
        let mut include = |filters: Vec<_>, covers: BTreeSet<_>| {
            for relay in &self.relays {
                picks.push(Destination {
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
                            let rest: BTreeSet<_> = authors.difference(&covered).copied().collect();
                            if rest.is_empty() {
                                continue;
                            }
                            // A limited filter stays whole: splitting it changes what it returns.
                            let mut narrow = filter.clone();
                            if filter.limit.is_none() {
                                narrow.authors = Some(rest.clone());
                            }
                            include(vec![narrow], rest);
                        }
                        None => {
                            let carried = earlier
                                .iter()
                                .any(|destination| destination.filters.contains(filter));
                            if !carried {
                                include(vec![filter.clone()], BTreeSet::new());
                            }
                        }
                    }
                }
            }
            RouteRequest::Publication(publication) => {
                let mut pubkeys = recipients(publication);
                pubkeys.insert(publication.pubkey);
                let rest: BTreeSet<_> = pubkeys.difference(&covered).copied().collect();
                if !rest.is_empty() {
                    include(Vec::new(), rest);
                }
            }
        }
        RouterObservation {
            destinations: picks,
            finished: true,
        }
    }
}
