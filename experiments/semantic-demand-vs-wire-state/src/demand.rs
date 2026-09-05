//! Semantic demand owners: Subscriptions and Publications.
//!
//! # Invariant
//!
//! This module contains zero wire vocabulary. Search this file for
//! `ConnectionId`, `ReqId`, authentication state, backoff, or retry count
//! and the result must be empty. That absence is what the experiment proves.
//!
//! `ReadDemand` fields: `relay`, `filter`, `contributors`.
//! `SendDemand` fields: `relay`, `event`.
//! Neither field list contains connection or request identity.
//!
//! # Outcome ownership
//!
//! Delivery outcomes are owned by Publications in its internal `committed` map.
//! Relays **does not** hold a reference into this map. Instead, Relays publishes
//! settled outcomes through its own public state (`Relays::settled_outcomes`), and
//! Publications independently calls [`Publications::commit_outcomes`] to durably
//! record them. The decision of *when* to commit belongs to Publications (via World),
//! not to Relays.

use std::collections::{HashMap, HashSet};

/// Relay URL used as an opaque relay identity in this experiment.
pub type RelayUrl = String;

/// Opaque event identity.
pub type EventId = String;

/// Minimal Nostr filter: a sorted, deduplicated set of event kinds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Filter {
    pub kinds: Vec<u64>,
}

impl Filter {
    pub fn kinds(kinds: impl IntoIterator<Item = u64>) -> Self {
        let mut v: Vec<u64> = kinds.into_iter().collect();
        v.sort_unstable();
        v.dedup();
        Self { kinds: v }
    }
}

/// An already-signed Nostr event. Immutable after creation.
/// The `id` never changes across any wire operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedEvent {
    pub id: EventId,
    pub kind: u64,
    pub content: String,
}

// ── Subscriptions ─────────────────────────────────────────────────────────────

/// Stable demand identity for a normalized `(relay, filter)` pair.
/// Equivalent queries share one `DemandKey`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DemandKey(pub u64);

/// Identity of one semantic contributor to a shared demand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContributorId(pub u64);

/// Complete state for one normalized read demand.
///
/// # Owned fields
/// `relay: RelayUrl`, `filter: Filter`, `contributors: HashSet<ContributorId>`.
///
/// # Absent by construction
/// `ConnectionId`, `ReqId`, wire phase, backoff state, retry count.
#[derive(Clone, Debug)]
pub struct ReadDemand {
    pub relay: RelayUrl,
    pub filter: Filter,
    /// Exact contributor identities. Never an anonymous count.
    pub contributors: HashSet<ContributorId>,
}

/// Semantic read-demand owner.
///
/// Maps normalized `(relay, filter)` pairs to stable demand keys and exact
/// contributor identity sets. Never stores connection ids, request ids, or
/// any wire-phase transition.
pub struct Subscriptions {
    next_key: u64,
    next_contributor: u64,
    demands: HashMap<DemandKey, ReadDemand>,
    /// Normalized `(relay, sorted-kinds)` → `DemandKey` for sharing.
    normalized: HashMap<(RelayUrl, Vec<u64>), DemandKey>,
}

impl Default for Subscriptions {
    fn default() -> Self {
        Self::new()
    }
}

impl Subscriptions {
    pub fn new() -> Self {
        Self {
            next_key: 0,
            next_contributor: 0,
            demands: HashMap::new(),
            normalized: HashMap::new(),
        }
    }

    /// Open a subscription for `(relay, filter)`.
    ///
    /// Returns a stable [`DemandKey`] and a unique [`ContributorId`].
    /// Equivalent `(relay, filter)` pairs share the same `DemandKey`.
    pub fn subscribe(
        &mut self,
        relay: RelayUrl,
        filter: Filter,
    ) -> (DemandKey, ContributorId) {
        let norm = (relay.clone(), filter.kinds.clone());
        let key = if let Some(&k) = self.normalized.get(&norm) {
            k
        } else {
            let k = DemandKey(self.next_key);
            self.next_key += 1;
            self.demands.insert(
                k,
                ReadDemand {
                    relay: relay.clone(),
                    filter: filter.clone(),
                    contributors: HashSet::new(),
                },
            );
            self.normalized.insert(norm, k);
            k
        };

        let contributor = ContributorId(self.next_contributor);
        self.next_contributor += 1;
        self.demands
            .get_mut(&key)
            .expect("demand present")
            .contributors
            .insert(contributor);
        (key, contributor)
    }

    /// Remove one contributor.
    ///
    /// Returns `true` if this was the last contributor; the demand is then
    /// removed. Only that last removal should cause a `CLOSE` at the wire level.
    pub fn unsubscribe(&mut self, key: DemandKey, contributor: ContributorId) -> bool {
        let Some(demand) = self.demands.get_mut(&key) else {
            return false;
        };
        demand.contributors.remove(&contributor);
        if demand.contributors.is_empty() {
            let relay = demand.relay.clone();
            let kinds = demand.filter.kinds.clone();
            self.demands.remove(&key);
            self.normalized.remove(&(relay, kinds));
            true
        } else {
            false
        }
    }

    /// The complete current demand level. Contains no wire state.
    pub fn current_demands(&self) -> &HashMap<DemandKey, ReadDemand> {
        &self.demands
    }
}

