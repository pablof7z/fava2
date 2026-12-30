//! Publication registry for one [`crate::Relay`].
//!
//! Owns pending events, waiting callers, ready-write queue, writer-boundary cancellation,
//! liveness counts, and AUTH parked-entry indexing.

use std::collections::{BTreeMap, BTreeSet};

use fava_live::Value;
use fava_primitives::{Event, EventId, PublicKey};
use tokio::sync::oneshot;

use crate::parked::{ActiveAccountSummary, ParkedIndex};
use crate::relay::{SendOutcome, SendProgress};

pub(crate) struct PendingAnswer {
    pub(crate) demand: u64,
    pub(crate) sender: oneshot::Sender<SendOutcome>,
    pub(crate) progress: Value<SendProgress>,
    pub(crate) active: bool,
    pub(crate) reply_on: Option<u64>,
}

struct PendingEntry {
    epoch: u64,
    event: Event,
    answers: Vec<PendingAnswer>,
    /// Connection where transport write succeeded; `0` if not yet succeeded on the current session.
    sent_on: u64,
    /// True while a transport write for this entry is in flight.
    in_flight: bool,
    /// Number of answers with `active == true`. `cancelled` iff `active_count == 0`.
    active_count: usize,
    account: Option<PublicKey>,
    waiting_auth: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SendTicket {
    pub(crate) event_id: EventId,
    pub(crate) epoch: u64,
}

pub(crate) struct StartedSend {
    pub(crate) event_id: EventId,
    pub(crate) epoch: u64,
    pub(crate) event: Event,
}

#[derive(Default)]
pub(crate) struct PendingSends {
    entries: BTreeMap<EventId, PendingEntry>,
    ready: BTreeSet<EventId>,
    cancelled: BTreeSet<EventId>,
    active_entries: usize,
    active_account_counts: BTreeMap<PublicKey, usize>,
    parked: ParkedIndex<EventId>,
    next_gen: u64,
}

impl PendingSends {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Whether any live (unreleased, undropped) publication exists, in O(1).
    pub(crate) fn has_active(&self) -> bool {
        self.active_entries > 0
    }

    /// Whether there are ready EVENT writes waiting for a writer pass.
    pub(crate) fn has_ready_work(&self) -> bool {
        !self.ready.is_empty()
    }

    /// Summary of active named accounts for proactive AUTH unanimity, in O(1).
    pub(crate) fn active_account_summary(&self) -> ActiveAccountSummary {
        ActiveAccountSummary::from_counts(&self.active_account_counts)
    }

    /// First eligible named parked send account, in O(1).
    pub(crate) fn first_eligible_parked_named(&self) -> Option<PublicKey> {
        self.parked.first_eligible_named()
    }

    /// Whether an eligible anonymous parked send exists, in O(1).
    pub(crate) fn has_eligible_parked_anonymous(&self) -> bool {
        self.parked.has_eligible_anonymous()
    }

    /// Removes the declined account's head from the parked index.
    pub(crate) fn on_auth_declined(&mut self, account: Option<PublicKey>) {
        self.parked.on_decline(account);
    }

    /// Enqueues a new send waiter for `event`, coalescing with an existing entry for `event.id`.
    pub(crate) fn enqueue(
        &mut self,
        event: Event,
        account: Option<PublicKey>,
        answer: PendingAnswer,
        connection: u64,
        account_eligible: impl Fn(Option<PublicKey>) -> bool,
    ) {
        let event_id = event.id;
        let is_new = !self.entries.contains_key(&event_id);
        if is_new {
            self.next_gen = self.next_gen.wrapping_add(1).max(1);
            let epoch = self.next_gen;
            self.entries.insert(
                event_id,
                PendingEntry {
                    epoch,
                    event,
                    answers: Vec::new(),
                    sent_on: 0,
                    in_flight: false,
                    active_count: 0,
                    account,
                    waiting_auth: None,
                },
            );
        }

        let entry = self.entries.get_mut(&event_id).expect("inserted entry");
        let was_active = entry.active_count > 0;
        let old_account = entry.account;

        entry.answers.retain(|answer| !answer.sender.is_closed());
        entry.active_count = entry.answers.iter().filter(|a| a.active).count();
        if entry.account.is_none() {
            entry.account = account;
        }
        entry.answers.push(answer);
        entry.active_count += 1;

        let new_account = entry.account;
        let is_parked = entry.waiting_auth.is_some();
        let ready_now = entry.sent_on != connection && !entry.in_flight && !is_parked;

        if !was_active {
            self.cancelled.remove(&event_id);
            self.active_entries += 1;
            if let Some(pk) = new_account {
                *self.active_account_counts.entry(pk).or_insert(0) += 1;
            }
        } else if old_account != new_account {
            if let Some(pk) = old_account {
                decrement_count(&mut self.active_account_counts, pk);
            }
            if let Some(pk) = new_account {
                *self.active_account_counts.entry(pk).or_insert(0) += 1;
            }
        }

        if is_parked {
            self.parked
                .upsert(event_id, new_account, true, account_eligible(new_account));
        } else if ready_now {
            self.ready.insert(event_id);
        }
    }

