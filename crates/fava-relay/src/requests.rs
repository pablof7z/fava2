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

/// How long new relay subscriptions wait for others to join them before they are written, unless
/// [`Relay::with_req_debounce`](crate::Relay::with_req_debounce) sets another (A6, A62).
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

/// One relay subscription: `fava-<n>`, one `REQ` message.
pub(crate) struct Request {
    /// The logical filters: what grouping compares, what a reconnect writes and what
    /// [`crate::Relay::subscriptions`] publishes. Never carries a fold's `limit` (A59).
    pub(crate) filters: Vec<FilterSnapshot>,
    /// The connection it was written on; 0 while it is not on the current one.
    pub(crate) sent_on: u64,
    /// Written at least once, on any connection. From then on no pending filter is merged into
    /// it, and it is never written again under the same id on one connection (A7).
    pub(crate) written: bool,
    /// While this is a fold's new subscription (A57): the subscriptions it is to replace. They
    /// keep their holders and their filters until this one has its `EOSE`. It has no holders
    /// itself and nothing covers with it. Empty for every other subscription.
    pub(crate) replaces: BTreeSet<u64>,
    /// While this is a fold's new subscription: the one demand the fold acts for (A61). At the
    /// fold's `EOSE` only that demand's references to `replaces` move here.
    pub(crate) fold_for: Option<u64>,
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

pub(crate) struct Requests {
    /// By number, so that the oldest comes first.
    pub(crate) subscriptions: BTreeMap<u64, Request>,
    pub(crate) demands: BTreeMap<u64, Demand>,
    /// When the oldest relay subscription still waiting for its first write may be written (A6).
    pub(crate) flush_at: Option<Instant>,
    /// How long `flush_at` lies after the first relay subscription starts waiting (A6, A62).
    debounce: Duration,
    /// The subscriptions a fold's new REQ was refused for (`CLOSED`): they are not tried again
    /// until the next `EOSE` of another subscription their `Req` holds (A60).
    refused: BTreeSet<u64>,
    next: u64,
    /// What this decided, for the scenario tables.
    #[cfg(test)]
    pub(crate) trace: Vec<trace::Entry>,
    /// Why each demand's last fold check did not start a fold, so that an unchanged answer is not
    /// recorded again.
    #[cfg(test)]
    put_off: BTreeMap<u64, BTreeSet<trace::Why>>,
}

impl Requests {
    pub(crate) fn new(debounce: Duration) -> Self {
        Self {
            subscriptions: BTreeMap::new(),
            demands: BTreeMap::new(),
            flush_at: None,
            debounce,
            refused: BTreeSet::new(),
            next: 1,
            #[cfg(test)]
            trace: Vec::new(),
            #[cfg(test)]
            put_off: BTreeMap::new(),
        }
    }

    /// Records that `demand`'s fold check started no fold, unless it is for the reasons it was last
    /// put off for.
    #[cfg(test)]
    fn note_put_off(&mut self, demand: u64, id: u64, why: BTreeSet<trace::Why>) {
        if self.put_off.get(&demand) == Some(&why) {
            return;
        }
        self.note(trace::Decision::FoldPutOff {
            demand,
            id,
            why: why.clone(),
        });
        self.put_off.insert(demand, why);
    }

    #[cfg(test)]
    fn note(&mut self, decision: trace::Decision) {
        self.trace.push(trace::Entry {
            sequence: trace::next_sequence(),
            at: Instant::now(),
            decision,
        });
    }

    #[cfg(test)]
    fn holders_now(&self) -> BTreeMap<u64, BTreeSet<u64>> {
        self.subscriptions
            .iter()
            .map(|(id, subscription)| (*id, subscription.holders.clone()))
            .collect()
    }

