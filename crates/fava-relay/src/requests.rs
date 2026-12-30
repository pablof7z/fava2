//! A relay's REQ state: the relay subscriptions that are open or waiting to be written, the `Req`s
//! that reference them, and the indexed plan that decides what a new or changed `Req` needs written
//! (relays A6 to A9).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fava_live::Value;
use fava_primitives::{FilterSnapshot, PublicKey};
use tokio::time::Instant;

use crate::candidates::{AbsorbMatch, FilterCandidates, SearchStats};
use crate::cover::{Cover, CoverageMatch, CoverageQuery, absorb, covers, subtract, subtract_field, union_field};
use crate::parked::{ActiveAccountSummary, ParkedIndex};
use crate::relay::{RelaySubscription, ReqOptions, ReqProgress, ReqState};

/// How long new relay subscriptions wait for others to join them before they are written, unless
/// [`RelayBuilder::req_debounce`](crate::RelayBuilder::req_debounce) sets another (A6, A62).
pub const DEFAULT_REQ_DEBOUNCE: Duration = Duration::from_millis(5);

/// The subscription id written in a `REQ` message for the relay subscription numbered `number`.
pub(crate) fn wire_id(number: u64) -> String {
    format!("fava-{number}")
}

/// The number of a subscription id this relay minted, or `None` for any other text.
pub(crate) fn parse_id(id: &str) -> Option<u64> {
    id.strip_prefix("fava-")?.parse().ok()
}

/// A `Req`'s filters joined into the one filter that asks for the same events, or `None` when
/// they do not join: a fold writes one filter (A57), as grouping does (A7).
fn one_filter(filters: &[FilterSnapshot]) -> Option<FilterSnapshot> {
    let (first, rest) = filters.split_first()?;
    let mut one = first.clone();
    rest.iter()
        .all(|filter| absorb(&mut one, filter))
        .then_some(one)
}

/// Whether `open` serve all of `filter`, taking away what each covers in turn, as `plan` does.
fn covered(filter: &FilterSnapshot, open: &[&FilterSnapshot]) -> bool {
    let mut rest = filter.clone();
    for open in open {
        match covers(open, &rest) {
            Cover::All => return true,
            Cover::Values(shared) => {
                if subtract(&mut rest, &shared) {
                    return true;
                }
            }
            Cover::Nothing => {}
        }
    }
    false
}

/// Public fields of one `RelaySubscription` row, captured on first touch for changed-row snapshot
/// detection.
#[derive(Clone, PartialEq, Eq)]
struct PublicRow {
    filters: Vec<FilterSnapshot>,
    holders: usize,
    progress: ReqProgress,
}

