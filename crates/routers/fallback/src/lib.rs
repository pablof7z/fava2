//! The ordinary last router for routes earlier routers leave uncovered.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use fava::PreparedRouter;
use fava_live::{Changes, Live, Value};
use fava_primitives::{FilterSnapshot, PublicKey, RelayUrl, SingleLetterTag};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork, recipients};

/// Covers request pubkeys no earlier router covers. List it last.
///
/// Initial relays are given to [`FallbackRouter::build`], and [`FallbackRouter::add`],
/// [`FallbackRouter::remove`] and [`FallbackRouter::set`] change them later. Clones share one
/// relay set, so the app asks `Fava::router::<FallbackRouter>()` after installing the router.
#[derive(Clone)]
pub struct FallbackRouter {
    relays: Arc<Value<BTreeSet<RelayUrl>>>,
    adding: Arc<Mutex<()>>,
}

impl FallbackRouter {
    /// A fallback with these relays as its starting list, for
    /// [`FavaBuilder::routers`](fava::FavaBuilder::routers). `fava.router::<FallbackRouter>()`
    /// hands back the installed handle.
    pub fn build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter {
        let relays: Vec<_> = relays.into_iter().collect();
        PreparedRouter::new(move |_| Self::new(relays.clone()))
    }

    fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self {
            relays: Arc::new(Value::new(relays.into_iter().collect())),
            adding: Arc::new(Mutex::new(())),
        }
    }

    /// Adds a relay. Routes already open gain it on their next pass.
    pub fn add(&self, relay: RelayUrl) {
        self.change(|relays| relays.insert(relay));
    }

    /// Removes a relay. Routes already open keep it (routes only grow); routes opened later do
    /// not get it.
    pub fn remove(&self, relay: &RelayUrl) {
        self.change(|relays| relays.remove(relay));
    }

    /// Replaces the relays. Routes already open gain the new ones and keep the dropped ones;
    /// routes opened later get exactly this list.
    pub fn set(&self, relays: impl IntoIterator<Item = RelayUrl>) {
        let replacement: BTreeSet<_> = relays.into_iter().collect();
        self.change(|relays| {
            let changed = *relays != replacement;
            *relays = replacement;
            changed
        });
    }

    fn change(&self, edit: impl FnOnce(&mut BTreeSet<RelayUrl>) -> bool) {
        let _adding = self.adding.lock().expect("fallback adding poisoned");
        let mut relays = self.relays.snapshot().as_ref().clone();
        if edit(&mut relays) {
            self.relays
                .set(relays)
                .expect("fallback relays are never closed");
        }
    }

    /// The relays it covers with, live.
    pub fn relays(&self) -> Live<BTreeSet<RelayUrl>> {
        self.relays.live()
    }
}

impl Router for FallbackRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(FallbackWork {
            relays: Arc::clone(&self.relays),
            request: request.clone(),
        })
    }
}

struct FallbackWork {
    relays: Arc<Value<BTreeSet<RelayUrl>>>,
    request: RouteRequest,
}

impl RouterWork for FallbackWork {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation {
        let relays = self.relays.snapshot();
        let covered = earlier
            .iter()
            .flat_map(|destination| destination.covers.iter().copied())
            .collect::<BTreeSet<_>>();
        let mut destinations = Vec::new();
        let mut include = |filters: Vec<FilterSnapshot>, covers: BTreeSet<PublicKey>| {
            for relay in relays.iter() {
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
                            narrowed.authors = Some(remaining.clone());
                            include(vec![narrowed], remaining);
                        }
                        None => {
                            let tagged: BTreeSet<PublicKey> = filter
                                .generic_tags
                                .get(&SingleLetterTag::LOWERCASE_P)
                                .into_iter()
                                .flatten()
                                .filter_map(|value| PublicKey::from_hex(value).ok())
                                .collect();
                            if !tagged.is_empty() {
                                let remaining: BTreeSet<_> =
                                    tagged.difference(&covered).copied().collect();
                                if remaining.is_empty() {
                                    continue;
                                }
                                let mut narrowed = filter.clone();
                                narrowed.generic_tags.insert(
                                    SingleLetterTag::LOWERCASE_P,
                                    remaining.iter().map(PublicKey::to_hex).collect(),
                                );
                                include(vec![narrowed], remaining);
                            } else if !earlier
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
