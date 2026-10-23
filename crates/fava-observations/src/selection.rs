use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::ObservationChange;
use fava_event_model::{Event, EventChange, EventWithRelays, PreparedEvent};
use nostr::prelude::{EventId, Filter, RelayUrl};

struct Candidate {
    event: Arc<Event>,
    held: bool,
    replaced: bool,
    backfill_admitted: bool,
}

/// What an observation holds: event IDs, never the events. `replaced` and `unsigned` are
/// subsets of `held`.
#[derive(Default)]
pub(super) struct Selection {
    generation: usize,
    filters: Vec<Arc<Filter>>,
    held: BTreeSet<EventId>,
    /// Held versions that a newer version replaced; only `ids` filters keep them.
    replaced: BTreeSet<EventId>,
    /// Held IDs whose event had no signature when this observation last saw it.
    unsigned: BTreeSet<EventId>,
}
pub(super) struct Effect {
    pub change: ObservationChange,
    pub membership: Option<EventId>,
}
/// The common single-output path needs no container allocation.
#[derive(Default)]
pub(super) struct Delta {
    first: Option<Effect>,
    more: Vec<Effect>,
}
impl Delta {
    fn push(&mut self, change: ObservationChange, membership: Option<EventId>) {
        let effect = Effect { change, membership };
        if self.first.is_none() {
            self.first = Some(effect);
        } else {
            self.more.push(effect);
        }
    }
    pub fn effects(&self) -> impl Iterator<Item = &Effect> {
        self.first.iter().chain(&self.more)
    }
    pub fn into_changes(self) -> impl Iterator<Item = ObservationChange> {
        self.first
            .into_iter()
            .chain(self.more)
            .map(|effect| effect.change)
    }
}
impl Selection {
    pub fn backfilled(
        &self,
        filters: Vec<Arc<Filter>>,
        backfill: Vec<EventWithRelays>,
        admitted: Option<&BTreeSet<RelayUrl>>,
        held_event: impl Fn(&EventId) -> Option<Arc<Event>>,
    ) -> (Self, BTreeMap<EventId, Arc<Event>>) {
        let mut candidates = BTreeMap::<EventId, Candidate>::new();
        for record in backfill {
            let eligible = admits(&record, admitted);
            candidates
                .entry(record.event.id)
                .and_modify(|known| {
                    if known.event.sig.is_none() && record.event.sig.is_some() {
                        known.event = Arc::clone(&record.event);
                    }
                    known.backfill_admitted |= eligible;
                })
                .or_insert_with(|| Candidate {
                    held: self.held.contains(&record.event.id),
                    replaced: self.replaced.contains(&record.event.id),
                    event: record.event,
                    backfill_admitted: eligible,
                });
        }
        // Held events the source did not return (ephemeral or evicted) are rematched when some
        // holder still has them alive; otherwise they are dropped.
        for id in &self.held {
            if !candidates.contains_key(id)
                && let Some(event) = held_event(id)
            {
                candidates.insert(
                    *id,
                    Candidate {
                        event,
                        held: true,
                        replaced: self.replaced.contains(id),
                        backfill_admitted: false,
                    },
                );
            }
        }
        let mut selected = Self {
            generation: self.generation + 1,
            filters,
            ..Default::default()
        };
        let mut counts = vec![0; selected.filters.len()];
        let mut candidates: Vec<_> = candidates.into_values().collect();
        candidates
            .sort_by_key(|candidate| (Reverse(candidate.event.created_at), candidate.event.id));
        let mut events = BTreeMap::new();
        for candidate in candidates {
            let event = candidate.event;
            let is_replaced = candidate.replaced;
            let prepared = PreparedEvent::new(&event);
            let slots: Vec<_> = selected
                .filters
                .iter()
                .enumerate()
                .filter_map(|(slot, filter)| {
                    ((!is_replaced || exact(filter, event.id)) && prepared.matches(filter))
                        .then_some(slot)
                })
                .collect();
            let mut included = candidate.held && !slots.is_empty();
            for slot in &slots {
                if candidate.backfill_admitted
                    && selected.filters[*slot]
                        .limit
                        .is_none_or(|limit| counts[*slot] < limit)
                {
                    counts[*slot] += 1;
                    included = true;
                }
            }
            if included {
                selected.add(&event, is_replaced);
                events.insert(event.id, event);
            }
        }
        (selected, events)
    }
    /// Changes from `self` to `next`; `events` holds every event `next` selected.
    pub fn difference(&self, next: &Self, events: &BTreeMap<EventId, Arc<Event>>) -> Delta {
        let mut delta = Delta::default();
        for id in &self.held {
            if !next.held.contains(id) {
                delta.push(ObservationChange::Removed(*id), Some(*id));
            }
        }
        for id in &next.held {
            let event = &events[id];
            if !self.held.contains(id) {
                delta.push(
                    ObservationChange::AddedOrUpdated(Arc::clone(event)),
                    Some(*id),
                );
            } else if self.unsigned.contains(id) && event.sig.is_some() {
                delta.push(ObservationChange::AddedOrUpdated(Arc::clone(event)), None);
            }
        }
        delta
    }
    pub fn generation(&self) -> usize {
        self.generation
    }
    pub fn matching(&self, prepared: &PreparedEvent<'_>) -> Vec<usize> {
        self.filters
            .iter()
            .enumerate()
            .filter_map(|(slot, filter)| {
                #[cfg(test)]
                super::burst::work(|work| work.predicates += 1);
                prepared.matches(filter).then_some(slot)
            })
            .collect()
    }
    pub fn memberships(&self) -> impl Iterator<Item = EventId> + '_ {
        self.held.iter().copied()
    }
    pub fn contains(&self, id: &EventId) -> bool {
        self.held.contains(id)
    }
    #[cfg(test)]
    pub fn all_signed(&self) -> bool {
        self.unsigned.is_empty()
    }
    pub fn apply(
        &mut self,
        change: &EventChange,
        slots: &[usize],
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Delta {
        let mut delta = Delta::default();
        for id in &change.deletes {
            self.remove(*id, &mut delta);
        }
        for id in &change.replaces {
            self.replace(*id, &mut delta);
        }
        if let Some(record) = &change.event {
            let event = &record.event;
            if self.held.contains(&event.id) {
                if event.sig.is_some() && self.unsigned.remove(&event.id) {
                    delta.push(ObservationChange::AddedOrUpdated(Arc::clone(event)), None);
                }
                // A current version arriving again after a replacement (its replacement was
                // stopped) is held by every matching filter again, not only by exact ones.
                if !change.superseded && admits(record, admitted) {
                    self.replaced.remove(&event.id);
                }
                return delta;
            }
            if admits(record, admitted) {
                let slots: Vec<_> = slots
                    .iter()
                    .copied()
                    .filter(|slot| !change.superseded || exact(&self.filters[*slot], event.id))
                    .collect();
                if !slots.is_empty() {
                    self.add(event, change.superseded);
                    delta.push(
                        ObservationChange::AddedOrUpdated(Arc::clone(event)),
                        Some(event.id),
                    );
                }
            }
        }
        delta
    }
    fn add(&mut self, event: &Event, replaced: bool) {
        self.held.insert(event.id);
        if replaced {
            self.replaced.insert(event.id);
        }
        if event.sig.is_none() {
            self.unsigned.insert(event.id);
        }
    }
    fn replace(&mut self, id: EventId, delta: &mut Delta) {
        if self.held.contains(&id) {
            if self.filters.iter().any(|filter| exact(filter, id)) {
                self.replaced.insert(id);
            } else {
                self.remove(id, delta);
            }
        }
    }
    fn remove(&mut self, id: EventId, delta: &mut Delta) {
        if self.held.remove(&id) {
            self.replaced.remove(&id);
            self.unsigned.remove(&id);
            delta.push(ObservationChange::Removed(id), Some(id));
        }
    }
}
pub(super) fn admits(record: &EventWithRelays, admitted: Option<&BTreeSet<RelayUrl>>) -> bool {
    admitted.is_none_or(|relays| !record.relays.is_disjoint(relays))
}
fn exact(filter: &Filter, id: EventId) -> bool {
    filter.ids.as_ref().is_some_and(|ids| ids.contains(&id))
}