impl PublicRow {
    fn from_request(req: &Request) -> Self {
        Self {
            filters: req.filters.clone(),
            holders: req.holders.len(),
            progress: req.progress.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CloseObligation {
    stamp: u64,
    admit_at: Instant,
}

/// One relay subscription: `fava-<n>`, one `REQ` message.
pub(crate) struct Request {
    /// The logical filters: what grouping compares, what a reconnect writes and what
    /// [`crate::Relay::subscriptions`] publishes. Never carries a fold's `limit` (A59).
    pub(crate) filters: Vec<FilterSnapshot>,
    /// The connection on which a transport REQ write was started (exposed on wire); 0 while not
    /// exposed on the current connection.
    pub(crate) exposed_on: u64,
    /// The connection on which a transport REQ write completed; 0 while not yet completed on the
    /// current connection.
    pub(crate) completed_on: u64,
    /// The connection on which inbound `EVENT`/`EOSE`/`CLOSED` replies are valid; cleared on AUTH
    /// replay while `exposed_on` stays set.
    pub(crate) reply_connection: u64,
    /// Monotonic write generation on this subscription; advances on `begin_req`, reconnect, and
    /// post-AUTH rewrites so stale `EOSE`/`CLOSED` closures cannot corrupt a newer write.
    pub(crate) write_epoch: u64,
    /// Selected for first write (or opened by a fold): filters are frozen, absorption keys are
    /// removed, and reconnect replays it immediately without first-write debounce (A7).
    pub(crate) written: bool,
    pub(crate) in_flight_req: bool,
    pub(crate) in_flight_close: bool,
    /// While this is a fold's new subscription (A57): the subscriptions it is to replace.
    pub(crate) replaces: BTreeSet<u64>,
    /// While this is a fold's new subscription: the one demand the fold acts for (A61).
    pub(crate) fold_for: Option<u64>,
    /// Opened for a demand that is not groupable: nothing joins or covers with it (A47).
    pub(crate) exclusive: bool,
    /// The relay's answer on the current connection.
    pub(crate) progress: ReqProgress,
    /// When the relay answered `CLOSED auth-required:` while this socket can still authenticate,
    /// holds the relay's refusal text until auth settles.
    pub(crate) waiting_auth: Option<String>,
    /// The refcount: the demands that reference it (A9).
    pub(crate) holders: BTreeSet<u64>,
    /// Named-account counts across `holders` for O(1) `subscription_account`.
    account_counts: BTreeMap<PublicKey, usize>,
    /// Owed CLOSE obligation on the current connection, if any.
    close_obligation: Option<CloseObligation>,
    /// Count of unsatisfied replacement handoffs blocking this subscription's CLOSE.
    blocking_handoffs: usize,
    indexed_coverage: bool,
    indexed_absorb: bool,
}

/// One `Req`: what it asked for, where its progress is published, who it tells, and its derived
/// membership and progress counts.
pub(crate) struct Demand {
    pub(crate) filters: Vec<FilterSnapshot>,
    pub(crate) progress: Value<ReqProgress>,
    pub(crate) hooks: Arc<ReqOptions>,
    /// The connection on which a join that already had its `EOSE` is still to be told (A46).
    pub(crate) late: Option<u64>,
    /// Ordered set of wire subscription IDs this demand currently holds.
    pub(crate) subs: BTreeSet<u64>,
    held_count: usize,
    pending_count: usize,
    no_eose_count: usize,
    /// Closed subscription IDs held by this demand, ordered by numeric ID.
    closed_subs: BTreeSet<u64>,
}

/// What a demand joined that already had its `EOSE`, to be told through `settled`: the connection
/// every subscription it holds had its `EOSE` on.
pub(crate) type Late = u64;

/// Ticket for a queued REQ write in a finite writer pass.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReqTicket {
    pub(crate) id: u64,
}

/// Claimed REQ frame handed to transport outside the `Requests` lock.
pub(crate) struct StartedReq {
    pub(crate) id: u64,
    pub(crate) connection: u64,
    pub(crate) write_epoch: u64,
    pub(crate) filters: Vec<FilterSnapshot>,
}

/// Claimed CLOSE frame handed to transport outside the `Requests` lock.
pub(crate) struct StartedClose {
    pub(crate) id: u64,
    pub(crate) connection: u64,
}

/// Finite writer pass selected from `Requests` at one selection time and obligation cutoff.
pub(crate) struct RequestPass {
    pub(crate) selection_time: Instant,
    pub(crate) cutoff_stamp: u64,
    pub(crate) req_tickets: Vec<ReqTicket>,
    pub(crate) close_tickets: BTreeSet<u64>,
}

/// Message and holder hooks collected when waiting-auth subscriptions close.
pub(crate) type ClosedWaiters = Vec<(String, Vec<Arc<ReqOptions>>)>;

pub(crate) struct Requests {
    /// By number, so that the oldest comes first.
    pub(crate) subscriptions: BTreeMap<u64, Request>,
    pub(crate) demands: BTreeMap<u64, Demand>,
    candidates: FilterCandidates,
    /// How long `first_write_deadline` lies after the first relay subscription starts waiting.
    debounce: Duration,
    /// Active connection number (0 while disconnected).
    current_connection: u64,
    /// Never-selected ordinary subscriptions accumulating for the next first-write batch.
    first_write_batch: BTreeSet<u64>,
    /// Absolute deadline of the current accumulating first-write batch (A6).
    first_write_deadline: Option<Instant>,
    /// Frozen/fold/replay REQs ready to write on `current_connection`.
    ready_reqs: BTreeSet<u64>,
    /// Dependency-free due CLOSEs ready to write on `current_connection`.
    ready_closes: BTreeSet<u64>,
    /// Dependency-free future CLOSEs indexed by `(admit_at, stamp, sub_id)`.
    timed_closes: BTreeSet<(Instant, u64, u64)>,
    /// Unsatisfied replacement handoffs: `(old_sub, demand) -> unwritten target subs`.
    handoffs: BTreeMap<(u64, u64), BTreeSet<u64>>,
    handoffs_by_demand: BTreeMap<u64, BTreeSet<u64>>,
    handoffs_by_target: BTreeMap<u64, BTreeSet<(u64, u64)>>,
    /// Reverse fold links: source sub -> fold target subs replacing it.
    fold_targets_by_source: BTreeMap<u64, BTreeSet<u64>>,
    /// Reverse fold links: initiating demand -> fold target subs acting for it.
    fold_targets_by_demand: BTreeMap<u64, BTreeSet<u64>>,
    /// Subscriptions a fold's new REQ was refused for (`CLOSED`).
    refused: BTreeSet<u64>,
    /// Demands whose fold eligibility or inputs changed since the preceding fold pass.
    dirty_fold_demands: BTreeSet<u64>,
    /// O(1) liveness counters.
    held_subs_count: usize,
    nonclosed_held_subs_count: usize,
    owed_closes_count: usize,
    /// Active named-account counts across demands (for O(1) proactive AUTH unanimity).
    active_account_counts: BTreeMap<PublicKey, usize>,
    /// Shared parked-entry index for `waiting_auth` subscriptions.
    parked: ParkedIndex<u64>,
    /// Snapshot before-images captured on first public touch since the preceding publication.
    dirty_snapshot: BTreeMap<u64, Option<PublicRow>>,
    next: u64,
    next_obligation_stamp: u64,
    #[cfg(test)]
    pub(crate) last_search_stats: SearchStats,
    #[cfg(test)]
    pub(crate) canonical_reads: usize,
}

impl Requests {
    pub(crate) fn new(debounce: Duration) -> Self {
        Self {
            subscriptions: BTreeMap::new(),
            demands: BTreeMap::new(),
            candidates: FilterCandidates::new(),
            debounce,
            current_connection: 0,
            first_write_batch: BTreeSet::new(),
            first_write_deadline: None,
            ready_reqs: BTreeSet::new(),
            ready_closes: BTreeSet::new(),
            timed_closes: BTreeSet::new(),
            handoffs: BTreeMap::new(),
            handoffs_by_demand: BTreeMap::new(),
            handoffs_by_target: BTreeMap::new(),
            fold_targets_by_source: BTreeMap::new(),
            fold_targets_by_demand: BTreeMap::new(),
            refused: BTreeSet::new(),
            dirty_fold_demands: BTreeSet::new(),
            held_subs_count: 0,
            nonclosed_held_subs_count: 0,
            owed_closes_count: 0,
            active_account_counts: BTreeMap::new(),
            parked: ParkedIndex::new(),
            dirty_snapshot: BTreeMap::new(),
            next: 1,
            next_obligation_stamp: 1,
            #[cfg(test)]
            last_search_stats: SearchStats::default(),
            #[cfg(test)]
            canonical_reads: 0,
        }
    }

    /// O(1) count of subscriptions with at least one holder.
    pub(crate) fn held_subs_count(&self) -> usize {
        self.held_subs_count
    }

    /// O(1) count of non-closed subscriptions with at least one holder (used for dial/retry).
    pub(crate) fn nonclosed_held_subs_count(&self) -> usize {
        self.nonclosed_held_subs_count
    }

    /// O(1) count of subscriptions owing a CLOSE on the current connection (blocked, timed, or ready).
    pub(crate) fn owed_closes_count(&self) -> usize {
        self.owed_closes_count
    }

    /// Earliest timer deadline to wake the relay loop (first-write batch or future CLOSE).
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let close_at = self.timed_closes.first().map(|(at, _, _)| *at);
        match (self.first_write_deadline, close_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        }
    }

    /// Whether there is immediate ready work (REQs or CLOSEs) that should wake without waiting.
    pub(crate) fn has_ready_work(&self) -> bool {
        !self.ready_reqs.is_empty() || !self.ready_closes.is_empty()
    }

    /// O(1) summary of active named accounts across all demands.
    pub(crate) fn active_account_summary(&self) -> ActiveAccountSummary {
        ActiveAccountSummary::from_counts(&self.active_account_counts)
    }

    /// O(1) first eligible named parked subscription account.
    pub(crate) fn first_eligible_parked_named(&self) -> Option<PublicKey> {
        self.parked.first_eligible_named()
    }

    /// O(1) whether an eligible anonymous/mixed parked subscription exists.
    pub(crate) fn has_eligible_parked_anonymous(&self) -> bool {
        self.parked.has_eligible_anonymous()
    }

    /// Removes the declined account's head from the parked index.
    pub(crate) fn on_auth_declined(&mut self, account: Option<PublicKey>) {
        self.parked.on_decline(account);
    }

    /// Captures the before-image of `id` on first public touch since the last snapshot publish.
    fn note_snapshot_touch(&mut self, id: u64) {
        self.dirty_snapshot.entry(id).or_insert_with(|| {
            self.subscriptions
                .get(&id)
                .map(PublicRow::from_request)
        });
    }

    /// Materializes a new `Arc<[RelaySubscription]>` ONLY if at least one touched row actually
    /// differs from its before-image. Returns `None` with zero allocations on no-ops.
    pub(crate) fn take_snapshot_if_changed(&mut self) -> Option<Arc<[RelaySubscription]>> {
        if self.dirty_snapshot.is_empty() {
            return None;
        }
        let dirty = std::mem::take(&mut self.dirty_snapshot);
        let changed = dirty.into_iter().any(|(id, before)| {
            let after = self.subscriptions.get(&id).map(PublicRow::from_request);
            before != after
        });
        if !changed {
            return None;
        }
        let subscriptions: Arc<[RelaySubscription]> = self
            .subscriptions
            .iter()
            .map(|(id, request)| RelaySubscription {
                id: wire_id(*id),
                filters: request.filters.clone(),
                holders: request.holders.len(),
                progress: request.progress.clone(),
            })
            .collect();
        Some(subscriptions)
    }

    /// Derives `demand`'s progress in O(1) from its incremental counters (A55).
    fn progress_of(&self, demand_id: u64) -> ReqProgress {
        let Some(demand) = self.demands.get(&demand_id) else {
            return ReqProgress::default();
        };
        if let Some(&first_closed) = demand.closed_subs.first()
            && let Some(sub) = self.subscriptions.get(&first_closed)
            && let ReqState::Closed(message) = &sub.progress.state
        {
            return ReqProgress {
                state: ReqState::Closed(message.clone()),
                eose: false,
            };
        }
        if demand.held_count == 0 || demand.pending_count > 0 {
            ReqProgress {
                state: ReqState::Pending,
                eose: demand.held_count > 0 && demand.no_eose_count == 0,
            }
        } else {
            ReqProgress {
                state: ReqState::Active,
                eose: demand.no_eose_count == 0,
            }
        }
    }

    /// Publishes the demand's progress when it changed. Returns whether `eose` turned true.
    fn refresh(&self, demand: u64) -> bool {
        let Some(held) = self.demands.get(&demand) else {
            return false;
        };
        let now = self.progress_of(demand);
        let before = held.progress.snapshot();
        if *before == now {
            return false;
        }
        let turned = now.eose && !before.eose;
        let _ = held.progress.set(now);
        turned
    }

    /// Synchronizes `id`'s coverage index membership with its current eligibility.
    fn sync_coverage_index(&mut self, id: u64) {
        let Some(sub) = self.subscriptions.get(&id) else {
            return;
        };
        let should = !sub.exclusive
            && !sub.holders.is_empty()
            && !matches!(sub.progress.state, ReqState::Closed(_));
        if should == sub.indexed_coverage {
            return;
        }
        let filters = sub.filters.clone();
        if should {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.insert_coverage((id, pos), filter);
            }
        } else {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.remove_coverage((id, pos), filter);
            }
        }
        self.subscriptions.get_mut(&id).expect("sub").indexed_coverage = should;
    }

    /// Synchronizes `id`'s absorption index membership with its current eligibility.
    fn sync_absorb_index(&mut self, id: u64) {
        let Some(sub) = self.subscriptions.get(&id) else {
            return;
        };
        let should = !sub.exclusive && !sub.written && sub.replaces.is_empty();
        if should == sub.indexed_absorb {
            return;
        }
        let filters = sub.filters.clone();
        if should {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.insert_absorb((id, pos), filter);
            }
        } else {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.remove_absorb((id, pos), filter);
            }
        }
        self.subscriptions.get_mut(&id).expect("sub").indexed_absorb = should;
    }

    /// Updates `demand`'s progress counters for adding/removing one edge with `progress`.
    fn apply_edge_contribution(demand: &mut Demand, sub_id: u64, progress: &ReqProgress, add: bool) {
        if add {
            demand.held_count += 1;
            match &progress.state {
                ReqState::Closed(_) => {
                    demand.closed_subs.insert(sub_id);
                }
                ReqState::Pending => {
                    demand.pending_count += 1;
                }
                ReqState::Active => {}
            }
            if !progress.eose {
                demand.no_eose_count += 1;
            }
        } else {
            demand.held_count -= 1;
            match &progress.state {
                ReqState::Closed(_) => {
                    demand.closed_subs.remove(&sub_id);
                }
                ReqState::Pending => {
                    demand.pending_count -= 1;
                }
                ReqState::Active => {}
            }
            if !progress.eose {
                demand.no_eose_count -= 1;
            }
        }
    }

    /// Single membership attach operation: inserts `(sub_id, demand_id)` into both ordered paths
    /// and updates progress counters, account counts, liveness counts, coverage index, fold dirty
    /// set, and parked-AUTH bucket.
    fn attach_edge(
        &mut self,
        sub_id: u64,
        demand_id: u64,
        account_eligible: &impl Fn(Option<PublicKey>) -> bool,
    ) {
        let Some(demand_account) = self.demands.get(&demand_id).map(|d| d.hooks.account) else {
            return;
        };
        if self
            .subscriptions
            .get(&sub_id)
            .is_none_or(|s| s.holders.contains(&demand_id))
        {
            return;
        }
        self.note_snapshot_touch(sub_id);

        let (was_empty, old_sole, progress, is_closed, is_parked) = {
            let sub = self.subscriptions.get_mut(&sub_id).expect("sub");
            let was_empty = sub.holders.is_empty();
            let old_sole = (sub.holders.len() == 1)
                .then(|| *sub.holders.iter().next().expect("len 1"));
            sub.holders.insert(demand_id);
            if let Some(pk) = demand_account {
                *sub.account_counts.entry(pk).or_insert(0) += 1;
            }
            (
                was_empty,
                old_sole,
                sub.progress.clone(),
                matches!(sub.progress.state, ReqState::Closed(_)),
                sub.waiting_auth.is_some(),
            )
        };

        if let Some(demand) = self.demands.get_mut(&demand_id) {
            demand.subs.insert(sub_id);
            Self::apply_edge_contribution(demand, sub_id, &progress, true);
        }

        if was_empty {
            self.held_subs_count += 1;
            if !is_closed {
                self.nonclosed_held_subs_count += 1;
            }
        }

        self.sync_coverage_index(sub_id);

        // Seed fold dirty set: changed demand, old sole holder, and new sole holder.
        self.dirty_fold_demands.insert(demand_id);
        if let Some(old) = old_sole {
            self.dirty_fold_demands.insert(old);
        }

        if is_parked {
            let acct = self.subscription_account(sub_id);
            self.parked
                .upsert(sub_id, acct, true, account_eligible(acct));
        }
    }

    /// Single membership detach operation: removes `(sub_id, demand_id)` from both ordered paths
    /// and updates progress counters, account counts, liveness counts, coverage index, fold dirty
    /// set, CLOSE obligation, and parked-AUTH bucket.
    fn detach_edge(
        &mut self,
        sub_id: u64,
        demand_id: u64,
        demand_account: Option<PublicKey>,
        account_eligible: &impl Fn(Option<PublicKey>) -> bool,
    ) {
        if self
            .subscriptions
            .get(&sub_id)
            .is_none_or(|s| !s.holders.contains(&demand_id))
        {
            return;
        }
        self.note_snapshot_touch(sub_id);

        let (now_empty, new_sole, progress, is_closed, is_parked, became_owes_close) = {
            let sub = self.subscriptions.get_mut(&sub_id).expect("sub");
            sub.holders.remove(&demand_id);
            if let Some(pk) = demand_account {
                decrement_count(&mut sub.account_counts, pk);
            }
            let now_empty = sub.holders.is_empty();
            let new_sole = (sub.holders.len() == 1)
                .then(|| *sub.holders.iter().next().expect("len 1"));
            let became_owes_close = now_empty
                && sub.replaces.is_empty()
                && sub.exposed_on == self.current_connection
                && self.current_connection != 0
                && sub.close_obligation.is_none();
            (
                now_empty,
                new_sole,
                sub.progress.clone(),
                matches!(sub.progress.state, ReqState::Closed(_)),
                sub.waiting_auth.is_some(),
                became_owes_close,
            )
        };

        if let Some(demand) = self.demands.get_mut(&demand_id) {
            demand.subs.remove(&sub_id);
            Self::apply_edge_contribution(demand, sub_id, &progress, false);
        }

        if now_empty {
            self.held_subs_count -= 1;
            if !is_closed {
                self.nonclosed_held_subs_count -= 1;
            }
            self.ready_reqs.remove(&sub_id);
        }

        self.sync_coverage_index(sub_id);

        // Seed fold dirty set: changed demand (if still present) and new sole holder.
        if self.demands.contains_key(&demand_id) {
            self.dirty_fold_demands.insert(demand_id);
        }
        if let Some(sole) = new_sole {
            self.dirty_fold_demands.insert(sole);
        }

        if is_parked {
            if now_empty {
                self.parked.remove(sub_id);
            } else {
                let acct = self.subscription_account(sub_id);
                self.parked
                    .upsert(sub_id, acct, true, account_eligible(acct));
            }
        }

        if became_owes_close {
            self.mark_owes_close(sub_id);
        }
    }

    /// Transitions `sub_id` into owing a CLOSE on `current_connection`, capturing the current
    /// first-write batch deadline (or `Instant::now()` if none).
    fn mark_owes_close(&mut self, sub_id: u64) {
        let admit_at = self.first_write_deadline.unwrap_or_else(Instant::now);
        let stamp = self.next_obligation_stamp;
        self.next_obligation_stamp += 1;

        let Some(sub) = self.subscriptions.get_mut(&sub_id) else {
            return;
        };
        if sub.close_obligation.is_some() {
            return;
        }
        sub.close_obligation = Some(CloseObligation { stamp, admit_at });
        let blocked = sub.blocking_handoffs > 0;
        self.owed_closes_count += 1;
        self.ready_reqs.remove(&sub_id);
        if !blocked {
            if admit_at <= Instant::now() {
                self.ready_closes.insert(sub_id);
            } else {
                self.timed_closes.insert((admit_at, stamp, sub_id));
            }
        }
    }

    /// Records or replaces handoff `(old_sub, demand_id) -> targets`.
    fn set_handoff(&mut self, old_sub: u64, demand_id: u64, targets: BTreeSet<u64>) {
        // First remove any previous target links for this (old_sub, demand_id).
        let existed = self.remove_handoff_links_only(old_sub, demand_id);
        if targets.is_empty() {
            if existed {
                self.decrement_blocking_handoff(old_sub, None);
            }
            return;
        }
        for &target in &targets {
            self.handoffs_by_target
                .entry(target)
                .or_default()
                .insert((old_sub, demand_id));
        }
        self.handoffs.insert((old_sub, demand_id), targets);
        self.handoffs_by_demand
            .entry(demand_id)
            .or_default()
            .insert(old_sub);
        if !existed
            && let Some(sub) = self.subscriptions.get_mut(&old_sub)
        {
            sub.blocking_handoffs += 1;
            // If `old_sub` already owed a CLOSE (unlikely since demand held it, but safe), pull
            // it out of dependency-free queues while blocked.
            if let Some(ob) = sub.close_obligation {
                self.ready_closes.remove(&old_sub);
                self.timed_closes.remove(&(ob.admit_at, ob.stamp, old_sub));
            }
        }
    }

    fn remove_handoff_links_only(&mut self, old_sub: u64, demand_id: u64) -> bool {
        let Some(old_targets) = self.handoffs.remove(&(old_sub, demand_id)) else {
            return false;
        };
        for target in old_targets {
            if let Some(set) = self.handoffs_by_target.get_mut(&target) {
                set.remove(&(old_sub, demand_id));
                if set.is_empty() {
                    self.handoffs_by_target.remove(&target);
                }
            }
        }
        if let Some(set) = self.handoffs_by_demand.get_mut(&demand_id) {
            set.remove(&old_sub);
            if set.is_empty() {
                self.handoffs_by_demand.remove(&demand_id);
            }
        }
        true
    }

    fn decrement_blocking_handoff(&mut self, old_sub: u64, pass: Option<&mut RequestPass>) {
        let Some(sub) = self.subscriptions.get_mut(&old_sub) else {
            return;
        };
        if sub.blocking_handoffs == 0 {
            return;
        }
        sub.blocking_handoffs -= 1;
        if sub.blocking_handoffs == 0
            && let Some(ob) = sub.close_obligation
        {
            if let Some(pass) = pass
                && ob.stamp <= pass.cutoff_stamp
                && ob.admit_at <= pass.selection_time
            {
                pass.close_tickets.insert(old_sub);
                return;
            }
            if ob.admit_at <= Instant::now() {
                self.ready_closes.insert(old_sub);
            } else {
                self.timed_closes.insert((ob.admit_at, ob.stamp, old_sub));
            }
        }
    }

    /// Completes all handoff dependencies waiting on `target_sub`.
    fn complete_handoff_target(&mut self, target_sub: u64, mut pass: Option<&mut RequestPass>) {
        let Some(waiters) = self.handoffs_by_target.remove(&target_sub) else {
            return;
        };
        for (old_sub, demand_id) in waiters {
            let empty = if let Some(targets) = self.handoffs.get_mut(&(old_sub, demand_id)) {
                targets.remove(&target_sub);
                targets.is_empty()
            } else {
                false
            };
            if empty {
                self.handoffs.remove(&(old_sub, demand_id));
                if let Some(set) = self.handoffs_by_demand.get_mut(&demand_id) {
                    set.remove(&old_sub);
                    if set.is_empty() {
                        self.handoffs_by_demand.remove(&demand_id);
                    }
                }
                self.decrement_blocking_handoff(old_sub, pass.as_deref_mut());
            }
        }
    }

    /// Ends all handoffs belonging to `demand_id` (called on `release`).
    fn clear_demand_handoffs(&mut self, demand_id: u64) {
        let Some(old_subs) = self.handoffs_by_demand.remove(&demand_id) else {
            return;
        };
        for old_sub in old_subs {
            if self.remove_handoff_links_only(old_sub, demand_id) {
                self.decrement_blocking_handoff(old_sub, None);
            }
        }
    }

    /// Records the relay's answer for one relay subscription and publishes the progress of every
    /// demand that references it. Returns the demands whose `eose` turned true.
    pub(crate) fn set_wire_progress(&mut self, id: u64, progress: ReqProgress) -> Vec<u64> {
        let (old_progress, has_holders, holders) = {
            let Some(sub) = self.subscriptions.get(&id) else {
                return Vec::new();
            };
            if sub.progress == progress {
                return Vec::new();
            }
            (
                sub.progress.clone(),
                !sub.holders.is_empty(),
                sub.holders.iter().copied().collect::<Vec<_>>(),
            )
        };
        self.note_snapshot_touch(id);

        let old_closed = matches!(old_progress.state, ReqState::Closed(_));
        let new_closed = matches!(progress.state, ReqState::Closed(_));

        if has_holders && old_closed != new_closed {
            if new_closed {
                self.nonclosed_held_subs_count -= 1;
            } else {
                self.nonclosed_held_subs_count += 1;
            }
        }

        self.subscriptions.get_mut(&id).expect("sub").progress = progress.clone();
        self.sync_coverage_index(id);

        if new_closed {
            self.ready_reqs.remove(&id);
            self.complete_handoff_target(id, None);
        }

        for &demand_id in &holders {
            if let Some(demand) = self.demands.get_mut(&demand_id) {
                Self::apply_edge_contribution(demand, id, &old_progress, false);
                Self::apply_edge_contribution(demand, id, &progress, true);
            }
        }

        holders
            .into_iter()
            .filter(|demand| self.refresh(*demand))
            .collect()
    }

    fn open(&mut self, filters: Vec<FilterSnapshot>, exclusive: bool) -> u64 {
        let id = self.next;
        self.next += 1;
        self.note_snapshot_touch(id);
        self.subscriptions.insert(
            id,
            Request {
                filters,
                exposed_on: 0,
                completed_on: 0,
                reply_connection: 0,
                write_epoch: 0,
                written: false,
                in_flight_req: false,
                in_flight_close: false,
                replaces: BTreeSet::new(),
                fold_for: None,
                exclusive,
                progress: ReqProgress::default(),
                waiting_auth: None,
                holders: BTreeSet::new(),
                account_counts: BTreeMap::new(),
                close_obligation: None,
                blocking_handoffs: 0,
                indexed_coverage: false,
                indexed_absorb: false,
            },
        );
        self.sync_absorb_index(id);
        self.first_write_batch.insert(id);
        if self.first_write_deadline.is_none() {
            self.first_write_deadline = Some(Instant::now() + self.debounce);
        }
        id
    }

    /// Joins `rest` to a pending non-exclusive subscription via the absorption index (A7).
    fn absorb_pending(&mut self, rest: &FilterSnapshot) -> Option<u64> {
        let matched = self.candidates.find_absorb(rest)?;
        match matched {
            AbsorbMatch::Exact((sub_id, _pos)) => Some(sub_id),
            AbsorbMatch::Elide((sub_id, pos), field) => {
                self.note_snapshot_touch(sub_id);
                let (indexed_cov, indexed_abs) = {
                    let sub = &self.subscriptions[&sub_id];
                    (sub.indexed_coverage, sub.indexed_absorb)
                };
                if indexed_cov {
                    let old_filter = &self.subscriptions[&sub_id].filters[pos];
                    self.candidates.remove_coverage((sub_id, pos), old_filter);
                }
                if indexed_abs {
                    let old_filter = &self.subscriptions[&sub_id].filters[pos];
                    self.candidates.remove_absorb((sub_id, pos), old_filter);
                }
                let target = &mut self.subscriptions.get_mut(&sub_id).expect("sub").filters[pos];
                union_field(target, rest, field);
                let new_filter = self.subscriptions[&sub_id].filters[pos].clone();
                if indexed_cov {
                    self.candidates.insert_coverage((sub_id, pos), &new_filter);
                }
                if indexed_abs {
                    self.candidates.insert_absorb((sub_id, pos), &new_filter);
                }
                Some(sub_id)
            }
        }
    }

    /// The relay subscriptions a demand asking for `filters` references, with new ones opened or
    /// waiting ones widened for what nothing covers (A7, A8). Uses `FilterCandidates` instead of
    /// scanning all subscriptions.
    fn plan(&mut self, filters: &[FilterSnapshot], groupable: bool) -> BTreeSet<u64> {
        if !groupable || filters.is_empty() {
            let id = self.open(filters.to_vec(), !groupable);
            return BTreeSet::from([id]);
        }
        let mut holds = BTreeSet::new();
        let mut stats = SearchStats::new();
        for filter in filters {
            let query = CoverageQuery::from_filter(filter);
            match query {
                CoverageQuery::ExactLimited(_) => {
                    if let Some((id, _pos)) = self.candidates.find_full(&query, None, &mut stats) {
                        holds.insert(id);
                        continue;
                    }
                    let id = match self.absorb_pending(filter) {
                        Some(id) => id,
                        None => self.open(vec![filter.clone()], false),
                    };
                    holds.insert(id);
                }
                CoverageQuery::Unlimited { time, fields } => {
                    let reached = self.candidates.reach_anchors(time, &fields, &mut stats);
                    let full_query = CoverageQuery::Unlimited { time, fields };
                    if let Some((id, _pos)) =
                        self.candidates
                            .find_full(&full_query, Some(&reached), &mut stats)
                    {
                        holds.insert(id);
                        continue;
                    }

                    // Subtraction pass in strictly ascending (sub_id, pos) order.
                    let mut rest = filter.clone();
                    let mut cursor = None;
                    let mut fully_covered = false;
                    while let CoverageQuery::Unlimited {
                        fields: q_fields, ..
                    } = CoverageQuery::from_filter(&rest)
                    {
                        let Some(((sub_id, pos), kind)) = self.candidates.find_next_subtraction(
                            &q_fields,
                            &reached,
                            cursor,
                            &mut stats,
                        ) else {
                            break;
                        };
                        holds.insert(sub_id);
                        match kind {
                            CoverageMatch::Full => {
                                fully_covered = true;
                                break;
                            }
                            CoverageMatch::Partial(field) => {
                                #[cfg(test)]
                                {
                                    self.canonical_reads += 1;
                                }
                                let open_filter = &self.subscriptions[&sub_id].filters[pos];
                                if subtract_field(&mut rest, open_filter, field) {
                                    fully_covered = true;
                                    break;
                                }
                                cursor = Some((sub_id, pos));
                            }
                        }
                    }

                    if fully_covered {
                        continue;
                    }
                    let id = match self.absorb_pending(&rest) {
                        Some(id) => id,
                        None => self.open(vec![rest], false),
                    };
                    holds.insert(id);
                }
            }
        }
        #[cfg(test)]
        {
            self.last_search_stats = stats;
        }
        holds
    }

    /// Drops an unexposed holderless non-fold subscription and updates all derived indexes.
    fn drop_unexposed_subscription(&mut self, id: u64) {
        let (filters, indexed_cov, indexed_abs, had_obligation) = {
            let Some(sub) = self.subscriptions.get(&id) else {
                return;
            };
            if !sub.holders.is_empty() || !sub.replaces.is_empty() || sub.exposed_on != 0 {
                return;
            }
            (
                sub.filters.clone(),
                sub.indexed_coverage,
                sub.indexed_absorb,
                sub.close_obligation,
            )
        };
        self.note_snapshot_touch(id);

        if indexed_cov {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.remove_coverage((id, pos), filter);
            }
        }
        if indexed_abs {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.remove_absorb((id, pos), filter);
            }
        }
        if let Some(ob) = had_obligation {
            self.owed_closes_count -= 1;
            self.ready_closes.remove(&id);
            self.timed_closes.remove(&(ob.admit_at, ob.stamp, id));
        }
        self.ready_reqs.remove(&id);
        self.parked.remove(id);
        self.refused.remove(&id);
        if self.first_write_batch.remove(&id) && self.first_write_batch.is_empty() {
            self.first_write_deadline = None;
        }
        self.complete_handoff_target(id, None);
        self.subscriptions.remove(&id);
    }

    /// Incremental cleanup for affected subscriptions and demands, then one wave of dirty folds.
    fn tidy_dirty(
        &mut self,
        dirty_subs: &[u64],
        dirty_demands: &[u64],
        account_eligible: &impl Fn(Option<PublicKey>) -> bool,
    ) {
        let reaped = self.reap_folds_dirty(dirty_subs, dirty_demands);
        for &id in dirty_subs {
            self.drop_unexposed_subscription(id);
        }
        for id in reaped {
            self.drop_unexposed_subscription(id);
        }
        self.start_folds_dirty(account_eligible);
    }

    /// Reaps only fold targets referencing affected sources or initiated by affected demands.
    fn reap_folds_dirty(&mut self, dirty_subs: &[u64], dirty_demands: &[u64]) -> Vec<u64> {
        let mut candidates = BTreeSet::new();
        for &src in dirty_subs {
            if let Some(targets) = self.fold_targets_by_source.get(&src) {
                candidates.extend(targets.iter().copied());
            }
        }
        for &demand in dirty_demands {
            if let Some(targets) = self.fold_targets_by_demand.get(&demand) {
                candidates.extend(targets.iter().copied());
            }
        }
        let mut reaped = Vec::new();
        for target_id in candidates {
            let dead = self.subscriptions.get(&target_id).is_some_and(|sub| {
                !sub.replaces.is_empty()
                    && !sub.replaces.iter().any(|src| {
                        self.subscriptions.get(src).is_some_and(|source| {
                            sub.fold_for
                                .is_some_and(|demand| source.holders.contains(&demand))
                        })
                    })
            });
            if dead {
                self.clear_fold_target(target_id);
                reaped.push(target_id);
            }
        }
        reaped
    }

    /// Clears fold-target links on `target_id`, seeds sole holders of unblocked sources, and
    /// transitions `target_id` to owe CLOSE if already exposed on the current connection.
    fn clear_fold_target(&mut self, target_id: u64) -> (BTreeSet<u64>, Option<u64>) {
        let (sources, demand, owes_close_now) = {
            let Some(sub) = self.subscriptions.get_mut(&target_id) else {
                return (BTreeSet::new(), None);
            };
            let sources = std::mem::take(&mut sub.replaces);
            let demand = sub.fold_for.take();
            let owes = sub.holders.is_empty()
                && sub.exposed_on == self.current_connection
                && self.current_connection != 0
                && sub.close_obligation.is_none();
            (sources, demand, owes)
        };
        for &src in &sources {
            if let Some(set) = self.fold_targets_by_source.get_mut(&src) {
                set.remove(&target_id);
                if set.is_empty() {
                    self.fold_targets_by_source.remove(&src);
                }
            }
            // Seed current sole holder of every unblocked source, even if different from initiator.
            if let Some(src_sub) = self.subscriptions.get(&src)
                && src_sub.holders.len() == 1
            {
                let sole = *src_sub.holders.iter().next().expect("len 1");
                self.dirty_fold_demands.insert(sole);
            }
        }
        if let Some(d) = demand {
            if let Some(set) = self.fold_targets_by_demand.get_mut(&d) {
                set.remove(&target_id);
                if set.is_empty() {
                    self.fold_targets_by_demand.remove(&d);
                }
            }
            if self.demands.contains_key(&d) {
                self.dirty_fold_demands.insert(d);
            }
        }
        if owes_close_now {
            self.mark_owes_close(target_id);
        }
        (sources, demand)
    }

    /// Moves `demand` to the relay subscriptions that serve `filters`: plans them, references
    /// them, records replacement handoffs, and only then lets go of the ones it no longer needs.
    pub(crate) fn place(
        &mut self,
        demand: u64,
        progress: Value<ReqProgress>,
        hooks: Arc<ReqOptions>,
        filters: Vec<FilterSnapshot>,
        account_eligible: impl Fn(Option<PublicKey>) -> bool,
    ) -> Option<Late> {
        if self
            .demands
            .get(&demand)
            .is_some_and(|held| held.filters == filters)
        {
            return None;
        }

        let is_new_demand = !self.demands.contains_key(&demand);
        if is_new_demand {
            if let Some(pk) = hooks.account {
                *self.active_account_counts.entry(pk).or_insert(0) += 1;
            }
            self.demands.insert(
                demand,
                Demand {
                    filters: Vec::new(),
                    progress,
                    hooks: Arc::clone(&hooks),
                    late: None,
                    subs: BTreeSet::new(),
                    held_count: 0,
                    pending_count: 0,
                    no_eose_count: 0,
                    closed_subs: BTreeSet::new(),
                },
            );
        } else {
            let entry = self.demands.get_mut(&demand).expect("existing demand");
            entry.progress = progress;
            entry.hooks = Arc::clone(&hooks);
        }

        let before = self.demands[&demand].subs.clone();
        let demand_account = hooks.account;
        let holds = self.plan(&filters, hooks.groupable);
        self.demands.get_mut(&demand).expect("demand").filters = filters;
        self.dirty_fold_demands.insert(demand);

        // Record / retarget handoffs BEFORE detaching old edges and BEFORE cancelling unused
        // first-write entries.
        if self.current_connection != 0 {
            let unwritten_targets: BTreeSet<u64> = holds
                .iter()
                .copied()
                .filter(|id| {
                    self.subscriptions
                        .get(id)
                        .is_some_and(|s| s.completed_on != self.current_connection)
                })
                .collect();

            // Retarget any existing handoffs for `demand` whose targets were dropped.
            if let Some(existing_olds) = self.handoffs_by_demand.get(&demand).cloned() {
                for old_sub in existing_olds {
                    let dropped_any_target = self
                        .handoffs
                        .get(&(old_sub, demand))
                        .is_some_and(|targets| targets.iter().any(|t| !holds.contains(t)));
                    if dropped_any_target {
                        self.set_handoff(old_sub, demand, unwritten_targets.clone());
                    }
                }
            }

            // Record new handoffs from any exposed old subscription this demand is leaving.
            if !unwritten_targets.is_empty() {
                for &old_sub in before.difference(&holds) {
                    if self
                        .subscriptions
                        .get(&old_sub)
                        .is_some_and(|s| s.exposed_on == self.current_connection)
                    {
                        self.set_handoff(old_sub, demand, unwritten_targets.clone());
                    }
                }
            }
        }

        // Attach newly needed edges first, then detach dropped edges (so kept subs are never
        // closed and newly owed CLOSEs capture the active first-write batch deadline before
        // unused first-write entries are removed).
        let added: Vec<u64> = holds.difference(&before).copied().collect();
        let removed: Vec<u64> = before.difference(&holds).copied().collect();
        for id in added {
            self.attach_edge(id, demand, &account_eligible);
        }
        for &id in &removed {
            self.detach_edge(id, demand, demand_account, &account_eligible);
        }

        self.tidy_dirty(&removed, &[demand], &account_eligible);
        self.refresh(demand);

        let tell = hooks.on_eose.is_some();
        let eose = self.demands[&demand].progress.snapshot().eose;
        if !(tell && eose && holds != before) {
            return None;
        }
        let connection = holds
            .iter()
            .next()
            .map(|id| self.subscriptions[id].reply_connection)
            .filter(|&c| c != 0)?;
        self.demands.get_mut(&demand).expect("placed demand").late = Some(connection);
        Some(connection)
    }

    /// Walks only `demand`'s current edges to check one-shot late EOSE eligibility (A46, A60).
    pub(crate) fn take_late(&mut self, demand: u64, connection: u64) -> bool {
        let Some(held) = self.demands.get_mut(&demand) else {
            return false;
        };
        if held.late.take() != Some(connection) {
            return false;
        }
        let subs: Vec<u64> = held.subs.iter().copied().collect();
        subs.into_iter().all(|id| {
            self.subscriptions
                .get(&id)
                .is_some_and(|s| s.reply_connection == connection && s.progress.eose)
        })
    }

    /// Whether a fold's new subscription is to replace `id`, in O(log F).
    fn in_fold(&self, id: u64) -> bool {
        self.fold_targets_by_source
            .get(&id)
            .is_some_and(|targets| !targets.is_empty())
    }

    /// Whether `id` can take part in a fold (A57).
    fn foldable(&self, id: u64) -> bool {
        self.subscriptions.get(&id).is_some_and(|subscription| {
            !subscription.exclusive
                && subscription.holders.len() == 1
                && subscription.filters.len() == 1
                && subscription.progress.state == ReqState::Active
                && subscription.progress.eose
                && subscription.waiting_auth.is_none()
                && !self.in_fold(id)
        })
    }

    /// Applies the relay's answer to subscription `id` to the folds (A57).
    pub(crate) fn fold(
        &mut self,
        id: u64,
        closed: bool,
        account_eligible: impl Fn(Option<PublicKey>) -> bool,
    ) -> bool {
        let Some(is_fold_target) = self.subscriptions.get(&id).map(|s| !s.replaces.is_empty())
        else {
            return false;
        };
        if !is_fold_target {
            let holders: Vec<u64> = self.subscriptions[&id].holders.iter().copied().collect();
            if closed {
                // An ordinary CLOSED can remove a backfill gate; mark its holders now and let
                // the next fold trigger consume them. CLOSED alone starts no ordinary fold.
                self.dirty_fold_demands.extend(holders);
                return false;
            }
            // Ordinary EOSE: clear refused sources only among current holders' own edges.
            for &holder in &holders {
                if let Some(demand) = self.demands.get(&holder) {
                    for &sub_id in &demand.subs {
                        self.refused.remove(&sub_id);
                    }
                }
                self.dirty_fold_demands.insert(holder);
            }
            return self.start_folds_dirty(&account_eligible);
        }

        let (sources, demand) = self.clear_fold_target(id);
        if closed {
            self.refused.extend(sources);
        } else if let Some(demand) = demand {
            self.complete_fold(id, demand, sources, &account_eligible);
        }
        self.start_folds_dirty(&account_eligible);
        true
    }

    /// Completes a fold whose new subscription `id` received `EOSE` (A61).
    fn complete_fold(
        &mut self,
        id: u64,
        demand: u64,
        sources: BTreeSet<u64>,
        account_eligible: &impl Fn(Option<PublicKey>) -> bool,
    ) {
        let mut after = self.filters_held(demand, |held| !sources.contains(&held));
        if let Some(sub) = self.subscriptions.get(&id) {
            after.extend(&sub.filters);
        }
        if !self
            .demands
            .get(&demand)
            .is_some_and(|held| held.filters.iter().all(|filter| covered(filter, &after)))
        {
            return;
        }
        let demand_account = self.demands.get(&demand).and_then(|d| d.hooks.account);
        let mut moved = false;
        let to_detach: Vec<u64> = sources
            .into_iter()
            .filter(|source| {
                self.subscriptions.get(source).is_some_and(|s| {
                    s.holders.contains(&demand) && !matches!(s.progress.state, ReqState::Closed(_))
                })
            })
            .collect();
        if !to_detach.is_empty() {
            // Attach new fold target first (it already has EOSE so no close obligation is owed
            // on it once held; if `clear_fold_target` just marked it owing CLOSE, clear that!).
            if let Some(sub) = self.subscriptions.get_mut(&id)
                && let Some(ob) = sub.close_obligation.take()
            {
                self.owed_closes_count -= 1;
                self.ready_closes.remove(&id);
                self.timed_closes.remove(&(ob.admit_at, ob.stamp, id));
            }
            self.attach_edge(id, demand, account_eligible);
            for src in to_detach {
                self.detach_edge(src, demand, demand_account, account_eligible);
                moved = true;
            }
        }
        if moved {
            self.refresh(demand);
        }
    }

    /// Evaluates one ordered wave of `dirty_fold_demands` using only each demand's own edges.
    fn start_folds_dirty(
        &mut self,
        account_eligible: &impl Fn(Option<PublicKey>) -> bool,
    ) -> bool {
        if self.dirty_fold_demands.is_empty() {
            return false;
        }
        let wave = std::mem::take(&mut self.dirty_fold_demands);
        let mut started = false;
        for demand_id in wave {
            let Some(subs) = self
                .demands
                .get(&demand_id)
                .map(|d| d.subs.iter().copied().collect::<Vec<_>>())
            else {
                continue;
            };
            let mut members = Vec::new();
            let mut waiting = false;
            for sub_id in subs {
                let Some(sub) = self.subscriptions.get(&sub_id) else {
                    continue;
                };
                if sub.holders.len() != 1 {
                    continue;
                }
                if self.foldable(sub_id) {
                    if !self.refused.contains(&sub_id) {
                        members.push(sub_id);
                    }
                } else if !sub.exclusive
                    && !sub.progress.eose
                    && !matches!(sub.progress.state, ReqState::Closed(_))
                {
                    waiting = true;
                    break;
                }
            }
            if !waiting && members.len() >= 2 {
                started |= self.start_fold_for(demand_id, members, account_eligible);
            }
        }
        started
    }

    /// Replaces `members`, which only `demand` references, by one subscription for the whole
    /// filter `demand` asks for now (A57, A61).
    fn start_fold_for(
        &mut self,
        demand: u64,
        members: Vec<u64>,
        account_eligible: &impl Fn(Option<PublicKey>) -> bool,
    ) -> bool {
        let Some(asked) = self
            .demands
            .get(&demand)
            .and_then(|held| one_filter(&held.filters))
        else {
            return false;
        };
        let others = self.filters_held(demand, |id| !members.contains(&id));
        if covered(&asked, &others) {
            return false;
        }
        if let Some(survivor) = members
            .iter()
            .copied()
            .find(|member| self.subscriptions[member].filters[0] == asked)
        {
            let demand_account = self.demands.get(&demand).and_then(|d| d.hooks.account);
            for member in members.into_iter().filter(|member| *member != survivor) {
                self.detach_edge(member, demand, demand_account, account_eligible);
            }
            return true;
        }

        let new = self.next;
        self.next += 1;
        self.note_snapshot_touch(new);
        let replaces: BTreeSet<u64> = members.into_iter().collect();
        for &src in &replaces {
            self.fold_targets_by_source
                .entry(src)
                .or_default()
                .insert(new);
        }
        self.fold_targets_by_demand
            .entry(demand)
            .or_default()
            .insert(new);
        self.subscriptions.insert(
            new,
            Request {
                filters: vec![asked],
                exposed_on: 0,
                completed_on: 0,
                reply_connection: 0,
                write_epoch: 0,
                written: true,
                in_flight_req: false,
                in_flight_close: false,
                replaces,
                fold_for: Some(demand),
                exclusive: false,
                progress: ReqProgress::default(),
                waiting_auth: None,
                holders: BTreeSet::new(),
                account_counts: BTreeMap::new(),
                close_obligation: None,
                blocking_handoffs: 0,
                indexed_coverage: false,
                indexed_absorb: false,
            },
        );
        self.ready_reqs.insert(new);
        true
    }

    /// The filters of the unclosed subscriptions `demand` references whose ids `keep` accepts.
    /// Walks only `demand.subs`.
    fn filters_held(&self, demand: u64, keep: impl Fn(u64) -> bool) -> Vec<&FilterSnapshot> {
        let Some(entry) = self.demands.get(&demand) else {
            return Vec::new();
        };
        entry
            .subs
            .iter()
            .copied()
            .filter(|id| keep(*id))
            .filter_map(|id| self.subscriptions.get(&id))
            .filter(|sub| !matches!(sub.progress.state, ReqState::Closed(_)))
            .flat_map(|sub| &sub.filters)
            .collect()
    }

    /// The demand ended: detaches only its own edges, ends its handoffs, and tidies affected subs.
    pub(crate) fn release(
        &mut self,
        demand: u64,
        account_eligible: impl Fn(Option<PublicKey>) -> bool,
    ) {
        let Some(removed_demand) = self.demands.remove(&demand) else {
            return;
        };
        if let Some(pk) = removed_demand.hooks.account {
            decrement_count(&mut self.active_account_counts, pk);
        }
        self.dirty_fold_demands.remove(&demand);
        self.clear_demand_handoffs(demand);

        let subs: Vec<u64> = removed_demand.subs.into_iter().collect();
        let demand_account = removed_demand.hooks.account;
        for &sub_id in &subs {
            self.detach_edge(sub_id, demand, demand_account, &account_eligible);
        }
        self.tidy_dirty(&subs, &[demand], &account_eligible);
    }

    /// Prepares readiness when a new transport connection opens.
    pub(crate) fn on_connect(&mut self, connection: u64) {
        self.current_connection = connection;
        self.ready_reqs.clear();
        for (&id, sub) in &self.subscriptions {
            if (!sub.holders.is_empty() || !sub.replaces.is_empty())
                && sub.written
                && sub.reply_connection != connection
                && !sub.in_flight_req
                && sub.waiting_auth.is_none()
                && !matches!(sub.progress.state, ReqState::Closed(_))
            {
                self.ready_reqs.insert(id);
            }
        }
    }

    /// Selects one finite writer pass (REQ + CLOSE) at `now`.
    pub(crate) fn select_pass(&mut self, now: Instant, connection: u64) -> RequestPass {
        // 1. Promote due dependency-free CLOSE obligations.
        while let Some(&(at, stamp, id)) = self.timed_closes.first() {
            if at > now {
                break;
            }
            self.timed_closes.remove(&(at, stamp, id));
            self.ready_closes.insert(id);
        }

        // 2. Rotate ready CLOSEs into this pass before REQ phase.
        let close_tickets = std::mem::take(&mut self.ready_closes);

        // 3. If the first-write batch is due, freeze ALL entries in it and remove absorption keys.
        if self.first_write_deadline.is_some_and(|d| now >= d) {
            self.first_write_deadline = None;
            let batch = std::mem::take(&mut self.first_write_batch);
            for id in batch {
                if let Some(sub) = self.subscriptions.get_mut(&id) {
                    sub.written = true;
                    let eligible = (!sub.holders.is_empty() || !sub.replaces.is_empty())
                        && sub.reply_connection != connection
                        && !sub.in_flight_req
                        && sub.waiting_auth.is_none()
                        && !matches!(sub.progress.state, ReqState::Closed(_));
                    self.sync_absorb_index(id);
                    if eligible {
                        self.ready_reqs.insert(id);
                    }
                }
            }
        }

        // 4. Rotate ready REQs into this pass in numeric ID order.
        let ready = std::mem::take(&mut self.ready_reqs);
        let req_tickets = ready.into_iter().map(|id| ReqTicket { id }).collect();

        RequestPass {
            selection_time: now,
            cutoff_stamp: self.next_obligation_stamp.saturating_sub(1),
            req_tickets,
            close_tickets,
        }
    }

    /// Revalidates and claims one REQ ticket immediately before awaiting transport.
    pub(crate) fn begin_req(&mut self, ticket: ReqTicket, connection: u64) -> Option<StartedReq> {
        let sub = self.subscriptions.get_mut(&ticket.id)?;
        let folding = !sub.replaces.is_empty();
        if (sub.holders.is_empty() && !folding)
            || sub.reply_connection == connection
            || sub.in_flight_req
            || sub.waiting_auth.is_some()
            || matches!(sub.progress.state, ReqState::Closed(_))
        {
            return None;
        }
        sub.in_flight_req = true;
        sub.exposed_on = connection;
        sub.reply_connection = connection;
        sub.write_epoch = sub.write_epoch.wrapping_add(1);
        let filters = if folding {
            vec![sub.filters[0].clone().limit(1)]
        } else {
            sub.filters.clone()
        };
        Some(StartedReq {
            id: ticket.id,
            connection,
            write_epoch: sub.write_epoch,
            filters,
        })
    }

    /// Completes a claimed REQ write: marks `Active`, satisfies handoffs, and promotes newly
    /// unblocked CLOSEs eligible for `pass`.
    pub(crate) fn finish_req(&mut self, frame: StartedReq, pass: &mut RequestPass) {
        let Some(sub) = self.subscriptions.get_mut(&frame.id) else {
            return;
        };
        if sub.exposed_on != frame.connection || sub.write_epoch != frame.write_epoch {
            return;
        }
        sub.in_flight_req = false;
        sub.completed_on = frame.connection;
        let active_eligible = (!sub.holders.is_empty() || !sub.replaces.is_empty())
            && !matches!(sub.progress.state, ReqState::Closed(_));
        if active_eligible {
            self.set_wire_progress(
                frame.id,
                ReqProgress {
                    state: ReqState::Active,
                    eose: false,
                },
            );
        }
        self.complete_handoff_target(frame.id, Some(pass));
    }

    /// Clears `in_flight_req` if a transport REQ write failed.
    pub(crate) fn fail_req(&mut self, frame: StartedReq) {
        if let Some(sub) = self.subscriptions.get_mut(&frame.id)
            && sub.write_epoch == frame.write_epoch
        {
            sub.in_flight_req = false;
        }
    }

    /// Revalidates and claims one CLOSE ticket immediately before awaiting transport.
    pub(crate) fn begin_close(&mut self, id: u64, connection: u64) -> Option<StartedClose> {
        let sub = self.subscriptions.get_mut(&id)?;
        if sub.exposed_on != connection
            || !sub.holders.is_empty()
            || !sub.replaces.is_empty()
            || sub.blocking_handoffs > 0
            || sub.in_flight_close
            || sub.in_flight_req
        {
            return None;
        }
        sub.in_flight_close = true;
        Some(StartedClose { id, connection })
    }

    /// Removes the closed subscription after its CLOSE frame succeeded.
    pub(crate) fn finish_close(&mut self, frame: StartedClose) {
        let (filters, indexed_cov, indexed_abs, ob) = {
            let Some(sub) = self.subscriptions.get(&frame.id) else {
                return;
            };
            if sub.exposed_on != frame.connection {
                return;
            }
            (
                sub.filters.clone(),
                sub.indexed_coverage,
                sub.indexed_absorb,
                sub.close_obligation,
            )
        };
        self.note_snapshot_touch(frame.id);

        if indexed_cov {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.remove_coverage((frame.id, pos), filter);
            }
        }
        if indexed_abs {
            for (pos, filter) in filters.iter().enumerate() {
                self.candidates.remove_absorb((frame.id, pos), filter);
            }
        }
        if let Some(ob) = ob {
            self.owed_closes_count -= 1;
            self.ready_closes.remove(&frame.id);
            self.timed_closes.remove(&(ob.admit_at, ob.stamp, frame.id));
        }
        self.ready_reqs.remove(&frame.id);
        self.parked.remove(frame.id);
        self.refused.remove(&frame.id);
        self.subscriptions.remove(&frame.id);
    }

    /// Clears `in_flight_close` if a transport CLOSE write failed.
    pub(crate) fn fail_close(&mut self, frame: StartedClose) {
        if let Some(sub) = self.subscriptions.get_mut(&frame.id)
            && sub.exposed_on == frame.connection
        {
            sub.in_flight_close = false;
        }
    }

    /// The connection ended: unreferenced subscriptions and unfinished folds go, equal
    /// nonexclusive logical filter lists merge via a keyed pass in numeric ID order (A48), and
    /// every surviving subscription resets to `Pending`. Preserves `first_write_deadline` if any
    /// never-selected subscription survives.
    pub(crate) fn reset(&mut self) {
        self.current_connection = 0;
        self.refused.clear();
        self.dirty_fold_demands.clear();
        self.fold_targets_by_source.clear();
        self.fold_targets_by_demand.clear();
        self.handoffs.clear();
        self.handoffs_by_demand.clear();
        self.handoffs_by_target.clear();
        self.ready_reqs.clear();
        self.ready_closes.clear();
        self.timed_closes.clear();
        self.owed_closes_count = 0;
        self.parked.clear();
        self.candidates.clear();

        // Capture snapshot before-images for every subscription before mutating/removing.
        let all_ids: Vec<u64> = self.subscriptions.keys().copied().collect();
        for id in all_ids {
            self.note_snapshot_touch(id);
        }

        // Drop holderless subscriptions (including unfinished fold targets and owed CLOSEs).
        self.subscriptions
            .retain(|_, subscription| !subscription.holders.is_empty());

        // Keyed pass in numeric ID order to merge equal nonexclusive logical filter lists.
        let mut by_filters: BTreeMap<Vec<FilterSnapshot>, u64> = BTreeMap::new();
        let mut to_merge: Vec<(u64, u64)> = Vec::new();
        for (&id, sub) in &self.subscriptions {
            if sub.exclusive {
                continue;
            }
            if let Some(&survivor) = by_filters.get(&sub.filters) {
                to_merge.push((id, survivor));
            } else {
                by_filters.insert(sub.filters.clone(), id);
            }
        }
        for (later_id, survivor_id) in to_merge {
            if let Some(later) = self.subscriptions.remove(&later_id) {
                let survivor = self.subscriptions.get_mut(&survivor_id).expect("survivor");
                survivor.holders.extend(later.holders);
            }
        }

        // Rebuild per-demand edges/progress counters, per-sub account counts, candidate index,
        // liveness counters, and first-write batch from canonical surviving records.
        for demand in self.demands.values_mut() {
            demand.subs.clear();
            demand.held_count = 0;
            demand.pending_count = 0;
            demand.no_eose_count = 0;
            demand.closed_subs.clear();
        }

        self.held_subs_count = 0;
        self.nonclosed_held_subs_count = 0;
        self.first_write_batch.clear();

        let surviving_ids: Vec<u64> = self.subscriptions.keys().copied().collect();
        for id in surviving_ids {
            let (holders, filters, exclusive, written) = {
                let sub = self.subscriptions.get_mut(&id).expect("surviving");
                sub.exposed_on = 0;
                sub.completed_on = 0;
                sub.reply_connection = 0;
                sub.write_epoch = sub.write_epoch.wrapping_add(1);
                sub.in_flight_req = false;
                sub.in_flight_close = false;
                sub.replaces.clear();
                sub.fold_for = None;
                sub.progress = ReqProgress::default();
                sub.waiting_auth = None;
                sub.close_obligation = None;
                sub.blocking_handoffs = 0;
                sub.indexed_coverage = false;
                sub.indexed_absorb = false;
                sub.account_counts.clear();
                (
                    sub.holders.iter().copied().collect::<Vec<_>>(),
                    sub.filters.clone(),
                    sub.exclusive,
                    sub.written,
                )
            };

            let mut account_counts = BTreeMap::new();
            for &demand_id in &holders {
                if let Some(demand) = self.demands.get_mut(&demand_id) {
                    demand.subs.insert(id);
                    Self::apply_edge_contribution(demand, id, &ReqProgress::default(), true);
                    if let Some(pk) = demand.hooks.account {
                        *account_counts.entry(pk).or_insert(0) += 1;
                    }
                }
            }
            self.subscriptions.get_mut(&id).expect("surviving").account_counts = account_counts;

            self.held_subs_count += 1;
            self.nonclosed_held_subs_count += 1;

            if !exclusive {
                for (pos, filter) in filters.iter().enumerate() {
                    self.candidates.insert_coverage((id, pos), filter);
                }
                self.subscriptions.get_mut(&id).expect("surviving").indexed_coverage = true;
                if !written {
                    for (pos, filter) in filters.iter().enumerate() {
                        self.candidates.insert_absorb((id, pos), filter);
                    }
                    self.subscriptions.get_mut(&id).expect("surviving").indexed_absorb = true;
                }
            }

            if !written {
                self.first_write_batch.insert(id);
            }
        }

        if self.first_write_batch.is_empty() {
            self.first_write_deadline = None;
        }

        let demand_ids: Vec<u64> = self.demands.keys().copied().collect();
        for demand_id in demand_ids {
            self.refresh(demand_id);
        }
    }

    /// Resolves the acting account for wire subscription `id` in O(1).
    pub(crate) fn subscription_account(&self, id: u64) -> Option<PublicKey> {
        let subscription = self.subscriptions.get(&id)?;
        if subscription.holders.is_empty() {
            return subscription
                .fold_for
                .and_then(|d| self.demands.get(&d)?.hooks.account);
        }
        if subscription.account_counts.len() == 1 {
            subscription.account_counts.keys().next().copied()
        } else {
            None
        }
    }

    /// Parks wire subscription `id` on an `auth-required:` `CLOSED` frame.
    pub(crate) fn mark_waiting_auth(
        &mut self,
        id: u64,
        connection: u64,
        message: String,
        eligible: bool,
    ) -> bool {
        let Some(sub) = self.subscriptions.get(&id) else {
            return false;
        };
        if sub.reply_connection != connection || matches!(sub.progress.state, ReqState::Closed(_)) {
            return false;
        }
        let account = self.subscription_account(id);
        self.subscriptions.get_mut(&id).expect("sub").waiting_auth = Some(message);
        self.ready_reqs.remove(&id);
        self.parked.upsert(id, account, true, eligible);
        true
    }

    /// Marks every open subscription on this connection to be rewritten under its id after AUTH
    /// succeeds (A15), clearing `waiting_auth`, invalidating `reply_connection` and `write_epoch`,
    /// while preserving `exposed_on` so releasing before replay still owes CLOSE.
    pub(crate) fn rewrite_all_open(&mut self) {
        self.parked.clear();
        let ids: Vec<u64> = self.subscriptions.keys().copied().collect();
        for id in ids {
            let eligible = self.subscriptions.get(&id).is_some_and(|sub| {
                !matches!(sub.progress.state, ReqState::Closed(_))
                    && (!sub.holders.is_empty() || !sub.replaces.is_empty())
            });
            if !eligible {
                continue;
            }
            self.note_snapshot_touch(id);
            let old_progress = self.subscriptions[&id].progress.clone();
            let holders: Vec<u64> = self.subscriptions[&id].holders.iter().copied().collect();
            let sub = self.subscriptions.get_mut(&id).expect("sub");
            sub.waiting_auth = None;
            sub.progress = ReqProgress::default();
            sub.write_epoch = sub.write_epoch.wrapping_add(1);
            sub.reply_connection = 0;
            sub.completed_on = 0;
            if sub.written && !sub.in_flight_req {
                self.ready_reqs.insert(id);
            }
            if old_progress != ReqProgress::default() {
                for demand_id in holders {
                    if let Some(demand) = self.demands.get_mut(&demand_id) {
                        Self::apply_edge_contribution(demand, id, &old_progress, false);
                        Self::apply_edge_contribution(demand, id, &ReqProgress::default(), true);
                    }
                }
            }
        }
    }

    /// Closes `waiting_auth` subscriptions matching `account_filter` by visiting only the matching
    /// bucket in `self.parked`.
    pub(crate) fn fail_waiting_auth(
        &mut self,
        account_filter: Option<Option<PublicKey>>,
        override_msg: Option<&str>,
        account_eligible: impl Fn(Option<PublicKey>) -> bool,
    ) -> (ClosedWaiters, bool) {
        let matching = self.parked.take_matching(account_filter);
        let mut closed_hooks = Vec::new();
        let mut folded = false;
        for id in matching {
            let Some(subscription) = self.subscriptions.get_mut(&id) else {
                continue;
            };
            let Some(stored_msg) = subscription.waiting_auth.take() else {
                continue;
            };
            let msg = override_msg.map(str::to_owned).unwrap_or(stored_msg);
            let holders: Vec<u64> = subscription.holders.iter().copied().collect();
            self.set_wire_progress(
                id,
                ReqProgress {
                    state: ReqState::Closed(msg.clone()),
                    eose: false,
                },
            );
            folded |= self.fold(id, true, &account_eligible);
            let hooks = holders
                .iter()
                .filter_map(|demand| self.demands.get(demand))
                .map(|demand| Arc::clone(&demand.hooks))
                .collect();
            closed_hooks.push((msg, hooks));
        }
        (closed_hooks, folded)
    }
}

