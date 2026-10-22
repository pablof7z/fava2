use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::ObservationChange;
use fava_event_model::{
    DeletionTarget, Event, EventChange, EventRank, EventWithRelays, PreparedEvent, expired,
};
use fava_events::QueryResult;
use nostr::prelude::{Coordinate, EventId, Filter, RelayUrl, Timestamp};

struct Held {
    event: Arc<Event>,
    filters: Vec<usize>,
    replaced: bool,
}
struct Candidate {
    event: Arc<Event>,
    held: bool,
    backfill_admitted: bool,
}

#[derive(Default)]
pub(super) struct Selection {
    generation: usize,
    filters: Vec<Arc<Filter>>,
    held: BTreeMap<EventId, Held>,
    coordinates: BTreeMap<Coordinate, BTreeSet<EventId>>,
}
pub(super) struct Effect {
    pub change: ObservationChange,
    pub membership: Option<(EventId, Option<Coordinate>)>,
}
/// The common single-output path needs no container allocation.
#[derive(Default)]
pub(super) struct Delta {
    first: Option<Effect>,
    more: Vec<Effect>,
}
impl Delta {
    fn push(
        &mut self,
        change: ObservationChange,
        membership: Option<(EventId, Option<Coordinate>)>,
    ) {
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
        backfill: QueryResult,
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Self {
        let mut replaced = backfill.replaced;
        let mut candidates = BTreeMap::<EventId, Candidate>::new();
        for (id, held) in &self.held {
            candidates.insert(
                *id,
                Candidate {
                    event: Arc::clone(&held.event),
                    held: true,
                    backfill_admitted: false,
                },
            );
            if held.replaced {
                replaced.insert(*id);
            }
        }
        for record in backfill.events {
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
                    backfill_admitted: eligible,
                });
        }
        let mut latest = BTreeMap::<Coordinate, EventRank>::new();
        for candidate in candidates.values() {
            if let Some(coordinate) = candidate.event.coordinate() {
                let rank = EventRank::of(&candidate.event);
                latest
                    .entry(coordinate)
                    .and_modify(|known| {
                        if rank.newer_than(*known) {
                            *known = rank;
                        }
                    })
                    .or_insert(rank);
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
        let now = Timestamp::now();
        for candidate in candidates {
            let event = candidate.event;
            if backfill.removed.contains(&event.id) || expired(&event, now) {
                continue;
            }
            let is_replaced = replaced.contains(&event.id)
                || event.coordinate().is_some_and(|coordinate| {
                    latest[&coordinate].newer_than(EventRank::of(&event))
                });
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
        for (id, held) in &self.held {
            if !next.held.contains_key(id) {
                delta.push(
                    ObservationChange::Removed(*id),
                    Some((*id, held.event.coordinate())),
                );
            }
        }
        for (id, held) in &next.held {
            match self.held.get(id) {
                None => delta.push(
                    ObservationChange::AddedOrUpdated(Arc::clone(&held.event)),
                    Some((*id, held.event.coordinate())),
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
    pub fn memberships(&self) -> impl Iterator<Item = (EventId, Option<Coordinate>)> + '_ {
        self.held
            .iter()
            .map(|(id, held)| (*id, held.event.coordinate()))
    }
    pub fn contains(&self, id: &EventId) -> bool {
        self.held.contains_key(id)
    }
    pub fn holds_coordinate(&self, coordinate: &Coordinate) -> bool {
        self.coordinates.contains_key(coordinate)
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
        for id in &change.removed {
            self.remove(*id, &mut delta);
        }
        for target in &change.deletions {
            match target {
                DeletionTarget::Id { id, author } => {
                    if self
                        .held
                        .get(id)
                        .is_some_and(|held| held.event.pubkey == *author)
                    {
                        self.remove(*id, &mut delta);
                    }
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    let ids = self
                        .coordinates
                        .get(coordinate)
                        .cloned()
                        .unwrap_or_default();
                    for id in ids {
                        #[cfg(test)]
                        super::burst::work(|work| work.held_checks += 1);
                        if self.held[&id].event.created_at <= *before {
                            self.remove(id, &mut delta);
                        }
                    }
                }
            }
        }
        for id in &change.replaced {
            self.replace(*id, &mut delta);
        }
        if let Some(record) = &change.event {
            let event = &record.event;
            if change.removed.contains(&event.id)
                || change.deletions.iter().any(|target| target.applies(event))
            {
                return delta;
            }
            if let Some(held) = self.held.get_mut(&event.id) {
                if held.event.sig.is_none() && event.sig.is_some() {
                    held.event = Arc::clone(event);
                    delta.push(ObservationChange::AddedOrUpdated(Arc::clone(event)), None);
                }
                return delta;
            }
            let mut replaced = change.replaced.contains(&event.id);
            if let Some(coordinate) = event.coordinate() {
                let incoming = EventRank::of(event);
                for id in self
                    .coordinates
                    .get(&coordinate)
                    .cloned()
                    .unwrap_or_default()
                {
                    #[cfg(test)]
                    super::burst::work(|work| work.held_checks += 1);
                    let rank = EventRank::of(&self.held[&id].event);
                    if incoming.newer_than(rank) {
                        self.replace(id, &mut delta);
                    }
                    if rank.newer_than(incoming) {
                        replaced = true;
                    }
                }
            }
            if admits(record, admitted) {
                let slots: Vec<_> = slots
                    .iter()
                    .copied()
                    .filter(|slot| !replaced || exact(&self.filters[*slot], event.id))
                    .collect();
                if !slots.is_empty() {
                    self.add(Arc::clone(event), replaced, slots);
                    delta.push(
                        ObservationChange::AddedOrUpdated(Arc::clone(event)),
                        Some((event.id, event.coordinate())),
                    );
                }
            }
        }
        delta
    }
    fn add(&mut self, event: Arc<Event>, replaced: bool, filters: Vec<usize>) {
        if let Some(coordinate) = event.coordinate() {
            self.coordinates
                .entry(coordinate)
                .or_default()
                .insert(event.id);
        }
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
        if let Some(held) = self.held.remove(&id) {
            let coordinate = held.event.coordinate();
            if let Some(coordinate) = &coordinate {
                let ids = self.coordinates.get_mut(coordinate).unwrap();
                ids.remove(&id);
                if ids.is_empty() {
                    self.coordinates.remove(coordinate);
                }
            }
            delta.push(ObservationChange::Removed(id), Some((id, coordinate)));
        }
    }
}
pub(super) fn admits(record: &EventWithRelays, admitted: Option<&BTreeSet<RelayUrl>>) -> bool {
    admitted.is_none_or(|relays| !record.relays.is_disjoint(relays))
}
fn exact(filter: &Filter, id: EventId) -> bool {
    filter.ids.as_ref().is_some_and(|ids| ids.contains(&id))
}