    /// Drops one `SendHandle` without calling `release`. Returns whether the relay task should wake.
    pub(crate) fn drop_handle(
        &mut self,
        event_id: EventId,
        demand: u64,
        account_eligible: impl Fn(Option<PublicKey>) -> bool,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(&event_id) else {
            return false;
        };
        let was_active = entry.active_count > 0;
        let account = entry.account;
        entry
            .answers
            .retain(|answer| answer.demand != demand && !answer.sender.is_closed());
        entry.active_count = entry.answers.iter().filter(|a| a.active).count();
        let now_active = entry.active_count > 0;
        let remove = entry.answers.is_empty() && entry.sent_on == 0;
        let is_parked = entry.waiting_auth.is_some();

        if was_active && !now_active {
            self.active_entries -= 1;
            if let Some(pk) = account {
                decrement_count(&mut self.active_account_counts, pk);
            }
            self.ready.remove(&event_id);
        }

        if remove {
            self.entries.remove(&event_id);
            self.cancelled.remove(&event_id);
            self.ready.remove(&event_id);
            self.parked.remove(event_id);
            return false;
        }

        if !now_active {
            self.cancelled.insert(event_id);
            if is_parked {
                self.parked
                    .upsert(event_id, account, false, account_eligible(account));
            }
        }
        true
    }

    /// Releases one `SendHandle`, keeping its answer channel only if a transport write already
    /// succeeded on the current connection (`sent_on != 0`).
    pub(crate) fn release(
        &mut self,
        event_id: EventId,
        demand: u64,
        account_eligible: impl Fn(Option<PublicKey>) -> bool,
    ) {
        let Some(entry) = self.entries.get_mut(&event_id) else {
            return;
        };
        let was_active = entry.active_count > 0;
        let account = entry.account;
        if let Some(answer) = entry
            .answers
            .iter_mut()
            .find(|answer| answer.demand == demand)
        {
            answer.active = false;
            answer.reply_on = (entry.sent_on != 0).then_some(entry.sent_on);
        }
        if entry.sent_on == 0 {
            entry.answers.retain(|answer| answer.demand != demand);
        }
        entry.active_count = entry.answers.iter().filter(|a| a.active).count();
        let now_active = entry.active_count > 0;
        let remove = entry.answers.is_empty();
        let is_parked = entry.waiting_auth.is_some();

        if was_active && !now_active {
            self.active_entries -= 1;
            if let Some(pk) = account {
                decrement_count(&mut self.active_account_counts, pk);
            }
            self.ready.remove(&event_id);
        }

        if remove {
            self.entries.remove(&event_id);
            self.cancelled.remove(&event_id);
            self.ready.remove(&event_id);
            self.parked.remove(event_id);
        } else if !now_active {
            self.cancelled.insert(event_id);
            if is_parked {
                self.parked
                    .upsert(event_id, account, false, account_eligible(account));
            }
        }
    }

    /// Removes all cancelled entries when disconnected (O(|cancelled|)).
    pub(crate) fn discard_cancelled(&mut self) {
        let cancelled = std::mem::take(&mut self.cancelled);
        for id in cancelled {
            self.entries.remove(&id);
            self.ready.remove(&id);
            self.parked.remove(id);
        }
    }

    /// Increments attempt count for every active waiter before a dial attempt.
    pub(crate) fn note_attempt(&self) {
        for entry in self.entries.values().filter(|e| e.active_count > 0) {
            for answer in entry.answers.iter().filter(|a| a.active) {
                let attempts = answer.progress.snapshot().attempts;
                let _ = answer.progress.set(SendProgress {
                    attempts: attempts + 1,
                });
            }
        }
    }

    /// Prepares the ready queue when a new connection opens.
    pub(crate) fn on_connect(&mut self, connection: u64) {
        self.ready.clear();
        for (&id, entry) in &self.entries {
            if entry.active_count > 0
                && entry.sent_on != connection
                && !entry.in_flight
                && entry.waiting_auth.is_none()
            {
                self.ready.insert(id);
            }
        }
    }

    /// Resets per-connection state when a session ends.
    pub(crate) fn on_disconnect(&mut self, connection: u64) {
        self.ready.clear();
        self.parked.clear();
        self.cancelled.clear();
        self.active_entries = 0;
        self.active_account_counts.clear();

        self.entries.retain(|&id, entry| {
            entry
                .answers
                .retain(|answer| answer.active || answer.reply_on != Some(connection));
            if entry.sent_on == connection {
                entry.sent_on = 0;
            }
            entry.in_flight = false;
            entry.waiting_auth = None;
            entry.active_count = entry.answers.iter().filter(|a| a.active).count();
            if entry.answers.is_empty() {
                return false;
            }
            if entry.active_count > 0 {
                self.active_entries += 1;
                if let Some(pk) = entry.account {
                    *self.active_account_counts.entry(pk).or_insert(0) += 1;
                }
            } else {
                self.cancelled.insert(id);
            }
            true
        });
    }