fn decrement_count(counts: &mut BTreeMap<PublicKey, usize>, account: PublicKey) {
    if let Some(count) = counts.get_mut(&account) {
        *count -= 1;
        if *count == 0 {
            counts.remove(&account);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::time::Duration;

    use fava_live::Value;
    use fava_primitives::{
        EventId, FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, PublicKey, SingleLetterTag,
        Timestamp,
    };
    use tokio::time::Instant;

    use super::*;

    fn pk(n: u32) -> PublicKey {
        let mut bytes = [0u8; 32];
        bytes[..4].copy_from_slice(&n.to_be_bytes());
        PublicKey::from_byte_array(bytes)
    }

    fn eid(n: u32) -> EventId {
        let mut bytes = [0u8; 32];
        bytes[..4].copy_from_slice(&n.to_be_bytes());
        EventId::from_byte_array(bytes)
    }

    fn opts() -> Arc<ReqOptions> {
        Arc::new(ReqOptions::default())
    }

    fn place_and_expose(reqs: &mut Requests, demand: u64, filters: Vec<FilterSnapshot>, conn: u64) {
        reqs.place(
            demand,
            Value::new(ReqProgress::default()),
            opts(),
            filters,
            |_| true,
        );
        let now = Instant::now() + Duration::from_secs(1);
        let mut pass = reqs.select_pass(now, conn);
        for ticket in std::mem::take(&mut pass.req_tickets) {
            if let Some(started) = reqs.begin_req(ticket, conn) {
                reqs.finish_req(started, &mut pass);
            }
        }
    }

    /// Baseline full-scan planning oracle used strictly in characterization tests.
    fn baseline_plan_oracle(
        open_subs: &BTreeMap<u64, Vec<FilterSnapshot>>,
        pending_subs: &mut BTreeMap<u64, Vec<FilterSnapshot>>,
        next_id: &mut u64,
        filters: &[FilterSnapshot],
    ) -> BTreeSet<u64> {
        let mut holds = BTreeSet::new();
        for filter in filters {
            let mut rest = filter.clone();
            if let Some((&id, _)) = open_subs
                .iter()
                .find(|(_, fs)| fs.iter().any(|o| covers(o, &rest) == Cover::All))
            {
                holds.insert(id);
                continue;
            }
            let mut done = false;
            'subs: for (&id, fs) in open_subs {
                for o in fs {
                    match covers(o, &rest) {
                        Cover::All => {
                            holds.insert(id);
                            done = true;
                            break 'subs;
                        }
                        Cover::Values(shared) => {
                            holds.insert(id);
                            if subtract(&mut rest, &shared) {
                                done = true;
                                break 'subs;
                            }
                        }
                        Cover::Nothing => {}
                    }
                }
            }
            if done {
                continue;
            }
            let mut absorbed_id = None;
            'pend: for (&id, fs) in pending_subs.iter_mut() {
                for f in fs {
                    if absorb(f, &rest) {
                        absorbed_id = Some(id);
                        break 'pend;
                    }
                }
            }
            if let Some(id) = absorbed_id {
                holds.insert(id);
            } else {
                let id = *next_id;
                *next_id += 1;
                pending_subs.insert(id, vec![rest]);
                holds.insert(id);
            }
        }
        holds
    }

    #[tokio::test]
    async fn indexed_plan_matches_baseline_oracle_across_filter_shapes() {
        let mut reqs = Requests::new(Duration::from_millis(5));
        reqs.on_connect(1);

        let initial_filters = [
            FilterSnapshot::new().kind(KIND_TEXT_NOTE).authors([pk(1), pk(2)]),
            FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(3)),
            FilterSnapshot::new().kind(KIND_METADATA).limit(10),
            FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .since(Timestamp::from_secs(100))
                .until(Timestamp::from_secs(200))
                .author(pk(1)),
            FilterSnapshot::new()
                .custom_tags(SingleLetterTag::LOWERCASE_E, ["e1", "e2"])
                .kind(KIND_TEXT_NOTE),
            FilterSnapshot::new().ids([eid(1), eid(2)]),
        ];

        let mut open_oracle = BTreeMap::new();
        for (idx, f) in initial_filters.iter().enumerate() {
            let demand = (idx + 1) as u64;
            place_and_expose(&mut reqs, demand, vec![f.clone()], 1);
            let sub_id = *reqs.demands[&demand].subs.first().unwrap();
            open_oracle.insert(sub_id, vec![f.clone()]);
        }

        let probes = vec![
            // Broad full match
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))],
            // Partial subtraction across two subs + uncovered residual
            vec![FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .authors([pk(1), pk(2), pk(3), pk(4)])],
            // Exact limited match
            vec![FilterSnapshot::new().kind(KIND_METADATA).limit(10)],
            // Limited non-match
            vec![FilterSnapshot::new().kind(KIND_METADATA).limit(20)],
            // Time-bound exact match
            vec![FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .since(Timestamp::from_secs(100))
                .until(Timestamp::from_secs(200))
                .author(pk(1))],
            // Time-bound mismatch
            vec![FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .since(Timestamp::from_secs(100))
                .author(pk(1))],
            // Tag partial + residual
            vec![FilterSnapshot::new()
                .custom_tags(SingleLetterTag::LOWERCASE_E, ["e2", "e3"])
                .kind(KIND_TEXT_NOTE)],
            // IDs partial
            vec![FilterSnapshot::new().ids([eid(2), eid(3)])],
            // Multi-filter demand
            vec![
                FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(2)),
                FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(99)),
            ],
        ];

        for (i, probe) in probes.into_iter().enumerate() {
            let mut pending_oracle = BTreeMap::new();
            let mut next_oracle = reqs.next;
            let expected_holds =
                baseline_plan_oracle(&open_oracle, &mut pending_oracle, &mut next_oracle, &probe);

            let demand_id = 1000 + i as u64;
            reqs.place(
                demand_id,
                Value::new(ReqProgress::default()),
                opts(),
                probe,
                |_| true,
            );
            let actual_holds = reqs.demands[&demand_id].subs.clone();
            assert_eq!(actual_holds, expected_holds, "probe {i} holds mismatch");

            // Clean up probe demand so each probe runs against the same open baseline.
            reqs.release(demand_id, |_| true);
        }
    }

    #[tokio::test]
    async fn cross_shape_disjoint_tags_does_fixed_anchor_lookups_and_zero_posting_visits() {
        let tags: Vec<SingleLetterTag> = ('a'..='l')
            .map(|c| SingleLetterTag::from_char(c).unwrap())
            .collect();

        // Generate all C(12, 6) = 924 6-tag subsets.
        let mut subsets: Vec<[usize; 6]> = Vec::new();
        for a in 0..12 {
            for b in (a + 1)..12 {
                for c in (b + 1)..12 {
                    for d in (c + 1)..12 {
                        for e in (d + 1)..12 {
                            for f in (e + 1)..12 {
                                subsets.push([a, b, c, d, e, f]);
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(subsets.len(), 924);

        let mut query = FilterSnapshot::new()
            .since(Timestamp::from_secs(10))
            .until(Timestamp::from_secs(20));
        for (idx, &tag) in tags.iter().enumerate() {
            query = query.custom_tag(tag, format!("q-{idx}"));
        }

        for &shape_count in &[8usize, 128, 924] {
            let mut reqs = Requests::new(Duration::from_millis(5));
            reqs.on_connect(1);

            for (i, subset) in subsets.iter().take(shape_count).enumerate() {
                let mut filter = FilterSnapshot::new()
                    .since(Timestamp::from_secs(10))
                    .until(Timestamp::from_secs(20));
                for &t_idx in subset {
                    filter = filter.custom_tag(tags[t_idx], format!("open-{i}-{t_idx}"));
                }
                place_and_expose(&mut reqs, (i + 1) as u64, vec![filter], 1);
            }

            // Reset counters and probe the fixed 12-tag query.
            reqs.canonical_reads = 0;
            reqs.last_search_stats = SearchStats::default();
            let probe_demand = 10_000;
            reqs.place(
                probe_demand,
                Value::new(ReqProgress::default()),
                opts(),
                vec![query.clone()],
                |_| true,
            );

            assert_eq!(
                reqs.last_search_stats.anchor_value_lookups, 12,
                "fixed anchor value lookups at {shape_count} shapes"
            );
            assert_eq!(
                reqs.last_search_stats.reached_partitions, 0,
                "zero reached anchor partitions at {shape_count} shapes"
            );
            assert_eq!(
                reqs.last_search_stats.visited_entries, 0,
                "zero visited posting entries at {shape_count} shapes"
            );
            assert_eq!(
                reqs.canonical_reads, 0,
                "zero canonical filter reads at {shape_count} shapes"
            );
            let held_id = *reqs.demands[&probe_demand].subs.first().unwrap();
            assert_eq!(reqs.subscriptions[&held_id].filters, vec![query.clone()]);
        }

        // Explicitly empty anchor field qualifies without a value posting; omitted field rejects.
        let mut reqs = Requests::new(Duration::from_millis(5));
        reqs.on_connect(1);
        let open_tag = FilterSnapshot::new().custom_tag(tags[0], "open-val");
        place_and_expose(&mut reqs, 1, vec![open_tag], 1);

        let mut explicit_empty_query = FilterSnapshot::new();
        explicit_empty_query
            .generic_tags
            .insert(tags[0], BTreeSet::new());
        reqs.place(
            2,
            Value::new(ReqProgress::default()),
            opts(),
            vec![explicit_empty_query],
            |_| true,
        );
        assert_eq!(
            reqs.demands[&2].subs, reqs.demands[&1].subs,
            "explicitly empty query field is covered by open filter with that anchor"
        );

        let omitted_query = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        reqs.place(
            3,
            Value::new(ReqProgress::default()),
            opts(),
            vec![omitted_query],
            |_| true,
        );
        assert_ne!(
            reqs.demands[&3].subs, reqs.demands[&1].subs,
            "omitted query field rejects open filter with that anchor"
        );
    }

    #[tokio::test]
    async fn two_partial_fields_zero_useful_filters_does_zero_canonical_reads_and_posting_visits() {
        let mut reqs = Requests::new(Duration::from_millis(5));
        reqs.on_connect(1);

        let a = pk(1);
        let b = pk(999_999);
        for i in 0..2048u32 {
            let filter = FilterSnapshot::new()
                .authors([a, pk(100 + i)])
                .kinds([1, 1000 + (i as u16)]);
            place_and_expose(&mut reqs, (i + 1) as u64, vec![filter], 1);
        }

        reqs.canonical_reads = 0;
        reqs.last_search_stats = SearchStats::default();
        let probe = FilterSnapshot::new().authors([a, b]).kinds([1, 2]);
        reqs.place(
            50_000,
            Value::new(ReqProgress::default()),
            opts(),
            vec![probe.clone()],
            |_| true,
        );

        assert_eq!(reqs.canonical_reads, 0);
        assert_eq!(reqs.last_search_stats.visited_entries, 0);
        assert_eq!(reqs.last_search_stats.posting_seeks, 0);
        let held_id = *reqs.demands[&50_000].subs.first().unwrap();
        assert_eq!(reqs.subscriptions[&held_id].filters, vec![probe]);
    }

    #[tokio::test]
    async fn residual_eligibility_and_order_across_subs_and_positions() {
        let (a, b) = (pk(1), pk(2));
        let query = FilterSnapshot::new().authors([a, b]).kinds([1, 2]);

        // Order 1: authors:[b], a x 1, a x 2 -> fully covered without a new REQ.
        {
            let mut reqs = Requests::new(Duration::from_millis(5));
            reqs.on_connect(1);
            place_and_expose(&mut reqs, 1, vec![FilterSnapshot::new().author(b)], 1);
            place_and_expose(
                &mut reqs,
                2,
                vec![FilterSnapshot::new().author(a).kind(1)],
                1,
            );
            place_and_expose(
                &mut reqs,
                3,
                vec![FilterSnapshot::new().author(a).kind(2)],
                1,
            );
            let before_subs = reqs.subscriptions.len();
            reqs.place(
                4,
                Value::new(ReqProgress::default()),
                opts(),
                vec![query.clone()],
                |_| true,
            );
            assert_eq!(reqs.subscriptions.len(), before_subs, "no new REQ opened");
            assert_eq!(reqs.demands[&4].subs, BTreeSet::from([1, 2, 3]));
        }

        // Order 2: swapped (a x 1, authors:[b], a x 2) -> first a x 1 skipped; residual opens a x 1.
        {
            let mut reqs = Requests::new(Duration::from_millis(5));
            reqs.on_connect(1);
            place_and_expose(
                &mut reqs,
                1,
                vec![FilterSnapshot::new().author(a).kind(1)],
                1,
            );
            place_and_expose(&mut reqs, 2, vec![FilterSnapshot::new().author(b)], 1);
            place_and_expose(
                &mut reqs,
                3,
                vec![FilterSnapshot::new().author(a).kind(2)],
                1,
            );
            let before_subs = reqs.subscriptions.len();
            reqs.place(
                4,
                Value::new(ReqProgress::default()),
                opts(),
                vec![query.clone()],
                |_| true,
            );
            assert_eq!(reqs.subscriptions.len(), before_subs + 1);
            let new_sub = *reqs.demands[&4].subs.last().unwrap();
            assert_eq!(
                reqs.subscriptions[&new_sub].filters,
                vec![FilterSnapshot::new().author(a).kind(1)]
            );
        }

        // Same test for positions within a single multi-filter subscription.
        {
            let mut reqs = Requests::new(Duration::from_millis(5));
            reqs.on_connect(1);
            // Exclusive=false multi-filter sub with swapped positions: [a x 1, authors:[b], a x 2]
            let sub_id = reqs.open(
                vec![
                    FilterSnapshot::new().author(a).kind(1),
                    FilterSnapshot::new().author(b),
                    FilterSnapshot::new().author(a).kind(2),
                ],
                false,
            );
            reqs.demands.insert(
                1,
                Demand {
                    filters: vec![],
                    progress: Value::new(ReqProgress::default()),
                    hooks: opts(),
                    late: None,
                    subs: BTreeSet::new(),
                    held_count: 0,
                    pending_count: 0,
                    no_eose_count: 0,
                    closed_subs: BTreeSet::new(),
                },
            );
            reqs.attach_edge(sub_id, 1, &|_| true);
            reqs.subscriptions.get_mut(&sub_id).unwrap().written = true;
            reqs.sync_absorb_index(sub_id);

            reqs.place(
                2,
                Value::new(ReqProgress::default()),
                opts(),
                vec![query],
                |_| true,
            );
            assert_eq!(reqs.subscriptions.len(), 2);
            let new_sub = *reqs.demands[&2].subs.last().unwrap();
            assert_eq!(
                reqs.subscriptions[&new_sub].filters,
                vec![FilterSnapshot::new().author(a).kind(1)]
            );
        }
    }

    #[tokio::test]
    async fn closed_removes_backfill_gate_ahead_of_later_unrelated_eose() {
        let mut reqs = Requests::new(Duration::from_millis(5));
        reqs.on_connect(1);

        // Demand 1 starts with author(1), gets EOSE.
        place_and_expose(
            &mut reqs,
            1,
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))],
            1,
        );
        let sub1 = *reqs.demands[&1].subs.first().unwrap();
        reqs.set_wire_progress(
            sub1,
            ReqProgress {
                state: ReqState::Active,
                eose: true,
            },
        );
        reqs.fold(sub1, false, |_| true);

        // Demand 1 grows to [1, 2], gets EOSE on sub2? Wait: add [1, 2, 3] so sub2 gets EOSE
        // while sub3 is still pending (backfill gate).
        place_and_expose(
            &mut reqs,
            1,
            vec![FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .authors([pk(1), pk(2)])],
            1,
        );
        let sub2 = *reqs.demands[&1].subs.last().unwrap();
        // Add pk(3) before sub2 gets EOSE so sub3 is still pending when sub2 gets EOSE.
        place_and_expose(
            &mut reqs,
            1,
            vec![FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .authors([pk(1), pk(2), pk(3)])],
            1,
        );
        let sub3 = *reqs.demands[&1].subs.last().unwrap();
        assert_eq!(reqs.demands[&1].subs.len(), 3);

        // sub2 gets EOSE: sub3 is still pending, so D1 cannot fold yet.
        reqs.set_wire_progress(
            sub2,
            ReqProgress {
                state: ReqState::Active,
                eose: true,
            },
        );
        assert!(!reqs.fold(sub2, false, |_| true));

        // Demand 2 is already open before sub3 closes so placing Demand 2 doesn't trigger a fold.
        place_and_expose(
            &mut reqs,
            2,
            vec![FilterSnapshot::new().kind(KIND_METADATA).author(pk(99))],
            1,
        );
        let sub4 = *reqs.demands[&2].subs.first().unwrap();

        // Ordinary CLOSED arrives on sub3: removes the pending backfill gate, marks D1 dirty,
        // but CLOSED alone starts NO fold.
        reqs.set_wire_progress(
            sub3,
            ReqProgress {
                state: ReqState::Closed("rate-limited".into()),
                eose: false,
            },
        );
        assert!(!reqs.fold(sub3, true, |_| true));
        assert!(!reqs.fold_targets_by_demand.contains_key(&1));

        // Later unrelated EOSE arrives on Demand 2: consumes D1 from dirty_fold_demands!
        reqs.set_wire_progress(
            sub4,
            ReqProgress {
                state: ReqState::Active,
                eose: true,
            },
        );
        assert!(reqs.fold(sub4, false, |_| true));
        assert!(
            reqs.fold_targets_by_demand
                .get(&1)
                .is_some_and(|targets| !targets.is_empty()),
            "D1's fold started when unrelated EOSE triggered the dirty fold wave"
        );
    }

    #[tokio::test]
    async fn noop_replan_and_internal_flags_produce_zero_snapshot_revisions() {
        let mut reqs = Requests::new(Duration::from_millis(5));
        reqs.on_connect(1);

        let filter = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(pk(1))];
        reqs.place(
            1,
            Value::new(ReqProgress::default()),
            opts(),
            filter.clone(),
            |_| true,
        );
        assert!(reqs.take_snapshot_if_changed().is_some());

        // No-op replan with equal filters: zero snapshot revision.
        reqs.place(
            1,
            Value::new(ReqProgress::default()),
            opts(),
            filter,
            |_| true,
        );
        assert!(reqs.take_snapshot_if_changed().is_none());

        // Selection freeze and claim alone produce zero snapshot revision.
        let now = Instant::now() + Duration::from_secs(1);
        let pass = reqs.select_pass(now, 1);
        assert!(reqs.take_snapshot_if_changed().is_none());
        let started = reqs.begin_req(pass.req_tickets[0], 1).unwrap();
        assert!(reqs.take_snapshot_if_changed().is_none());

        // Completing the REQ transitions progress Pending -> Active: produces a snapshot revision.
        let mut pass = pass;
        reqs.finish_req(started, &mut pass);
        assert!(reqs.take_snapshot_if_changed().is_some());
    }
}
