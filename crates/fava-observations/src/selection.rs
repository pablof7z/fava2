use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::ObservationChange;
use fava_event_model::{Event, EventChange, EventWithRelays, PreparedEvent};
use nostr::prelude::{EventId, Filter, RelayUrl};

struct Held {
    event: Arc<Event>,
    filters: Vec<usize>,
    replaced: bool,
}
struct Candidate {
    event: Arc<Event>,
    held: bool,
    replaced: bool,
    backfill_admitted: bool,
}

#[derive(Default)]
pub(super) struct Selection {
    generation: usize,
    filters: Vec<Arc<Filter>>,
    held: BTreeMap<EventId, Held>,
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
    ) -> Self {
        let mut candidates = BTreeMap::<EventId, Candidate>::new();
        for (id, held) in &self.held {
            candidates.insert(
                *id,
                Candidate {
                    event: Arc::clone(&held.event),
                    held: true,
                    replaced: held.replaced,
                    backfill_admitted: false,
                },
            );
        }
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
                .or_insert(Candidate {
                    event: record.event,
                    held: false,
                    replaced: false,
                    backfill_admitted: eligible,
                });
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
                selected.add(event, is_replaced, slots);
            }
        }
        selected
    }
    pub fn difference(&self, next: &Self) -> Delta {
        let mut delta = Delta::default();
        for id in self.held.keys() {
            if !next.held.contains_key(id) {
                delta.push(ObservationChange::Removed(*id), Some(*id));
            }
        }
        for (id, held) in &next.held {
            match self.held.get(id) {
                None => delta.push(
                    ObservationChange::AddedOrUpdated(Arc::clone(&held.event)),
                    Some(*id),
                ),
                Some(previous) if previous.event.sig.is_none() && held.event.sig.is_some() => delta
                    .push(
                        ObservationChange::AddedOrUpdated(Arc::clone(&held.event)),
                        None,
                    ),
                _ => {}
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
        self.held.keys().copied()
    }
    pub fn contains(&self, id: &EventId) -> bool {
        self.held.contains_key(id)
    }
    pub fn into_events(self) -> Vec<Arc<Event>> {
        let mut events: Vec<_> = self.held.into_values().map(|held| held.event).collect();
        events.sort_by_key(|event| (Reverse(event.created_at), event.id));
        events
    }
    #[cfg(test)]
    pub fn events(&self) -> impl Iterator<Item = &Arc<Event>> {
        self.held.values().map(|held| &held.event)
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
            if let Some(held) = self.held.get_mut(&event.id) {
                if held.event.sig.is_none() && event.sig.is_some() {
                    held.event = Arc::clone(event);
                    delta.push(ObservationChange::AddedOrUpdated(Arc::clone(event)), None);
                }
                // A current version arriving again after a replacement (its replacement was
                // stopped) is held by every matching slot again, not only by its exact ones.
                if held.replaced && !change.superseded && admits(record, admitted) {
                    held.replaced = false;
                    for slot in slots {
                        if !held.filters.contains(slot) {
                            held.filters.push(*slot);
                        }
                    }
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
                    self.add(Arc::clone(event), change.superseded, slots);
                    delta.push(
                        ObservationChange::AddedOrUpdated(Arc::clone(event)),
                        Some(event.id),
                    );
                }
            }
        }
        delta
    }
    fn add(&mut self, event: Arc<Event>, replaced: bool, filters: Vec<usize>) {
        self.held.insert(
            event.id,
            Held {
                event,
                filters,
                replaced,
            },
        );
    }
    fn replace(&mut self, id: EventId, delta: &mut Delta) {
        if let Some(held) = self.held.get_mut(&id) {
            held.replaced = true;
            held.filters.retain(|slot| exact(&self.filters[*slot], id));
            if held.filters.is_empty() {
                self.remove(id, delta);
            }
        }
    }
    fn remove(&mut self, id: EventId, delta: &mut Delta) {
        if self.held.remove(&id).is_some() {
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