// ── Publications ──────────────────────────────────────────────────────────────

/// Stable identity for one accepted publication.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PublicationId(pub u64);

/// Semantic delivery outcome for one `(relay, event)` obligation.
///
/// `Waiting` is unfinished. All other variants are terminal. None carry a
/// `ConnectionId` or `ReqId`; they are purely semantic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeliveryOutcome {
    /// No terminal answer from this relay yet (or not yet committed).
    Waiting,
    /// Relay confirmed `OK true` for this exact event id.
    Accepted,
    /// Relay confirmed `OK false` for a non-authentication reason.
    Refused(String),
    /// Locally stopped (authentication declined, failed, etc.).
    Stopped(String),
}

// ── Publications ──────────────────────────────────────────────────────────────

/// Complete state for one accepted publication.
///
/// # Owned fields
/// `relay: RelayUrl`, `event: SignedEvent`.
///
/// # Absent by construction
/// `ConnectionId`, `ReqId`, wire send phase, retry count.
/// Delivery outcome is tracked in Publications' own `committed` map, populated
/// by [`Publications::commit_outcomes`] — not written by Relays directly.
#[derive(Clone, Debug)]
pub struct SendDemand {
    pub relay: RelayUrl,
    /// The immutable signed event. `event.id` never changes.
    pub event: SignedEvent,
}

/// Semantic send-demand owner.
///
/// Tracks accepted events, relay destinations, and durably committed outcomes.
///
/// # Two-phase outcome commitment
///
/// Relays publishes its settled wire outcomes through [`Relays::settled_outcomes`]
/// — its own public state, with no reference into Publications. World reads that
/// signal after each `run_loop` call and passes the result to
/// [`commit_outcomes`][Self::commit_outcomes]. Publications decides when to commit;
/// Relays only signals what it has settled on the wire.
///
/// This creates a meaningful boundary:
/// - **Pre-commit**: outcome has been settled on the wire (Relays' domain) but
///   Publications has not yet committed. Reset at this point causes a valid resend —
///   the obligation is not durably acknowledged.
/// - **Post-commit**: Publications has committed. Reset cannot restore the obligation.
pub struct Publications {
    next_id: u64,
    entries: HashMap<PublicationId, SendDemand>,
    /// Durably committed terminal outcomes. Written only by [`commit_outcomes`].
    /// Relays holds no reference to this map.
    ///
    /// [`commit_outcomes`]: Publications::commit_outcomes
    committed: HashMap<PublicationId, DeliveryOutcome>,
}

impl Default for Publications {
    fn default() -> Self {
        Self::new()
    }
}

impl Publications {
    pub fn new() -> Self {
        Self {
            next_id: 0,
            entries: HashMap::new(),
            committed: HashMap::new(),
        }
    }

    /// Accept an already-signed event for delivery to `relay`.
    pub fn accept(&mut self, relay: RelayUrl, event: SignedEvent) -> PublicationId {
        let id = PublicationId(self.next_id);
        self.next_id += 1;
        self.entries.insert(id, SendDemand { relay, event });
        id
    }

    /// Durably commit terminal outcomes observed from Relays' settled state.
    ///
    /// Called by World after each `run_loop` call, passing the result of
    /// [`Relays::settled_outcomes`]. Publications owns this decision — Relays
    /// only signals; it does not write here directly.
    ///
    /// **First write wins**: idempotent. Calling with the same outcome multiple
    /// times (e.g., across consecutive wakes) is safe and produces no change.
    ///
    /// **Reset-safety**: once an outcome is committed here, dropping and
    /// recreating Relays cannot remove it. The committed map outlives any Relays
    /// instance; [`send_demand`][Self::send_demand] will permanently exclude the id.
    pub fn commit_outcomes(&mut self, outcomes: Vec<(PublicationId, DeliveryOutcome)>) {
        for (id, outcome) in outcomes {
            self.committed.entry(id).or_insert(outcome);
        }
    }

    /// Iterate unfinished send demands (not yet durably committed).
    ///
    /// An entry is unfinished when [`commit_outcomes`] has not yet recorded a
    /// terminal for it. Publications checks its own committed map live on every
    /// call — no Relays reference required.
    ///
    /// [`commit_outcomes`]: Publications::commit_outcomes
    pub fn send_demand(&self) -> impl Iterator<Item = (PublicationId, &SendDemand)> {
        self.entries
            .iter()
            .filter(|&(id, _)| !self.committed.contains_key(id))
            .map(|(id, s)| (*id, s))
    }

    /// Collect ids of publications not yet durably committed.
    pub fn waiting_pub_ids(&self) -> impl Iterator<Item = PublicationId> + '_ {
        self.entries
            .iter()
            .filter(|&(id, _)| !self.committed.contains_key(id))
            .map(|(id, _)| *id)
    }

    /// Current outcome for a publication.
    ///
    /// Returns the committed terminal if one has been recorded; otherwise
    /// `Waiting` (entry exists, no commit) or `None` (unknown id).
    pub fn outcome(&self, id: PublicationId) -> Option<DeliveryOutcome> {
        self.committed
            .get(&id)
            .cloned()
            .or_else(|| self.entries.contains_key(&id).then_some(DeliveryOutcome::Waiting))
    }
}
