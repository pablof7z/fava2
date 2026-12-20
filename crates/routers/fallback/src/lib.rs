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
                            let covered = covered_for_author_filter(earlier, filter);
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
                                let covered = covered_for_tagged_p_filter(earlier, filter);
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
                let covered = earlier
                    .iter()
                    .flat_map(|destination| destination.covers.iter().copied())
                    .collect::<BTreeSet<_>>();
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

fn covered_for_author_filter(
    earlier: &[Destination],
    requested: &FilterSnapshot,
) -> BTreeSet<PublicKey> {
    let mut covered = BTreeSet::new();
    let Some(requested_authors) = &requested.authors else {
        return covered;
    };
    for destination in earlier {
        if destination.covers.is_empty() {
            continue;
        }
        for earlier_filter in &destination.filters {
            if !non_basis_constraints_cover(earlier_filter, requested, false) {
                continue;
            }
            if earlier_filter.limit.is_some()
                && !earlier_filter
                    .authors
                    .as_ref()
                    .is_some_and(|authors| authors.is_subset(requested_authors))
            {
                continue;
            }
            for &key in &destination.covers {
                if earlier_filter
                    .authors
                    .as_ref()
                    .is_none_or(|authors| authors.contains(&key))
                {
                    covered.insert(key);
                }
            }
        }
    }
    covered
}

fn covered_for_tagged_p_filter(
    earlier: &[Destination],
    requested: &FilterSnapshot,
) -> BTreeSet<PublicKey> {
    let mut covered = BTreeSet::new();
    let Some(requested_p) = requested.generic_tags.get(&SingleLetterTag::LOWERCASE_P) else {
        return covered;
    };
    for destination in earlier {
        if destination.covers.is_empty() {
            continue;
        }
        for earlier_filter in &destination.filters {
            if earlier_filter.authors.is_some()
                || !non_basis_constraints_cover(earlier_filter, requested, true)
            {
                continue;
            }
            let earlier_p = earlier_filter
                .generic_tags
                .get(&SingleLetterTag::LOWERCASE_P);
            if earlier_filter.limit.is_some()
                && !earlier_p.is_some_and(|values| values.is_subset(requested_p))
            {
                continue;
            }
            for &key in &destination.covers {
                if earlier_p.is_none_or(|values| values.contains(&key.to_hex())) {
                    covered.insert(key);
                }
            }
        }
    }
    covered
}

fn non_basis_constraints_cover(
    earlier: &FilterSnapshot,
    requested: &FilterSnapshot,
    skip_p_tag: bool,
) -> bool {
    if earlier.limit.is_some() {
        // Under a limit, any broader dimension can admit newer events that displace `requested`'s
        // matches out of the top `limit`, so only an equal (or earlier-`since` / larger-`limit`)
        // filter can cover `requested`.
        let same_non_basis_tags = earlier
            .generic_tags
            .iter()
            .filter(|(tag, _)| !(skip_p_tag && **tag == SingleLetterTag::LOWERCASE_P))
            .eq(requested
                .generic_tags
                .iter()
                .filter(|(tag, _)| !(skip_p_tag && **tag == SingleLetterTag::LOWERCASE_P)));
        return earlier.ids == requested.ids
            && earlier.kinds == requested.kinds
            && earlier.until == requested.until
            && earlier
                .since
                .is_none_or(|since| requested.since.is_some_and(|req| since <= req))
            && earlier
                .limit
                .is_none_or(|limit| requested.limit.is_some_and(|req| limit >= req))
            && same_non_basis_tags;
    }
    earlier
        .ids
        .as_ref()
        .is_none_or(|ids| requested.ids.as_ref().is_some_and(|req| req.is_subset(ids)))
        && earlier.kinds.as_ref().is_none_or(|kinds| {
            requested
                .kinds
                .as_ref()
                .is_some_and(|req| req.is_subset(kinds))
        })
        && earlier
            .since
            .is_none_or(|since| requested.since.is_some_and(|req| since <= req))
        && earlier
            .until
            .is_none_or(|until| requested.until.is_some_and(|req| until >= req))
        && earlier.generic_tags.iter().all(|(tag, values)| {
            if skip_p_tag && *tag == SingleLetterTag::LOWERCASE_P {
                return true;
            }
            requested
                .generic_tags
                .get(tag)
                .is_some_and(|req| req.is_subset(values))
        })
}

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests;
