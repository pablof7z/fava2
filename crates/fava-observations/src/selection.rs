use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_event_model::{
    DeletionTarget, EventChange, EventRank, EventRecord, PreparedEvent, expired, merge_record,
};
use fava_event_store::CacheRead;
use nostr::prelude::{Coordinate, EventId, Filter, RelayUrl, Timestamp};

type Position = (Reverse<Timestamp>, EventId);

struct FilterState {
    filter: Arc<Filter>,
    selected: BTreeSet<Position>,
}

struct Held {
    index: usize,
    filters: Vec<usize>,
    replaced: bool,
}

#[derive(Default)]
pub(super) struct Selection {
    generation: usize,
    filters: Vec<FilterState>,
    held: BTreeMap<EventId, Held>,
    order: BTreeSet<Position>,
    coordinates: BTreeMap<Coordinate, BTreeSet<EventId>>,
    records: Arc<[EventRecord]>,
    pending: BTreeMap<EventId, EventRecord>,
}

#[derive(Default)]
pub(super) struct Delta {
    pub touched: BTreeMap<EventId, Option<Coordinate>>,
    pub visible: bool,
}

impl Selection {
    pub fn seeded(
        &self,
        filters: Vec<Arc<Filter>>,
        seed: CacheRead,
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Self {
        let mut replaced = seed.replaced;
        let mut records = BTreeMap::<EventId, EventRecord>::new();
        for (id, held) in &self.held {
            records.insert(*id, self.record(id).clone());
            if held.replaced {
                replaced.insert(*id);
            }
        }
        for record in seed.records {
            records
                .entry(record.id())
                .and_modify(|held| merge_record(held, &record))
                .or_insert(record);
        }
        let mut latest = BTreeMap::<Coordinate, EventRank>::new();
        for record in records.values() {
            if let Some(coordinate) = record.event().coordinate() {
                let rank = EventRank::of(record.event());
                latest
                    .entry(coordinate)
                    .and_modify(|held| {
                        if rank.newer_than(*held) {
                            *held = rank;
                        }
                    })
                    .or_insert(rank);
            }
        }
        let mut selected = Self {
            generation: self.generation + 1,
            filters: filters
                .into_iter()
                .map(|filter| FilterState {
                    filter,
                    selected: BTreeSet::new(),
                })
                .collect(),
            ..Default::default()
        };
        let mut delta = Delta::default();
        let now = Timestamp::now();
        for record in records.into_values() {
            if seed.removed.contains(&record.id()) || expired(record.event(), now) {
                continue;
            }
            let is_replaced = replaced.contains(&record.id())
                || record.event().coordinate().is_some_and(|coordinate| {
                    latest[&coordinate].newer_than(EventRank::of(record.event()))
                });
            let prepared = PreparedEvent::new(record.event());
            let slots: Vec<_> = selected
                .filters
                .iter()
                .enumerate()
                .filter_map(|(slot, state)| prepared.matches(&state.filter).then_some(slot))
                .collect();
            selected.insert(&record, is_replaced, &slots, admitted, &mut delta);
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
            .filter_map(|(slot, state)| {
                #[cfg(test)]
                super::burst::work(|work| work.predicates += 1);
                prepared.matches(&state.filter).then_some(slot)
            })
            .collect()
    }

    pub fn memberships(&self) -> impl Iterator<Item = (EventId, Option<Coordinate>)> + '_ {
        self.held
            .keys()
            .map(|id| (*id, self.record(id).event().coordinate()))
    }

    pub fn contains(&self, id: &EventId) -> bool {
        self.held.contains_key(id)
    }
    pub fn holds_coordinate(&self, coordinate: &Coordinate) -> bool {
        self.coordinates.contains_key(coordinate)
    }

    fn record(&self, id: &EventId) -> &EventRecord {
        self.pending
            .get(id)
            .unwrap_or_else(|| &self.records[self.held[id].index])
    }

    pub fn snapshot(&mut self) -> Arc<[EventRecord]> {
        let records: Arc<[EventRecord]> = self
            .order
            .iter()
            .map(|(_, id)| self.record(id).clone())
            .collect();
        for (index, (_, id)) in self.order.iter().enumerate() {
            self.held.get_mut(id).unwrap().index = index;
        }
        self.pending.clear();
        self.records = Arc::clone(&records);
        records
    }

    pub fn reuse_snapshot(&mut self, records: Arc<[EventRecord]>) {
        self.records = records;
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
                    if self.held.contains_key(id) && self.record(id).event().pubkey == *author {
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
                        if self.record(&id).event().created_at <= *before {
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
            let mut replaced = change.replaced.contains(&record.id());
            if let Some(coordinate) = record.event().coordinate() {
                let incoming = EventRank::of(record.event());
                for id in self
                    .coordinates
                    .get(&coordinate)
                    .cloned()
                    .unwrap_or_default()
                {
                    #[cfg(test)]
                    super::burst::work(|work| work.held_checks += 1);
                    let rank = EventRank::of(self.record(&id).event());
                    if incoming.newer_than(rank) {
                        self.replace(id, &mut delta);
                    }
                    if rank.newer_than(incoming) {
                        replaced = true;
                    }
                }
            }
            if !change.removed.contains(&record.id())
                && !change
                    .deletions
                    .iter()
                    .any(|target| target.applies(record.event()))
            {
                self.insert(record, replaced, slots, admitted, &mut delta);
            }
        }
        delta
    }

    fn insert(
        &mut self,
        record: &EventRecord,
        mut replaced: bool,
        slots: &[usize],
        admitted: Option<&BTreeSet<RelayUrl>>,
        delta: &mut Delta,
    ) {
        let id = record.id();
        if let Some(held) = self.held.get(&id) {
            replaced |= held.replaced;
            let known = self.record(&id);
            let changed = (known.event().sig.is_none() && record.event().sig.is_some())
                || record
                    .relays()
                    .iter()
                    .any(|(relay, at)| known.relays().get(relay).is_none_or(|known| at > known));
            if !changed
                && slots.iter().all(|slot| {
                    held.filters.contains(slot)
                        || (replaced && !exact(&self.filters[*slot].filter, record.id()))
                })
            {
                return;
            }
            if changed {
                let mut merged = known.clone();
                merge_record(&mut merged, record);
                self.pending.insert(id, merged);
                delta.visible = true;
            }
        }
        // Admission uses the accumulated associations, including earlier arrivals.
        let current = if self.held.contains_key(&id) {
            self.record(&id)
        } else {
            record
        };
        if admitted
            .is_some_and(|relays| !current.relays().keys().any(|relay| relays.contains(relay)))
        {
            return;
        }
        let position = position(current);
        let slots: Vec<_> = slots
            .iter()
            .copied()
            .filter(|slot| {
                let state = &self.filters[*slot];
                (!replaced || exact(&state.filter, record.id()))
                    && state.filter.limit != Some(0)
                    && (state.selected.contains(&position)
                        || state
                            .filter
                            .limit
                            .is_none_or(|limit| state.selected.len() < limit)
                        || state.selected.last().is_some_and(|last| position < *last))
            })
            .collect();
        if slots.is_empty() {
            return;
        }
        if !self.held.contains_key(&record.id()) {
            delta
                .touched
                .insert(record.id(), record.event().coordinate());
            delta.visible = true;
            if let Some(coordinate) = record.event().coordinate() {
                self.coordinates
                    .entry(coordinate)
                    .or_default()
                    .insert(record.id());
            }
            self.order.insert(position);
            self.pending.insert(id, record.clone());
            self.held.insert(
                id,
                Held {
                    index: 0,
                    filters: Vec::new(),
                    replaced,
                },
            );
        }
        let id = position.1;
        for slot in slots {
            self.filters[slot].selected.insert(position);
            let memberships = &mut self.held.get_mut(&id).unwrap().filters;
            if !memberships.contains(&slot) {
                memberships.push(slot);
            }
            if let Some(limit) = self.filters[slot].filter.limit
                && self.filters[slot].selected.len() > limit
            {
                let evicted = self.filters[slot].selected.last().unwrap().1;
                self.remove_filter(evicted, slot, delta);
            }
        }
    }

    fn replace(&mut self, id: EventId, delta: &mut Delta) {
        if let Some(held) = self.held.get_mut(&id) {
            held.replaced = true;
            let slots: Vec<_> = held
                .filters
                .iter()
                .copied()
                .filter(|slot| !exact(&self.filters[*slot].filter, id))
                .collect();
            for slot in slots {
                self.remove_filter(id, slot, delta);
            }
        }
    }

    fn remove_filter(&mut self, id: EventId, slot: usize, delta: &mut Delta) {
        let position = self.held.get(&id).map(|_| position(self.record(&id)));
        if let Some(held) = self.held.get_mut(&id) {
            self.filters[slot].selected.remove(&position.unwrap());
            held.filters.retain(|member| *member != slot);
            if held.filters.is_empty() {
                self.remove(id, delta);
            }
        }
    }

    fn remove(&mut self, id: EventId, delta: &mut Delta) {
        if self.held.contains_key(&id) {
            let record = self.record(&id);
            let position = position(record);
            let coordinate = record.event().coordinate();
            let held = self.held.remove(&id).unwrap();
            self.pending.remove(&id);
            for slot in held.filters {
                self.filters[slot].selected.remove(&position);
            }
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

fn exact(filter: &Filter, id: EventId) -> bool {
    filter.ids.as_ref().is_some_and(|ids| ids.contains(&id))
}
fn position(record: &EventRecord) -> Position {
    (Reverse(record.event().created_at), record.id())
}
