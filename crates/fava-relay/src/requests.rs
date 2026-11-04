//! A relay's REQ state: the relay subscriptions that are open or waiting to be written, the `Req`s
//! that reference them, and the plan that decides what a new or changed `Req` needs written
//! (relays A6 to A9).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fava_live::Value;
use fava_primitives::FilterSnapshot;
use tokio::time::Instant;

use crate::cover::{Cover, absorb, covers, subtract};
use crate::relay::{ReqOptions, ReqProgress, ReqState};

/// How long new relay subscriptions wait for others to join them before they are written (A6).
pub(crate) const REQ_DEBOUNCE: Duration = Duration::from_millis(5);

/// The subscription id written in a `REQ` message for the relay subscription numbered `number`.
pub(crate) fn wire_id(number: u64) -> String {
    format!("fava-{number}")
}

/// The number of a subscription id this relay minted, or `None` for any other text.
pub(crate) fn parse_id(id: &str) -> Option<u64> {
    id.strip_prefix("fava-")?.parse().ok()
}

/// A fold of relay subscriptions in progress, kept on the one that survives it (A57): it is
/// written again under its own id as `union` with `limit: 1`, and once that has its `EOSE` it
/// takes the union and the `others` are closed.
pub(crate) struct Fold {
    pub(crate) union: FilterSnapshot,
    pub(crate) others: BTreeSet<u64>,
    /// The replacement is written on the current connection.
    pub(crate) sent: bool,
}

/// One relay subscription: `fava-<n>`, one `REQ` message.
pub(crate) struct Request {
    /// The logical filters: what grouping compares, what a reconnect writes and what
    /// [`crate::Relay::subscriptions`] publishes. Never carries a fold's `limit` (A59).
    pub(crate) filters: Vec<FilterSnapshot>,
    /// The connection it was written on; 0 while it is not on the current one.
    pub(crate) sent_on: u64,
    /// Written at least once, on any connection. From then on no pending filter is merged into
    /// it; only a fold with its `EOSE` rewrites it (A57).
    pub(crate) written: bool,
    /// The fold this subscription survives, if one is in progress.
    pub(crate) fold: Option<Fold>,
    /// Opened for a demand that is not groupable: nothing joins or covers with it (A47).
    pub(crate) exclusive: bool,
    /// The relay's answer on the current connection.
    pub(crate) progress: ReqProgress,
    /// The refcount: the demands that reference it (A9).
    pub(crate) holders: BTreeSet<u64>,
}

/// One `Req`: what it asked for, where its progress is published and who it tells.
pub(crate) struct Demand {
    pub(crate) filters: Vec<FilterSnapshot>,
    pub(crate) progress: Value<ReqProgress>,
    pub(crate) hooks: Arc<ReqOptions>,
    /// The connection on which a join that already had its `EOSE` is still to be told (A46).
    pub(crate) late: Option<u64>,
}

/// What a demand joined that already had its `EOSE`, to be told through `settled`: the connection
/// every subscription it holds had its `EOSE` on.
pub(crate) type Late = u64;

/// How many values the filter names in all its set fields.
fn value_count(filter: &FilterSnapshot) -> usize {
    filter.ids.as_ref().map_or(0, BTreeSet::len)
        + filter.authors.as_ref().map_or(0, BTreeSet::len)
        + filter.kinds.as_ref().map_or(0, BTreeSet::len)
        + filter
            .generic_tags
            .values()
            .map(BTreeSet::len)
            .sum::<usize>()
}

pub(crate) struct Requests {
    /// By number, so that the oldest comes first.
    pub(crate) subscriptions: BTreeMap<u64, Request>,
    pub(crate) demands: BTreeMap<u64, Demand>,
    /// When the oldest relay subscription still waiting for its first write may be written (A6).
    pub(crate) flush_at: Option<Instant>,
    next: u64,
}

impl Requests {
    pub(crate) fn new() -> Self {
        Self {
            subscriptions: BTreeMap::new(),
            demands: BTreeMap::new(),
            flush_at: None,
            next: 1,
        }
    }

    /// The relay subscriptions `demand` references.
    pub(crate) fn held(&self, demand: u64) -> BTreeSet<u64> {
        self.subscriptions
            .iter()
            .filter(|(_, subscription)| subscription.holders.contains(&demand))
            .map(|(id, _)| *id)
            .collect()
    }

