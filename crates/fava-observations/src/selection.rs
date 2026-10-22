use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_event_model::{
    DeletionTarget, Event, EventChange, EventRank, EventRecord, PreparedEvent, expired,
};
use fava_event_store::CacheRead;
use nostr::prelude::{Coordinate, EventId, Filter, RelayUrl, Timestamp};

type Position = (Reverse<Timestamp>, EventId);

struct Held {
    index: usize,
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
    order: BTreeSet<Position>,
    coordinates: BTreeMap<Coordinate, BTreeSet<EventId>>,
    events: Arc<[Arc<Event>]>,
    pending: BTreeMap<EventId, Arc<Event>>,
}

#[derive(Default)]
pub(super) struct Delta {
    pub touched: BTreeMap<EventId, Option<Coordinate>>,
    pub visible: bool,
}

impl Selection {
    pub fn backfilled(
        &self,
        filters: Vec<Arc<Filter>>,
        backfill: CacheRead,
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Self {
        let mut replaced = backfill.replaced;
        let mut candidates = BTreeMap::<EventId, Candidate>::new();
        for (id, held) in &self.held {
            candidates.insert(
                *id,
                Candidate {
                    event: Arc::clone(self.event(id)),
                    held: true,
                    backfill_admitted: false,
                },
            );
            if held.replaced {
                replaced.insert(*id);
            }
        }
        for record in backfill.records {
            let eligible = admits(&record, admitted);
            candidates
                .entry(record.id())
                .and_modify(|known| {
                    if known.event.sig.is_none() && record.event().sig.is_some() {
                        known.event = Arc::clone(record.event());
                    }
                    known.backfill_admitted |= eligible;
                })
                .or_insert_with(|| Candidate {
                    event: Arc::clone(record.event()),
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
        candidates.sort_by_key(|candidate| position(&candidate.event));
        let now = Timestamp::now();
        let mut delta = Delta::default();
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
                    if (is_replaced && !exact(filter, event.id)) || !prepared.matches(filter) {
                        return None;
                    }
                    let backfilled = candidate.backfill_admitted
                        && filter.limit.is_none_or(|limit| counts[slot] < limit);
                    if backfilled {
                        counts[slot] += 1;
                    }
                    (candidate.held || backfilled).then_some(slot)
                })
                .collect();
            selected.insert(&event, is_replaced, &slots, &mut delta);
        }
        selected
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
            .keys()
            .map(|id| (*id, self.event(id).coordinate()))
    }

    pub fn contains(&self, id: &EventId) -> bool {
        self.held.contains_key(id)
    }
    pub fn holds_coordinate(&self, coordinate: &Coordinate) -> bool {
        self.coordinates.contains_key(coordinate)
    }

    fn event(&self, id: &EventId) -> &Arc<Event> {
        self.pending
            .get(id)
            .unwrap_or_else(|| &self.events[self.held[id].index])
    }

    pub fn snapshot(&mut self) -> Arc<[Arc<Event>]> {
        let events: Arc<[Arc<Event>]> = self
            .order
            .iter()
            .map(|(_, id)| Arc::clone(self.event(id)))
            .collect();
        for (index, (_, id)) in self.order.iter().enumerate() {
            self.held.get_mut(id).unwrap().index = index;
        }
        self.pending.clear();
        self.events = Arc::clone(&events);
        events
    }

    pub fn reuse_snapshot(&mut self, events: Arc<[Arc<Event>]>) {
        self.events = events;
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
                    if self.held.contains_key(id) && self.event(id).pubkey == *author {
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
                        if self.event(&id).created_at <= *before {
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
            let event = record.event();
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
                    let rank = EventRank::of(self.event(&id));
                    if incoming.newer_than(rank) {
                        self.replace(id, &mut delta);
                    }
                    if rank.newer_than(incoming) {
                        replaced = true;
                    }
                }
            }
            if !change.removed.contains(&event.id)
                && !change.deletions.iter().any(|target| target.applies(event))
                && (self.held.contains_key(&event.id) || admits(record, admitted))
            {
                self.insert(event, replaced, slots, &mut delta);
            }
        }
        delta
    }

    fn insert(
        &mut self,
        event: &Arc<Event>,
        mut replaced: bool,
        slots: &[usize],
        delta: &mut Delta,
    ) {
        let id = event.id;
        if let Some(held) = self.held.get(&id) {
            replaced |= held.replaced;
            let signature = self.event(&id).sig.is_none() && event.sig.is_some();
            if !signature
                && slots.iter().all(|slot| {
                    held.filters.contains(slot) || (replaced && !exact(&self.filters[*slot], id))
                })
            {
                return;
            }
            if signature {
                self.pending.insert(id, Arc::clone(event));
                delta.visible = true;
            }
        }
        let slots: Vec<_> = slots
            .iter()
            .copied()
            .filter(|slot| !replaced || exact(&self.filters[*slot], id))
            .collect();
        if slots.is_empty() {
            return;
        }
        if !self.held.contains_key(&id) {
            delta.touched.insert(id, event.coordinate());
            delta.visible = true;
            if let Some(coordinate) = event.coordinate() {
                self.coordinates.entry(coordinate).or_default().insert(id);
            }
            self.order.insert(position(event));
            self.pending.insert(id, Arc::clone(event));
            self.held.insert(
                id,
                Held {
                    index: 0,
                    filters: Vec::new(),
                    replaced,
                },
            );
        }
        let held = self.held.get_mut(&id).unwrap();
        held.replaced |= replaced;
        for slot in slots {
            if !held.filters.contains(&slot) {
                held.filters.push(slot);
            }
        }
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
        if self.held.contains_key(&id) {
            let event = self.event(&id);
            let position = position(event);
            let coordinate = event.coordinate();
            self.held.remove(&id);
            self.pending.remove(&id);
            self.order.remove(&position);
            if let Some(coordinate) = &coordinate {
                let ids = self.coordinates.get_mut(coordinate).unwrap();
                ids.remove(&id);
                if ids.is_empty() {
                    self.coordinates.remove(coordinate);
                }
            }
            delta.touched.insert(id, coordinate);
            delta.visible = true;
        }
    }
}

fn admits(record: &EventRecord, admitted: Option<&BTreeSet<RelayUrl>>) -> bool {
    admitted.is_none_or(|relays| record.relays().keys().any(|relay| relays.contains(relay)))
}
fn exact(filter: &Filter, id: EventId) -> bool {
    filter.ids.as_ref().is_some_and(|ids| ids.contains(&id))
}
fn position(event: &Event) -> Position {
    (Reverse(event.created_at), event.id)
}
