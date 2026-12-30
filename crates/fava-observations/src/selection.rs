use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::ObservationChange;
use fava_event_model::{EventChange, EventWithRelays};
use fava_primitives::{Event, EventId, FilterSnapshot, FilterTagMask, PreparedEvent, RelayUrl};

struct Candidate {
    event: Arc<Event>,
    replaced: bool,
}

/// Which filter set a selection holds. Only `Selection::next_generation` mints one, so routing
/// that carries a generation never computes it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Generation(usize);

/// What an observation holds: event IDs, never the events. `replaced` and `unsigned` are
/// subsets of `held`.
#[derive(Default)]
pub(super) struct Selection {
    generation: Generation,
    filters: Vec<Arc<FilterSnapshot>>,
    tag_mask: FilterTagMask,
    held: BTreeSet<EventId>,
    /// Held versions that a newer version replaced; only `ids` filters keep them.
    replaced: BTreeSet<EventId>,
    /// Held IDs whose event had no signature when this observation last saw it.
    unsigned: BTreeSet<EventId>,
    /// Held events confirmed by a relay this observation admits. Retained membership survives
    /// ordinary cache eviction and partial relay contributions from later arrivals.
    confirmed: BTreeSet<EventId>,
}
impl Selection {
    /// Held IDs the backfill does not contain: events the cache's limited read missed.
    pub fn missed(&self, backfill: &[EventWithRelays]) -> Vec<EventId> {
        let returned: BTreeSet<_> = backfill.iter().map(EventWithRelays::id).collect();
        self.held.difference(&returned).copied().collect()
    }
    /// Selects what the cache returned, which already applied limits and relay admission,
    /// together with the held events among `backfill`.
    pub fn backfilled(
        &self,
        generation: Generation,
        filters: Vec<Arc<FilterSnapshot>>,
        backfill: Vec<EventWithRelays>,
        admitted: Option<&BTreeSet<RelayUrl>>,
        held_event: impl Fn(&EventId) -> Option<Arc<Event>>,
    ) -> (Self, BTreeMap<EventId, Arc<Event>>) {
        let mut candidates = BTreeMap::<EventId, Candidate>::new();
        let mut confirmed = self.confirmed.clone();
        for record in backfill {
            if confirmed_admission(&record, admitted) {
                confirmed.insert(record.id());
            }
            candidates
                .entry(record.event.id)
                .or_insert_with(|| Candidate {
                    replaced: self.replaced.contains(&record.event.id),
                    event: record.event,
                });
        }
        // Held events the cache did not return (ephemeral, never stored) are rematched when some
        // holder still has them alive; otherwise they are dropped.
        for id in &self.held {
            if !candidates.contains_key(id)
                && let Some(event) = held_event(id)
            {
                candidates.insert(
                    *id,
                    Candidate {
                        event,
                        replaced: self.replaced.contains(id),
                    },
                );
            }
        }
        let tag_mask = FilterTagMask::from_filters(filters.iter().map(Arc::as_ref));
        let mut selected = Self {
            generation,
            filters,
            tag_mask,
            ..Default::default()
        };
        let mut events = BTreeMap::new();
        for candidate in candidates.into_values() {
            let event = candidate.event;
            let prepared = PreparedEvent::new_for_mask(&event, tag_mask);
            let matched = selected.filters.iter().any(|filter| {
                (!candidate.replaced || exact(filter, event.id)) && prepared.matches(filter)
            });
            if matched {
                selected.add(&event, candidate.replaced);
                if confirmed.contains(&event.id) {
                    selected.confirmed.insert(event.id);
                }
                events.insert(event.id, event);
            }
        }
        (selected, events)
    }
    /// Changes from `self` to `next`; `events` holds every event `next` selected.
    pub fn difference(
        &self,
        next: &Self,
        events: &BTreeMap<EventId, Arc<Event>>,
    ) -> ObservationChange {
        let mut change = ObservationChange::default();
        for id in &self.held {
            if !next.held.contains(id) {
                change.removed.push(*id);
            }
        }
        for id in &next.held {
            let event = &events[id];
            if !self.held.contains(id) || (self.unsigned.contains(id) && event.sig.is_some()) {
                change.added_or_updated.push(Arc::clone(event));
            }
        }
        change
    }
    pub fn generation(&self) -> Generation {
        self.generation
    }
    /// The generation of the selection that replaces this one.
    pub fn next_generation(&self) -> Generation {
        Generation(self.generation.0 + 1)
    }
    pub fn matching(&self, prepared: &PreparedEvent<'_>) -> Vec<usize> {
        self.filters
            .iter()
            .enumerate()
            .filter_map(|(slot, filter)| prepared.matches(filter).then_some(slot))
            .collect()
    }
    pub fn tag_mask(&self) -> FilterTagMask {
        self.tag_mask
    }
    pub fn memberships(&self) -> impl Iterator<Item = EventId> + '_ {
        self.held.iter().copied()
    }
    pub fn take_memberships(&mut self) -> Vec<EventId> {
        let held = std::mem::take(&mut self.held);
        self.replaced.clear();
        self.unsigned.clear();
        self.confirmed.clear();
        held.into_iter().collect()
    }
    pub fn contains(&self, id: &EventId) -> bool {
        self.held.contains(id)
    }
    pub fn apply(
        &mut self,
        change: &EventChange,
        slots: &[usize],
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> ObservationChange {
        let mut delta = ObservationChange::default();
        for id in &change.deletes {
            self.remove(*id, &mut delta);
        }
        for id in &change.replaces {
            self.replace(*id, &mut delta);
        }
        if let Some(record) = &change.event {
            let event = &record.event;
            let intentions = || Some(&change.intended_relays);
            let confirmed = confirmed_admission(record, admitted);
            if self.held.contains(&event.id) {
                if confirmed {
                    self.confirmed.insert(event.id);
                }
                if change.intended_relays_changed
                    && !self.confirmed.contains(&event.id)
                    && !record.admitted_by(admitted, intentions)
                {
                    self.remove(event.id, &mut delta);
                    return delta;
                }
                if event.sig.is_some() && self.unsigned.remove(&event.id) {
                    delta.added_or_updated.push(Arc::clone(event));
                }
                // A current version arriving again after a replacement (its replacement was
                // stopped) is held by every matching filter again, not only by exact ones.
                if !change.superseded && record.admitted_by(admitted, intentions) {
                    self.replaced.remove(&event.id);
                }
                return delta;
            }
            if record.admitted_by(admitted, intentions) {
                let slots: Vec<_> = slots
                    .iter()
                    .copied()
                    .filter(|slot| !change.superseded || exact(&self.filters[*slot], event.id))
                    .collect();
                if !slots.is_empty() {
                    self.add(event, change.superseded);
                    if confirmed {
                        self.confirmed.insert(event.id);
                    }
                    delta.added_or_updated.push(Arc::clone(event));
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
    fn replace(&mut self, id: EventId, delta: &mut ObservationChange) {
        if self.held.contains(&id) {
            if self.filters.iter().any(|filter| exact(filter, id)) {
                self.replaced.insert(id);
            } else {
                self.remove(id, delta);
            }
        }
    }
    fn remove(&mut self, id: EventId, delta: &mut ObservationChange) {
        if self.held.remove(&id) {
            self.replaced.remove(&id);
            self.unsigned.remove(&id);
            self.confirmed.remove(&id);
            delta.removed.push(id);
        }
    }
}
fn confirmed_admission(record: &EventWithRelays, admitted: Option<&BTreeSet<RelayUrl>>) -> bool {
    !record.relays.is_empty() && admitted.is_none_or(|relays| !record.relays.is_disjoint(relays))
}
fn exact(filter: &FilterSnapshot, id: EventId) -> bool {
    filter.ids.as_ref().is_some_and(|ids| ids.contains(&id))
}