    /// Selects a finite batch of ready EVENT tickets in `EventId` order.
    pub(crate) fn select_pass(&mut self, connection: u64) -> Vec<SendTicket> {
        let ready = std::mem::take(&mut self.ready);
        let mut tickets = Vec::with_capacity(ready.len());
        for event_id in ready {
            if let Some(entry) = self.entries.get(&event_id)
                && entry.active_count > 0
                && entry.sent_on != connection
                && !entry.in_flight
                && entry.waiting_auth.is_none()
            {
                tickets.push(SendTicket {
                    event_id,
                    epoch: entry.epoch,
                });
            }
        }
        tickets
    }

    /// Revalidates and claims a single EVENT write immediately before awaiting transport.
    pub(crate) fn begin_send(
        &mut self,
        ticket: SendTicket,
        connection: u64,
    ) -> Option<StartedSend> {
        let entry = self.entries.get_mut(&ticket.event_id)?;
        if entry.epoch != ticket.epoch
            || entry.active_count == 0
            || entry.sent_on == connection
            || entry.in_flight
            || entry.waiting_auth.is_some()
        {
            return None;
        }
        entry.in_flight = true;
        Some(StartedSend {
            event_id: ticket.event_id,
            epoch: entry.epoch,
            event: entry.event.clone(),
        })
    }

    /// Records successful transport write completion for the same entry generation.
    pub(crate) fn finish_send(&mut self, started: StartedSend, connection: u64) {
        if let Some(entry) = self.entries.get_mut(&started.event_id)
            && entry.epoch == started.epoch
        {
            entry.in_flight = false;
            entry.sent_on = connection;
        }
    }

    /// Clears in-flight flag after a failed transport write.
    pub(crate) fn fail_send(&mut self, started: StartedSend) {
        if let Some(entry) = self.entries.get_mut(&started.event_id)
            && entry.epoch == started.epoch
        {
            entry.in_flight = false;
        }
    }

    /// Looks up the acting account for `event_id` if present.
    pub(crate) fn account_of(&self, event_id: &EventId) -> Option<Option<PublicKey>> {
        self.entries.get(event_id).map(|e| e.account)
    }

    /// Parks `event_id` on `auth-required:`.
    pub(crate) fn mark_waiting_auth(
        &mut self,
        event_id: EventId,
        message: String,
        eligible: bool,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(&event_id) else {
            return false;
        };
        entry.waiting_auth = Some(message);
        self.ready.remove(&event_id);
        let active = entry.active_count > 0;
        let account = entry.account;
        self.parked.upsert(event_id, account, active, eligible);
        true
    }

    /// Clears parked state on AUTH success; only entries with active waiters become ready to replay.
    pub(crate) fn on_auth_succeeded(&mut self) {
        let parked_ids = self.parked.take_all();
        for event_id in parked_ids {
            if let Some(entry) = self.entries.get_mut(&event_id) {
                entry.waiting_auth = None;
                entry.sent_on = 0;
                if entry.active_count > 0 && !entry.in_flight {
                    self.ready.insert(event_id);
                }
            }
        }
    }

    /// Refuses parked sends matching `account_filter` (visiting only that bucket).
    pub(crate) fn fail_waiting_auth(
        &mut self,
        account_filter: Option<Option<PublicKey>>,
        override_msg: Option<&str>,
    ) -> Vec<(Vec<PendingAnswer>, String)> {
        let matching_ids = self.parked.take_matching(account_filter);
        let mut refused = Vec::with_capacity(matching_ids.len());
        for event_id in matching_ids {
            if let Some(entry) = self.remove_entry(&event_id) {
                let stored = entry.waiting_auth.unwrap_or_default();
                let msg = override_msg.map(str::to_owned).unwrap_or(stored);
                refused.push((entry.answers, msg));
            }
        }
        refused
    }

    /// Settles `event_id` on an `OK` from the relay.
    pub(crate) fn take_ok(&mut self, event_id: &EventId) -> Option<(Event, Vec<PendingAnswer>)> {
        self.remove_entry(event_id)
            .map(|entry| (entry.event, entry.answers))
    }

    fn remove_entry(&mut self, event_id: &EventId) -> Option<PendingEntry> {
        let entry = self.entries.remove(event_id)?;
        self.ready.remove(event_id);
        self.cancelled.remove(event_id);
        self.parked.remove(*event_id);
        if entry.active_count > 0 {
            self.active_entries -= 1;
            if let Some(pk) = entry.account {
                decrement_count(&mut self.active_account_counts, pk);
            }
        }
        Some(entry)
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
