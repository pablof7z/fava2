//! A subscription's relay demand (held route and REQs) and the fold of the
//! REQ states into per-relay replies and the whole-subscription EOSE.

use std::collections::BTreeMap;

use fava_relay::{Req, ReqPhase, ReqState};
use fava_routing::Route;
use nostr::prelude::{Filter, RelayUrl};

use crate::results::{RelayReply, RelayStatus};

/// A relay and a filter's identity as a map key: the filter's fields are
/// ordered sets, so equal filters print alike.
pub(crate) type ReqKey = (RelayUrl, String);

/// A filter's identity as a map key: its fields are ordered sets, so equal
/// filters print alike.
pub(crate) fn filter_key(filter: &Filter) -> String {
    format!("{filter:?}")
}

/// One relay-and-filter pair's demand: holding `req` is the demand, and its
/// state is read from it, never mirrored.
pub(crate) struct HeldReq {
    pub(crate) relay: RelayUrl,
    /// The route's narrowed filters, reported as `RelayReply::filters`
    /// without recomputation.
    pub(crate) filters: Vec<Filter>,
    pub(crate) req: Req,
}

/// A subscription's relay demand: one route for the applied request and one
/// REQ per relay-and-filter pair that request wants. Release is this value's
/// own drop (`Holder::drop`), not a background task's cleanup.
pub(crate) struct Held {
    /// The applied request this demand was built for.
    pub(crate) request_number: u64,
    pub(crate) route: Option<Route>,
    pub(crate) reqs: BTreeMap<ReqKey, HeldReq>,
}

/// Reads every held REQ's current state, once per fold (design.md Decision 3).
pub(crate) fn read_held_states(held: &Held) -> BTreeMap<ReqKey, ReqState> {
    held.reqs
        .iter()
        .map(|(key, held_req)| (key.clone(), (*held_req.req.state().snapshot()).clone()))
        .collect()
}

/// design.md Decision 2, task 1.2's mapping: every held REQ on a relay
/// `Closed` folds to `RelayStatus::Closed` (the last message, in `states`'
/// order), not eosed; of the rest (not `Closed`), all `Pending` folds to
/// `Pending`, any other mix folds to `Active`, and the relay has eosed when
/// every open REQ has.
/// `states` is never empty: callers only fold a relay with at least one held REQ.
pub(crate) fn relay_status(states: &[ReqState]) -> (RelayStatus, bool) {
    let open: Vec<&ReqState> = states
        .iter()
        .filter(|state| !matches!(state.phase, ReqPhase::Closed(_)))
        .collect();
    if open.is_empty() {
        let message = states
            .iter()
            .rev()
            .find_map(|state| match &state.phase {
                ReqPhase::Closed(message) => Some(message.clone()),
                _ => None,
            })
            .expect("a relay with no open REQ has at least one closed REQ");
        return (RelayStatus::Closed(message), false);
    }
    let eosed = open.iter().all(|state| state.eosed);
    if open
        .iter()
        .all(|state| matches!(state.phase, ReqPhase::Pending))
    {
        return (RelayStatus::Pending, eosed);
    }
    (RelayStatus::Active, eosed)
}

pub(crate) fn whole_subscription_eose<'a>(
    routing_pending: bool,
    relays: impl IntoIterator<Item = &'a RelayReply>,
) -> bool {
    !routing_pending
        && relays
            .into_iter()
            .all(|reply| reply.eosed || matches!(reply.status, RelayStatus::Closed(_)))
}

/// design.md Decision 2: a relay's status and reply is the fold of the
/// states of the REQs this subscription holds on it. `states` must hold
/// every current state for every `ReqKey` in `held.reqs`.
///
/// While `held.request_number` has not caught up with the applied request
/// (`routing_pending`), an `Eosed` or `Closed` state is a settled answer to
/// the *previous* request, not the one results now show: it folds as active
/// and not eosed here, so a relay never reads settled for a request it has not yet run.
pub(crate) fn fold_relays(
    held: &Held,
    states: &BTreeMap<ReqKey, ReqState>,
    routing_pending: bool,
) -> BTreeMap<RelayUrl, RelayReply> {
    let mut by_relay: BTreeMap<RelayUrl, Vec<(&HeldReq, ReqState)>> = BTreeMap::new();
    for (key, held_req) in &held.reqs {
        let mut state = states
            .get(key)
            .expect("read_held_states covers every held REQ")
            .clone();
        if routing_pending && (state.eosed || matches!(state.phase, ReqPhase::Closed(_))) {
            state = ReqState {
                phase: ReqPhase::Active,
                eosed: false,
            };
        }
        by_relay
            .entry(held_req.relay.clone())
            .or_default()
            .push((held_req, state));
    }
    by_relay
        .into_iter()
        .map(|(relay, entries)| {
            let filters = entries
                .iter()
                .flat_map(|(held_req, _)| held_req.filters.iter().cloned())
                .collect();
            let states: Vec<ReqState> = entries.iter().map(|(_, state)| state.clone()).collect();
            let (status, eosed) = relay_status(&states);
            let closed = states.iter().rev().find_map(|state| match &state.phase {
                ReqPhase::Closed(message) => Some(message.clone()),
                _ => None,
            });
            let forged = entries
                .iter()
                .map(|(held_req, _)| *held_req.req.forged().snapshot())
                .max()
                .unwrap_or(0);
            (
                relay,
                RelayReply {
                    filters,
                    status,
                    eosed,
                    closed,
                    forged,
                },
            )
        })
        .collect()
}

/// design.md Decision 1: `Results::eose` is settled routing (the held demand
/// matches the applied request) with every relay Eosed or Closed.
pub(crate) fn results_eose(routing_pending: bool, relays: &BTreeMap<RelayUrl, RelayReply>) -> bool {
    whole_subscription_eose(routing_pending, relays.values())
}