    /// The demand's progress from the relay subscriptions it references (A55): `Closed` if any is
    /// closed on this connection, else `Pending` if any is not written, else `Active`; `eose`
    /// when every one has sent its `EOSE`.
    fn progress_of(&self, demand: u64) -> ReqProgress {
        let mut pending = false;
        let mut eose = true;
        let mut any = false;
        for subscription in self
            .subscriptions
            .values()
            .filter(|subscription| subscription.holders.contains(&demand))
        {
            any = true;
            match &subscription.progress.state {
                ReqState::Closed(message) => {
                    return ReqProgress {
                        state: ReqState::Closed(message.clone()),
                        eose: false,
                    };
                }
                ReqState::Pending => pending = true,
                ReqState::Active => {}
            }
            eose &= subscription.progress.eose;
        }
        ReqProgress {
            state: if pending || !any {
                ReqState::Pending
            } else {
                ReqState::Active
            },
            eose: any && eose,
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

    /// Records the relay's answer for one relay subscription and publishes the progress of every
    /// demand that references it. Returns the demands whose `eose` turned true.
    pub(crate) fn set_wire_progress(&mut self, id: u64, progress: ReqProgress) -> Vec<u64> {
        let Some(subscription) = self.subscriptions.get_mut(&id) else {
            return Vec::new();
        };
        if matches!(progress.state, ReqState::Closed(_)) {
            // A refused replacement drops its union; the others were never closed (A60).
            subscription.fold = None;
        }
        subscription.progress = progress;
        let holders: Vec<u64> = subscription.holders.iter().copied().collect();
        holders
            .into_iter()
            .filter(|demand| self.refresh(*demand))
            .collect()
    }

    /// The relay subscriptions a new filter can be compared with: sent or waiting (A8), not
    /// exclusive (A47), referenced by someone and not closed by the relay (A46).
    fn coverable(&self) -> impl Iterator<Item = (u64, &Request)> {
        self.subscriptions
            .iter()
            .filter(|(_, subscription)| {
                !subscription.exclusive
                    && !subscription.holders.is_empty()
                    && !matches!(subscription.progress.state, ReqState::Closed(_))
            })
            .map(|(id, subscription)| (*id, subscription))
    }

    fn open(&mut self, filters: Vec<FilterSnapshot>, exclusive: bool) -> u64 {
        let id = self.next;
        self.next += 1;
        self.subscriptions.insert(
            id,
            Request {
                filters,
                sent_on: 0,
                written: false,
                fold: None,
                exclusive,
                progress: ReqProgress::default(),
                holders: BTreeSet::new(),
            },
        );
        if self.flush_at.is_none() {
            self.flush_at = Some(Instant::now() + REQ_DEBOUNCE);
        }
        id
    }

    /// Joins `rest` to a relay subscription not yet written (A7). Only a subscription that has
    /// never been written can take it, so a closed one never does.
    fn absorb_pending(&mut self, rest: &FilterSnapshot) -> Option<u64> {
        for (id, subscription) in &mut self.subscriptions {
            if subscription.exclusive || subscription.written {
                continue;
            }
            for filter in &mut subscription.filters {
                if absorb(filter, rest) {
                    return Some(*id);
                }
            }
        }
        None
    }

    /// The relay subscriptions a demand asking for `filters` references, with new ones opened or
    /// waiting ones widened for what nothing covers (A7, A8). Writes nothing.
    fn plan(&mut self, filters: &[FilterSnapshot], groupable: bool) -> BTreeSet<u64> {
        if !groupable || filters.is_empty() {
            return BTreeSet::from([self.open(filters.to_vec(), !groupable)]);
        }
        let mut holds = BTreeSet::new();
        for filter in filters {
            let mut rest = filter.clone();
            // One subscription covers all of it: reference just that one.
            if let Some((id, _)) = self.coverable().find(|(_, subscription)| {
                subscription
                    .filters
                    .iter()
                    .any(|open| covers(open, &rest) == Cover::All)
            }) {
                holds.insert(id);
                continue;
            }
            // Take away what each covers, oldest first. Each subtraction shrinks `rest`, so a
            // later subscription can cover all of what is left.
            let mut covered = false;
            'subscriptions: for (id, subscription) in self.coverable() {
                for open in &subscription.filters {
                    match covers(open, &rest) {
                        Cover::All => {
                            holds.insert(id);
                            covered = true;
                            break 'subscriptions;
                        }
                        Cover::Values(shared) => {
                            holds.insert(id);
                            if subtract(&mut rest, &shared) {
                                covered = true;
                                break 'subscriptions;
                            }
                        }
                        Cover::Nothing => {}
                    }
                }
            }
            if covered {
                continue;
            }
            let id = self
                .absorb_pending(&rest)
                .unwrap_or_else(|| self.open(vec![rest], false));
            holds.insert(id);
        }
        holds
    }

    /// Drops what nobody references and needs no `CLOSE`, and ends the debounce when nothing
    /// waits for it.
    fn tidy(&mut self) {
        self.subscriptions.retain(|_, subscription| {
            !subscription.holders.is_empty() || subscription.sent_on != 0
        });
        if self
            .subscriptions
            .values()
            .all(|subscription| subscription.written)
        {
            self.flush_at = None;
        }
    }

    /// Moves `demand` to the relay subscriptions that serve `filters`: plans them, references
    /// them, and only then lets go of the ones it no longer needs. Returns what it joined if it
    /// already has its `EOSE` from all of them and must be told (A46); `None` when `filters`
    /// equal what the demand already has.
    pub(crate) fn place(
        &mut self,
        demand: u64,
        progress: Value<ReqProgress>,
        hooks: Arc<ReqOptions>,
        filters: Vec<FilterSnapshot>,
    ) -> Option<Late> {
        if self
            .demands
            .get(&demand)
            .is_some_and(|held| held.filters == filters)
        {
            return None;
        }
        let before = self.held(demand);
        let holds = self.plan(&filters, hooks.groupable);
        for id in &holds {
            self.subscriptions
                .get_mut(id)
                .expect("planned subscription")
                .holders
                .insert(demand);
        }
        for (id, subscription) in &mut self.subscriptions {
            if !holds.contains(id) {
                subscription.holders.remove(&demand);
            }
        }
        let tell = hooks.on_eose.is_some();
        let late = self.demands.get(&demand).and_then(|held| held.late);
        self.demands.insert(
            demand,
            Demand {
                filters,
                progress,
                hooks,
                late,
            },
        );
        self.tidy();
        self.refresh(demand);
        let eose = self.demands[&demand].progress.snapshot().eose;
        if !(tell && eose && holds != before) {
            return None;
        }
        // Every subscription it holds has its `EOSE`, so all were written on this connection.
        let connection = holds
            .iter()
            .next()
            .map(|id| self.subscriptions[id].sent_on)?;
        self.demands.get_mut(&demand).expect("placed demand").late = Some(connection);
        Some(connection)
    }

    /// Whether `demand` is to be told the late join it was placed with on `connection`: the first
    /// settle task to ask takes it, and only when every subscription the demand holds now has its
    /// `EOSE` on that connection. A `set_filters` that added an uncovered value has made that
    /// false; one that only narrowed, or a fold in between, has not (A46, A60).
    pub(crate) fn take_late(&mut self, demand: u64, connection: u64) -> bool {
        let Some(held) = self.demands.get_mut(&demand) else {
            return false;
        };
        held.late.take() == Some(connection)
            && self
                .subscriptions
                .values()
                .filter(|subscription| subscription.holders.contains(&demand))
                .all(|subscription| {
                    subscription.sent_on == connection && subscription.progress.eose
                })
    }

    /// Whether `id` is in a fold: it survives one or is to be closed by one.
    fn in_fold(&self, id: u64) -> bool {
        self.subscriptions.iter().any(|(survivor, subscription)| {
            subscription
                .fold
                .as_ref()
                .is_some_and(|fold| *survivor == id || fold.others.contains(&id))
        })
    }

    /// Whether the subscription can take part in a fold (A57): groupable, referenced, not
    /// closed, one filter, and with its `EOSE` on the current connection.
    fn foldable(&self, id: u64) -> bool {
        self.subscriptions.get(&id).is_some_and(|subscription| {
            !subscription.exclusive
                && !subscription.holders.is_empty()
                && subscription.filters.len() == 1
                && subscription.progress.state == ReqState::Active
                && subscription.progress.eose
                && !self.in_fold(id)
        })
    }

    /// Applies an `EOSE` of subscription `id` to the folds (A57): it completes the fold `id`
    /// survives when this is its replacement's, then looks for partners to fold with. Returns
    /// whether anything changed that the relay task must act on.
    pub(crate) fn fold(&mut self, id: u64) -> bool {
        let completed = self.complete_fold(id);
        self.start_fold(id) || completed
    }

    /// The replacement of `id` has its `EOSE`: `id` takes the union and the others give it their
    /// holders, to be closed on the next pass.
    fn complete_fold(&mut self, id: u64) -> bool {
        let Some(subscription) = self.subscriptions.get_mut(&id) else {
            return false;
        };
        if !subscription.fold.as_ref().is_some_and(|fold| fold.sent) {
            return false;
        }
        let fold = subscription.fold.take().expect("sent fold");
        subscription.filters = vec![fold.union];
        let mut moved = BTreeSet::new();
        for other in fold.others {
            if let Some(other) = self.subscriptions.get_mut(&other)
                && !matches!(other.progress.state, ReqState::Closed(_))
            {
                moved.extend(std::mem::take(&mut other.holders));
            }
        }
        self.subscriptions
            .get_mut(&id)
            .expect("surviving subscription")
            .holders
            .extend(moved);
        true
    }

    /// Looks for subscriptions of the same demands that `id` can fold with and starts the fold.
    fn start_fold(&mut self, id: u64) -> bool {
        if !self.foldable(id) {
            return false;
        }
        let mut union = self.subscriptions[&id].filters[0].clone();
        let holders = &self.subscriptions[&id].holders;
        let mut members = vec![id];
        for (other, subscription) in &self.subscriptions {
            if *other != id
                && self.foldable(*other)
                && !subscription.holders.is_disjoint(holders)
                && absorb(&mut union, &subscription.filters[0])
            {
                members.push(*other);
            }
        }
        if members.len() == 1 {
            return false;
        }
        members.sort_unstable();
        // A member that is already the union keeps it; the others only give it their holders.
        if let Some(survivor) = members
            .iter()
            .copied()
            .find(|member| self.subscriptions[member].filters[0] == union)
        {
            for member in members.into_iter().filter(|member| *member != survivor) {
                let moved = std::mem::take(
                    &mut self.subscriptions.get_mut(&member).expect("member").holders,
                );
                self.subscriptions
                    .get_mut(&survivor)
                    .expect("survivor")
                    .holders
                    .extend(moved);
            }
            return true;
        }
        // The one with the fewest values is rewritten (the newest of equals), so the ones with
        // the old values are never touched until the union is in place.
        let survivor = members
            .iter()
            .copied()
            .min_by_key(|member| {
                (
                    value_count(&self.subscriptions[member].filters[0]),
                    std::cmp::Reverse(*member),
                )
            })
            .expect("members");
        let others = members
            .into_iter()
            .filter(|member| *member != survivor)
            .collect();
        self.subscriptions
            .get_mut(&survivor)
            .expect("survivor")
            .fold = Some(Fold {
            union,
            others,
            sent: false,
        });
        true
    }

    /// The demand ended: it no longer references anything.
    pub(crate) fn release(&mut self, demand: u64) {
        self.demands.remove(&demand);
        for subscription in self.subscriptions.values_mut() {
            subscription.holders.remove(&demand);
        }
        self.tidy();
    }

    /// The connection ended: unreferenced subscriptions go, equal ones merge, and every other is
    /// to be written again, pending (A5, A48).
    pub(crate) fn reset(&mut self) {
        self.subscriptions
            .retain(|_, subscription| !subscription.holders.is_empty());
        let ids: Vec<u64> = self.subscriptions.keys().copied().collect();
        let mut merged = Vec::new();
        for (index, id) in ids.iter().enumerate() {
            if merged.contains(id) || self.subscriptions[id].exclusive {
                continue;
            }
            for later in &ids[index + 1..] {
                if self.subscriptions[later].exclusive
                    || self.subscriptions[later].filters != self.subscriptions[id].filters
                {
                    continue;
                }
                let moved = std::mem::take(
                    &mut self
                        .subscriptions
                        .get_mut(later)
                        .expect("listed subscription")
                        .holders,
                );
                self.subscriptions
                    .get_mut(id)
                    .expect("listed subscription")
                    .holders
                    .extend(moved);
                merged.push(*later);
            }
        }
        for id in &merged {
            self.subscriptions.remove(id);
        }
        for subscription in self.subscriptions.values_mut() {
            subscription.sent_on = 0;
            // An unfinished fold is dropped: each member is written again and folds after its
            // `EOSE` (A60).
            subscription.fold = None;
            subscription.progress = ReqProgress::default();
        }
        let demands: Vec<u64> = self.demands.keys().copied().collect();
        for demand in demands {
            self.refresh(demand);
        }
        self.tidy();
    }
}