    /// Records the subscriptions whose holders differ from `before`.
    #[cfg(test)]
    fn note_holders(&mut self, before: &BTreeMap<u64, BTreeSet<u64>>) {
        let now = self.holders_now();
        let ids: BTreeSet<u64> = before.keys().chain(now.keys()).copied().collect();
        let empty = BTreeSet::new();
        for id in ids {
            let was = before.get(&id).unwrap_or(&empty);
            let is = now.get(&id).unwrap_or(&empty);
            if was != is {
                self.note(trace::Decision::Held {
                    id,
                    gained: is.difference(was).copied().collect(),
                    lost: was.difference(is).copied().collect(),
                    holders: is.clone(),
                });
            }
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
                replaces: BTreeSet::new(),
                fold_for: None,
                exclusive,
                progress: ReqProgress::default(),
                holders: BTreeSet::new(),
            },
        );
        if self.flush_at.is_none() {
            self.flush_at = Some(Instant::now() + self.debounce);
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
    #[cfg_attr(not(test), allow(unused_variables))] // `demand` only names the trace
    fn plan(&mut self, demand: u64, filters: &[FilterSnapshot], groupable: bool) -> BTreeSet<u64> {
        if !groupable || filters.is_empty() {
            let id = self.open(filters.to_vec(), !groupable);
            #[cfg(test)]
            self.note(trace::Decision::Opened {
                demand,
                id,
                filter: filters.to_vec(),
            });
            return BTreeSet::from([id]);
        }
        #[cfg(test)]
        let mut decided = Vec::new();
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
                #[cfg(test)]
                decided.push(trace::Decision::Covered {
                    demand,
                    id,
                    filter: rest.clone(),
                    all: true,
                });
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
                            #[cfg(test)]
                            decided.push(trace::Decision::Covered {
                                demand,
                                id,
                                filter: rest.clone(),
                                all: true,
                            });
                            covered = true;
                            break 'subscriptions;
                        }
                        Cover::Values(shared) => {
                            holds.insert(id);
                            #[cfg(test)]
                            let asked = rest.clone();
                            let done = subtract(&mut rest, &shared);
                            #[cfg(test)]
                            decided.push(trace::Decision::Covered {
                                demand,
                                id,
                                filter: if done { asked } else { rest.clone() },
                                all: done,
                            });
                            if done {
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
            #[cfg(test)]
            let wanted = rest.clone();
            let id = if let Some(id) = self.absorb_pending(&rest) {
                #[cfg(test)]
                decided.push(trace::Decision::Joined {
                    demand,
                    id,
                    merged: self.subscriptions[&id].filters[0].clone(),
                });
                id
            } else {
                let id = self.open(vec![rest], false);
                #[cfg(test)]
                decided.push(trace::Decision::Opened {
                    demand,
                    id,
                    filter: vec![wanted],
                });
                id
            };
            holds.insert(id);
        }
        #[cfg(test)]
        for decision in decided {
            self.note(decision);
        }
        holds
    }

    /// Drops what nobody references and needs no `CLOSE`, and ends the debounce when nothing
    /// waits for it.
    fn tidy(&mut self) {
        self.reap_folds();
        self.subscriptions.retain(|_, subscription| {
            !subscription.holders.is_empty()
                || subscription.sent_on != 0
                || !subscription.replaces.is_empty()
        });
        if self
            .subscriptions
            .values()
            .all(|subscription| subscription.written)
        {
            self.flush_at = None;
        }
        // A `Req` that became the sole holder of its subscriptions (another let go or was
        // dropped), and subscriptions that waited behind a fold that just ended, get their
        // attempt (A60, A61).
        self.start_folds();
    }

    /// A fold whose demand no longer references any of its subscriptions has nothing left to
    /// replace: its new subscription becomes an ordinary one without holders, so it is dropped or
    /// `CLOSE`d.
    fn reap_folds(&mut self) {
        let dead: Vec<u64> = self
            .subscriptions
            .iter()
            .filter(|(_, subscription)| {
                !subscription.replaces.is_empty()
                    && !subscription.replaces.iter().any(|source| {
                        self.subscriptions.get(source).is_some_and(|source| {
                            subscription
                                .fold_for
                                .is_some_and(|demand| source.holders.contains(&demand))
                        })
                    })
            })
            .map(|(id, _)| *id)
            .collect();
        for id in &dead {
            let subscription = self.subscriptions.get_mut(id).expect("listed subscription");
            subscription.replaces.clear();
            subscription.fold_for = None;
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
        #[cfg(test)]
        let holders_before = self.holders_now();
        let holds = self.plan(demand, &filters, hooks.groupable);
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
        #[cfg(test)]
        self.note_holders(&holders_before);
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

    /// Whether a fold's new subscription is to replace `id`.
    fn in_fold(&self, id: u64) -> bool {
        self.subscriptions
            .values()
            .any(|subscription| subscription.replaces.contains(&id))
    }

    /// Whether the subscription can take part in a fold (A57): groupable, referenced by exactly
    /// one `Req` (a shared one is never folded, A61), not closed, one filter, and with its
    /// `EOSE` on the current connection.
    fn foldable(&self, id: u64) -> bool {
        self.subscriptions.get(&id).is_some_and(|subscription| {
            !subscription.exclusive
                && subscription.holders.len() == 1
                && subscription.filters.len() == 1
                && subscription.progress.state == ReqState::Active
                && subscription.progress.eose
                && !self.in_fold(id)
        })
    }

    /// Applies the relay's answer to subscription `id` to the folds (A57): `EOSE` (or `CLOSED`
    /// when `closed`) of a fold's new subscription ends that fold; any other `EOSE` lets the
    /// `Req`s that hold `id` look for REQs to fold. Returns whether anything changed that the
    /// relay task must act on.
    pub(crate) fn fold(&mut self, id: u64, closed: bool) -> bool {
        let Some(subscription) = self.subscriptions.get_mut(&id) else {
            return false;
        };
        if subscription.replaces.is_empty() {
            if closed {
                return false;
            }
            // Refused subscriptions of the `Req`s that hold `id` get another attempt; those of
            // other `Req`s wait for an `EOSE` of their own (A60).
            let holders = subscription.holders.clone();
            self.refused.retain(|refused| {
                self.subscriptions
                    .get(refused)
                    .is_some_and(|refused| refused.holders.is_disjoint(&holders))
            });
            return self.start_folds();
        }
        let sources = std::mem::take(&mut subscription.replaces);
        let demand = subscription.fold_for.take();
        if closed {
            // Refused: the sources were never closed and keep serving. They are not tried again
            // now, which would be refused again; the next `EOSE` that finds them tries them (A60).
            // The refused subscription has no holders and is `CLOSE`d.
            #[cfg(test)]
            self.note(trace::Decision::FoldRefused {
                id,
                sources: sources.clone(),
            });
            self.refused.extend(sources);
        } else if let Some(demand) = demand {
            self.complete_fold(id, demand, sources);
        }
        self.start_folds();
        true
    }

    /// The new subscription `id` of the fold for `demand` has its `EOSE`: the demand's references
    /// to the sources move to it (A61). A source nobody else references is `CLOSE`d on the next
    /// pass; one another demand references keeps serving it unchanged. When the demand changed
    /// during the fold so that the new subscription and the others it holds no longer serve all
    /// it asks for (a value it asks for again that only a source still had), nothing moves: the
    /// new subscription, held by nobody, is `CLOSE`d and the sources fold again (A60).
    fn complete_fold(&mut self, id: u64, demand: u64, sources: BTreeSet<u64>) {
        let mut after = self.filters_held(demand, |held| !sources.contains(&held));
        after.extend(&self.subscriptions[&id].filters);
        if !self
            .demands
            .get(&demand)
            .is_some_and(|held| held.filters.iter().all(|filter| covered(filter, &after)))
        {
            #[cfg(test)]
            self.note(trace::Decision::FoldAbandoned { demand, id });
            return;
        }
        #[cfg(test)]
        let holders_before = self.holders_now();
        #[cfg(test)]
        self.note(trace::Decision::FoldCompleted {
            demand,
            id,
            sources: sources.clone(),
        });
        let mut moved = false;
        for source in sources {
            if let Some(source) = self.subscriptions.get_mut(&source)
                && !matches!(source.progress.state, ReqState::Closed(_))
            {
                moved |= source.holders.remove(&demand);
            }
        }
        if moved {
            self.subscriptions
                .get_mut(&id)
                .expect("completed subscription")
                .holders
                .insert(demand);
        }
        #[cfg(test)]
        self.note_holders(&holders_before);
        self.refresh(demand);
    }

    /// Starts a fold for every `Req` that is the sole holder of two or more foldable
    /// subscriptions (A61), except the refused ones, and that has no subscription of its own
    /// still waiting for its `EOSE`: that `EOSE` folds it in with the rest, so one change costs
    /// one fold (A60). Returns whether any started.
    fn start_folds(&mut self) -> bool {
        let mut sole: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut waiting = BTreeSet::new();
        // What keeps each demand from folding, and how many REQs each holds.
        #[cfg(test)]
        let mut why: BTreeMap<u64, BTreeSet<trace::Why>> = BTreeMap::new();
        #[cfg(test)]
        let mut held: BTreeMap<u64, usize> = BTreeMap::new();
        for (id, subscription) in &self.subscriptions {
            #[cfg(test)]
            if !subscription.exclusive
                && !matches!(subscription.progress.state, ReqState::Closed(_))
            {
                for holder in &subscription.holders {
                    *held.entry(*holder).or_default() += 1;
                    if subscription.holders.len() > 1 {
                        why.entry(*holder).or_default().insert(trace::Why::Shared {
                            id: *id,
                            with: subscription
                                .holders
                                .iter()
                                .copied()
                                .filter(|other| other != holder)
                                .collect(),
                        });
                    }
                }
            }
            let [demand] = subscription.holders.iter().copied().collect::<Vec<_>>()[..] else {
                continue;
            };
            if self.foldable(*id) {
                if !self.refused.contains(id) {
                    sole.entry(demand).or_default().push(*id);
                } else {
                    #[cfg(test)]
                    why.entry(demand)
                        .or_default()
                        .insert(trace::Why::Refused(*id));
                }
            } else if !subscription.exclusive
                && !subscription.progress.eose
                && !matches!(subscription.progress.state, ReqState::Closed(_))
            {
                waiting.insert(demand);
                #[cfg(test)]
                why.entry(demand)
                    .or_default()
                    .insert(trace::Why::Backfill(*id));
            } else if !subscription.exclusive && self.in_fold(*id) {
                #[cfg(test)]
                why.entry(demand)
                    .or_default()
                    .insert(trace::Why::Running(*id));
            } else if !subscription.exclusive
                && subscription.progress.eose
                && subscription.filters.len() > 1
            {
                #[cfg(test)]
                why.entry(demand)
                    .or_default()
                    .insert(trace::Why::SeveralFilters(*id));
            }
        }
        #[cfg(test)]
        {
            self.put_off
                .retain(|demand, _| held.get(demand) >= Some(&2));
        }
        let mut started = false;
        for (demand, members) in sole {
            if members.len() >= 2 && !waiting.contains(&demand) {
                let begun = self.start_fold_for(demand, members);
                started |= begun;
                #[cfg(test)]
                {
                    if begun {
                        self.put_off.remove(&demand);
                    }
                    why.remove(&demand);
                }
            }
        }
        // The rest held several REQs and did not fold.
        #[cfg(test)]
        for (demand, why) in why {
            if let Some(id) = why.iter().filter_map(trace::Why::id).min()
                && held.get(&demand) >= Some(&2)
            {
                self.note_put_off(demand, id, why);
            }
        }
        started
    }

    /// Replaces `members`, which only `demand` references, by one subscription for the whole
    /// filter `demand` asks for now: its filters joined into one (A57). Fewer subscriptions for
    /// it, and no value it did not ask for. The new subscription is written at once and takes
    /// `demand`'s references from the members once it has its `EOSE` (A61).
    fn start_fold_for(&mut self, demand: u64, members: Vec<u64>) -> bool {
        let Some(asked) = self
            .demands
            .get(&demand)
            .and_then(|held| one_filter(&held.filters))
        else {
            #[cfg(test)]
            self.note_put_off(demand, members[0], [trace::Why::Unjoinable].into());
            return false;
        };
        // The others already serve all of it: the members are not needed, and letting go of
        // them is `place`'s business.
        let others = self.filters_held(demand, |id| !members.contains(&id));
        if covered(&asked, &others) {
            #[cfg(test)]
            self.note_put_off(demand, members[0], [trace::Why::Served].into());
            return false;
        }
        // A member that already is the filter keeps it; the demand only lets go of the others.
        if let Some(survivor) = members
            .iter()
            .copied()
            .find(|member| self.subscriptions[member].filters[0] == asked)
        {
            #[cfg(test)]
            let holders_before = self.holders_now();
            let dropped: Vec<u64> = members
                .into_iter()
                .filter(|member| *member != survivor)
                .collect();
            for member in &dropped {
                self.subscriptions
                    .get_mut(member)
                    .expect("member")
                    .holders
                    .remove(&demand);
            }
            #[cfg(test)]
            {
                self.note(trace::Decision::FoldKept {
                    demand,
                    survivor,
                    dropped,
                });
                self.note_holders(&holders_before);
            }
            return true;
        }
        // The filter is a new subscription with its own id; the members stay as they are until it
        // has its `EOSE`, so nothing is ever rewritten under an id the relay holds.
        let new = self.next;
        self.next += 1;
        #[cfg(test)]
        self.note(trace::Decision::FoldStarted {
            demand,
            id: new,
            members: members.clone(),
            filter: asked.clone(),
        });
        self.subscriptions.insert(
            new,
            Request {
                filters: vec![asked],
                sent_on: 0,
                // Written at once, not after the debounce.
                written: true,
                replaces: members.into_iter().collect(),
                fold_for: Some(demand),
                exclusive: false,
                progress: ReqProgress::default(),
                holders: BTreeSet::new(),
            },
        );
        true
    }

    /// The filters of the unclosed subscriptions `demand` references whose ids `keep` accepts.
    fn filters_held(&self, demand: u64, keep: impl Fn(u64) -> bool) -> Vec<&FilterSnapshot> {
        self.subscriptions
            .iter()
            .filter(|(id, subscription)| {
                keep(**id)
                    && subscription.holders.contains(&demand)
                    && !matches!(subscription.progress.state, ReqState::Closed(_))
            })
            .flat_map(|(_, subscription)| &subscription.filters)
            .collect()
    }

    /// The demand ended: it no longer references anything.
    pub(crate) fn release(&mut self, demand: u64) {
        self.demands.remove(&demand);
        #[cfg(test)]
        let holders_before = self.holders_now();
        for subscription in self.subscriptions.values_mut() {
            subscription.holders.remove(&demand);
        }
        #[cfg(test)]
        self.note_holders(&holders_before);
        self.tidy();
    }

    /// The connection ended: unreferenced subscriptions go, equal ones merge, and every other is
    /// to be written again, pending (A5, A48). A fold's new subscription has no holders, so an
    /// unfinished fold goes with them: its sources are written again and fold after their `EOSE`
    /// (A60).
    pub(crate) fn reset(&mut self) {
        self.refused.clear();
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
            subscription.progress = ReqProgress::default();
        }
        let demands: Vec<u64> = self.demands.keys().copied().collect();
        for demand in demands {
            self.refresh(demand);
        }
        self.tidy();
    }
}

/// The decisions `Requests` made, in the order it made them: what the scenario tables print, so
/// that they show the code's own decisions. Compiled for tests only.
#[cfg(test)]
pub(crate) mod trace {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicU64, Ordering};

    use fava_primitives::FilterSnapshot;
    use tokio::time::Instant;

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    /// The next place in the one order that decisions, wire frames and app actions share.
    pub(crate) fn next_sequence() -> u64 {
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) struct Entry {
        pub(crate) sequence: u64,
        pub(crate) at: Instant,
        pub(crate) decision: Decision,
    }

    pub(crate) enum Decision {
        /// A new relay subscription for what nothing covers or joins.
        Opened {
            demand: u64,
            id: u64,
            filter: Vec<FilterSnapshot>,
        },
        /// The filter joined relay subscription `id`, still waiting for its first write.
        Joined {
            demand: u64,
            id: u64,
            merged: FilterSnapshot,
        },
        /// Open relay subscription `id` serves part of what the demand asks for. With `all`, that
        /// completes it and `filter` is what it asked for: nothing is written. Otherwise `filter`
        /// is what is still to be served.
        Covered {
            demand: u64,
            id: u64,
            filter: FilterSnapshot,
            all: bool,
        },
        /// The demands that reference `id` changed.
        Held {
            id: u64,
            gained: BTreeSet<u64>,
            lost: BTreeSet<u64>,
            holders: BTreeSet<u64>,
        },
        FoldStarted {
            demand: u64,
            id: u64,
            members: Vec<u64>,
            filter: FilterSnapshot,
        },
        /// A member already was the whole filter: the demand only let go of the others.
        FoldKept {
            demand: u64,
            survivor: u64,
            dropped: Vec<u64>,
        },
        FoldCompleted {
            demand: u64,
            id: u64,
            sources: BTreeSet<u64>,
        },
        /// The demand changed during the fold, so nothing moved.
        FoldAbandoned {
            demand: u64,
            id: u64,
        },
        FoldRefused {
            id: u64,
            sources: BTreeSet<u64>,
        },
        /// The demand holds several relay subscriptions and no fold started, for these reasons.
        /// `id` is the lowest subscription among them.
        FoldPutOff {
            demand: u64,
            id: u64,
            why: BTreeSet<Why>,
        },
    }

    /// A reason a fold did not start.
    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    pub(crate) enum Why {
        /// Subscription `id` has not answered `EOSE`: its backfill is pending.
        Backfill(u64),
        /// Subscription `id` is also referenced by the demands `with`, and a shared one is never
        /// folded.
        Shared { id: u64, with: BTreeSet<u64> },
        /// Subscription `id` is already being replaced by a fold.
        Running(u64),
        /// A fold's REQ replacing subscription `id` was refused; it waits for another `EOSE`.
        Refused(u64),
        /// Subscription `id` has several filters.
        SeveralFilters(u64),
        /// The demand's filters cannot be joined into one.
        Unjoinable,
        /// The demand's other subscriptions already serve all it asks for.
        Served,
    }
    impl Why {
        /// The subscription this is about, if one.
        pub(crate) fn id(&self) -> Option<u64> {
            match self {
                Self::Backfill(id)
                | Self::Running(id)
                | Self::Refused(id)
                | Self::SeveralFilters(id)
                | Self::Shared { id, .. } => Some(*id),
                Self::Unjoinable | Self::Served => None,
            }
        }
    }
}
