//! The one event level: what the accepted-events owner and the publications
//! owner hold, merged, filtered by deletions, replacement, expiry and source
//! policy, and selected by each filter's limit.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava_event_model::{Clock, deletes};
use fava_events::{Change, EventRecord, Source};
use fava_publications::Publications;
use imbl::OrdMap;
use nostr::prelude::{Event, EventId, Filter, Kind, PublicKey, RelayUrl, Timestamp};
use tokio::sync::watch;

use crate::results::Item;

#[derive(Clone)]
pub(crate) struct PublicationLevel {
    pub(crate) revision: u64,
    pub(crate) records: OrdMap<EventId, EventRecord>,
    pub(crate) destinations: OrdMap<EventId, BTreeSet<RelayUrl>>,
}

impl PublicationLevel {
    pub(crate) fn admits(&self, record: &EventRecord, sources: Option<&BTreeSet<Source>>) -> bool {
        sources.is_none_or(|allowed| {
            record
                .sources()
                .iter()
                .any(|source| allowed.contains(source))
                || self
                    .destinations
                    .get(&record.event().id)
                    .is_some_and(|relays| {
                        relays
                            .iter()
                            .any(|relay| allowed.contains(&Source::Relay(relay.clone())))
                    })
        })
    }
}

pub(crate) trait PublicationEvents: Send + Sync {
    fn current(&self) -> PublicationLevel;
    fn changes(&self) -> watch::Receiver<u64>;
}

pub(crate) struct PublicationOwner(pub(crate) Publications);

impl PublicationEvents for PublicationOwner {
    fn current(&self) -> PublicationLevel {
        let snapshot = self.0.current();
        let mut records = OrdMap::new();
        let mut destinations: OrdMap<EventId, BTreeSet<RelayUrl>> = OrdMap::new();
        for publication in snapshot.publications() {
            let event = publication.event();
            records
                .entry(event.id)
                .or_insert_with(|| EventRecord::new(Arc::new(event.clone()), [Source::Local]));
            destinations
                .entry(event.id)
                .or_default()
                .extend(publication.destinations().cloned());
        }
        PublicationLevel {
            revision: snapshot.revision(),
            records,
            destinations,
        }
    }

    fn changes(&self) -> watch::Receiver<u64> {
        self.0.subscribe_changes()
    }
}

pub(crate) trait LevelClock: Send + Sync {
    fn now(&self) -> Timestamp;
    fn wait_until(&self, deadline: Timestamp)
    -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

pub(crate) struct ClockOwner<C: Clock>(pub(crate) C);

impl<C: Clock> LevelClock for ClockOwner<C> {
    fn now(&self) -> Timestamp {
        self.0.now()
    }

    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.0.wait_until(deadline)
    }
}

pub(crate) fn filters_without_limits(filters: &[Filter]) -> Vec<Filter> {
    filters
        .iter()
        .cloned()
        .map(|mut filter| {
            filter.limit = None;
            filter
        })
        .collect()
}

fn coordinate(event: &Event) -> Option<(PublicKey, Kind, String)> {
    if event.kind.is_replaceable() {
        Some((event.pubkey, event.kind, String::new()))
    } else if event.kind.is_addressable() {
        Some((
            event.pubkey,
            event.kind,
            event.tags.identifier().unwrap_or_default().to_owned(),
        ))
    } else {
        None
    }
}

pub(crate) fn support_filters(publications: &OrdMap<EventId, EventRecord>) -> Vec<Filter> {
    let mut filters = Vec::new();
    for record in publications.values() {
        let event = record.event();
        filters.push(Filter::new().id(event.id));
        if let Some(coordinate) = event.coordinate() {
            filters.push(Filter::from(coordinate));
        }
        filters.push(Filter::new().author(event.pubkey).kind(Kind::EventDeletion));
    }
    filters
}

fn merge_sources(event: Arc<Event>, records: impl IntoIterator<Item = EventRecord>) -> EventRecord {
    let mut sources = BTreeSet::new();
    for record in records {
        sources.extend(record.sources().iter().cloned());
    }
    EventRecord::new(event, sources)
}

type CoordinateKey = (PublicKey, Kind, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EventRank {
    created_at: Reverse<Timestamp>,
    id: EventId,
}

impl EventRank {
    pub(crate) fn of(event: &Event) -> Self {
        Self {
            created_at: Reverse(event.created_at),
            id: event.id,
        }
    }
}

struct FilterSelection {
    filter: Filter,
    selected: BTreeSet<EventRank>,
    waiting: BTreeSet<EventRank>,
    ranks: BTreeMap<EventId, EventRank>,
}

impl FilterSelection {
    fn new(filter: Filter) -> Self {
        Self {
            filter,
            selected: BTreeSet::new(),
            waiting: BTreeSet::new(),
            ranks: BTreeMap::new(),
        }
    }

    fn remove(&mut self, id: EventId) -> Vec<(EventId, bool)> {
        let Some(rank) = self.ranks.remove(&id) else {
            return Vec::new();
        };
        if self.waiting.remove(&rank) {
            return Vec::new();
        }
        if !self.selected.remove(&rank) {
            return Vec::new();
        }
        let mut changes = vec![(id, false)];
        if let Some(next) = self.waiting.pop_first() {
            self.selected.insert(next);
            changes.push((next.id, true));
        }
        changes
    }

    fn insert(&mut self, record: &EventRecord) -> Vec<(EventId, bool)> {
        if !self.filter.match_event(record.event(), Default::default()) {
            return Vec::new();
        }
        let rank = EventRank::of(record.event());
        self.ranks.insert(rank.id, rank);
        let Some(limit) = self.filter.limit else {
            self.selected.insert(rank);
            return vec![(rank.id, true)];
        };
        if self.selected.len() < limit {
            self.selected.insert(rank);
            return vec![(rank.id, true)];
        }
        let Some(worst) = self.selected.last().copied() else {
            self.waiting.insert(rank);
            return Vec::new();
        };
        if rank < worst {
            self.selected.remove(&worst);
            self.waiting.insert(worst);
            self.selected.insert(rank);
            vec![(worst.id, false), (rank.id, true)]
        } else {
            self.waiting.insert(rank);
            Vec::new()
        }
    }
}

pub(crate) struct LevelIndex {
    sources: Option<BTreeSet<Source>>,
    merged: BTreeMap<EventId, EventRecord>,
    eligible: BTreeMap<EventId, EventRecord>,
    output_ids: BTreeSet<EventId>,
    coordinate_members: BTreeMap<CoordinateKey, BTreeSet<EventRank>>,
    coordinate_winners: BTreeMap<CoordinateKey, EventId>,
    deletions_by_id: BTreeMap<EventId, BTreeSet<EventId>>,
    deletions_by_coordinate: BTreeMap<CoordinateKey, BTreeSet<EventId>>,
    expiration_by_id: BTreeMap<EventId, Timestamp>,
    expirations: BTreeMap<Timestamp, BTreeSet<EventId>>,
    visible: BTreeMap<EventId, EventRecord>,
    filters: Vec<FilterSelection>,
    selection_counts: BTreeMap<EventId, usize>,
    pub(crate) shown: OrdMap<EventId, EventRecord>,
}

impl LevelIndex {
    pub(crate) fn new(
        caller: &OrdMap<EventId, EventRecord>,
        support: &OrdMap<EventId, EventRecord>,
        publications: &PublicationLevel,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
        now: Timestamp,
    ) -> Self {
        let mut level = Self {
            sources: sources.cloned(),
            merged: BTreeMap::new(),
            eligible: BTreeMap::new(),
            output_ids: caller
                .keys()
                .chain(publications.records.keys())
                .copied()
                .collect(),
            coordinate_members: BTreeMap::new(),
            coordinate_winners: BTreeMap::new(),
            deletions_by_id: BTreeMap::new(),
            deletions_by_coordinate: BTreeMap::new(),
            expiration_by_id: BTreeMap::new(),
            expirations: BTreeMap::new(),
            visible: BTreeMap::new(),
            filters: filters.iter().cloned().map(FilterSelection::new).collect(),
            selection_counts: BTreeMap::new(),
            shown: OrdMap::new(),
        };
        let ids: BTreeSet<_> = caller
            .keys()
            .chain(support.keys())
            .chain(publications.records.keys())
            .copied()
            .collect();
        for id in ids {
            if let Some(record) = merged_record(id, caller, support, &publications.records) {
                level.install_merged(record, publications, now);
            }
        }
        let coordinates: Vec<_> = level.coordinate_members.keys().cloned().collect();
        for coordinate in coordinates {
            level.recompute_coordinate_winner(&coordinate);
        }
        for id in level.output_ids.clone() {
            if let Some(record) = level.visible_record(id) {
                level.visible.insert(id, record);
            }
        }
        let visible: Vec<_> = level.visible.values().cloned().collect();
        for record in visible {
            for index in 0..level.filters.len() {
                let changes = level.filters[index].insert(&record);
                level.apply_selection_changes(changes);
            }
        }
        for (id, count) in &level.selection_counts {
            if *count != 0
                && let Some(record) = level.visible.get(id)
            {
                level.shown.insert(*id, record.clone());
            }
        }
        level
    }

    pub(crate) fn apply(
        &mut self,
        caller: &OrdMap<EventId, EventRecord>,
        support: &OrdMap<EventId, EventRecord>,
        publications: &PublicationLevel,
        changes: &[Change],
        now: Timestamp,
    ) -> (Vec<Item>, usize, usize, usize) {
        let mut ids: BTreeSet<_> = changes
            .iter()
            .map(|change| match change {
                Change::Added(record) => record.event().id,
                Change::Removed(id) => *id,
            })
            .collect();
        let expired = self.expired_ids(now);
        let expired_count = expired.len();
        ids.extend(expired);
        if ids.is_empty() {
            return (Vec::new(), 0, 0, 0);
        }

        let before = self.shown.clone();
        let mut affected = BTreeSet::new();
        let mut affected_coordinates = BTreeSet::new();
        for id in &ids {
            if let Some(record) = self.eligible.get(id).cloned() {
                self.add_impacts(&record, &mut affected, &mut affected_coordinates);
            } else {
                affected.insert(*id);
            }
        }
        for coordinate in &affected_coordinates {
            if let Some(winner) = self.coordinate_winners.get(coordinate) {
                affected.insert(*winner);
            }
        }

        for id in &ids {
            self.remove_record(*id);
        }
        for id in &ids {
            self.output_ids.remove(id);
            if caller.contains_key(id) || publications.records.contains_key(id) {
                self.output_ids.insert(*id);
            }
            if let Some(record) = merged_record(*id, caller, support, &publications.records) {
                self.install_merged(record, publications, now);
            }
        }

        for id in &ids {
            if let Some(record) = self.eligible.get(id).cloned() {
                self.add_impacts(&record, &mut affected, &mut affected_coordinates);
            } else {
                affected.insert(*id);
            }
        }
        for id in affected.clone() {
            if let Some(record) = self.eligible.get(&id)
                && let Some(key) = coordinate(record.event())
            {
                affected_coordinates.insert(key);
            }
        }
        for coordinate in &affected_coordinates {
            if let Some(members) = self.coordinate_members.get(coordinate) {
                affected.extend(members.iter().map(|rank| rank.id));
            }
            if let Some(winner) = self.coordinate_winners.get(coordinate) {
                affected.insert(*winner);
            }
            self.recompute_coordinate_winner(coordinate);
            if let Some(winner) = self.coordinate_winners.get(coordinate) {
                affected.insert(*winner);
            }
        }

        let mut touched = affected.clone();
        for id in affected {
            let next = self.visible_record(id);
            let previous = self.visible.remove(&id);
            if previous == next {
                if let Some(record) = next {
                    self.visible.insert(id, record);
                }
                continue;
            }
            for index in 0..self.filters.len() {
                let removed = self.filters[index].remove(id);
                touched.extend(removed.iter().map(|(changed, _)| *changed));
                self.apply_selection_changes(removed);
                if let Some(record) = &next {
                    let inserted = self.filters[index].insert(record);
                    touched.extend(inserted.iter().map(|(changed, _)| *changed));
                    self.apply_selection_changes(inserted);
                }
            }
            if let Some(record) = next {
                self.visible.insert(id, record);
            }
        }

        for id in &touched {
            if self.selection_counts.get(id).copied().unwrap_or(0) != 0 {
                if let Some(record) = self.visible.get(id) {
                    self.shown.insert(*id, record.clone());
                } else {
                    self.shown.remove(id);
                }
            } else {
                self.shown.remove(id);
            }
        }
        let record_visits = touched.len();
        let changed: Vec<_> = touched
            .into_iter()
            .filter(|id| before.get(id) != self.shown.get(id))
            .collect();
        let mut items = Vec::with_capacity(changed.len());
        for id in &changed {
            if let Some(record) = self.shown.get(id) {
                items.push(Item::Event(record.clone()));
            }
        }
        for id in &changed {
            if before.contains_key(id) && !self.shown.contains_key(id) {
                items.push(Item::Removed(*id));
            }
        }
        (items, changed.len(), record_visits, expired_count)
    }

    pub(crate) fn expiration(&self) -> Option<Timestamp> {
        self.expirations.keys().next().copied()
    }

    fn expired_ids(&self, now: Timestamp) -> BTreeSet<EventId> {
        self.expirations
            .range(..=now)
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect()
    }

    fn install_merged(
        &mut self,
        record: EventRecord,
        publications: &PublicationLevel,
        now: Timestamp,
    ) {
        let id = record.event().id;
        let admitted = publications.admits(&record, self.sources.as_ref());
        self.merged.insert(id, record.clone());
        if !admitted {
            return;
        }
        if let Some(expiration) = record.event().tags.expiration()
            && expiration >= now
        {
            let deadline = Timestamp::from_secs(expiration.as_secs().saturating_add(1));
            self.expiration_by_id.insert(id, deadline);
            self.expirations.entry(deadline).or_default().insert(id);
        }
        if !record.event().is_expired_at(now) {
            self.add_eligible(record);
        }
    }

    fn remove_record(&mut self, id: EventId) {
        if let Some(deadline) = self.expiration_by_id.remove(&id)
            && let Some(ids) = self.expirations.get_mut(&deadline)
        {
            ids.remove(&id);
            if ids.is_empty() {
                self.expirations.remove(&deadline);
            }
        }
        if let Some(record) = self.eligible.remove(&id) {
            if let Some(key) = coordinate(record.event())
                && let Some(members) = self.coordinate_members.get_mut(&key)
            {
                members.remove(&EventRank::of(record.event()));
                if members.is_empty() {
                    self.coordinate_members.remove(&key);
                }
            }
            if record.event().kind == Kind::EventDeletion {
                for target in record.event().tags.event_ids() {
                    remove_index_value(&mut self.deletions_by_id, &target, id);
                }
                for target in record.event().tags.coordinates() {
                    remove_index_value(
                        &mut self.deletions_by_coordinate,
                        &(target.public_key, target.kind, target.identifier),
                        id,
                    );
                }
            }
        }
        self.merged.remove(&id);
    }

    fn add_eligible(&mut self, record: EventRecord) {
        let id = record.event().id;
        if let Some(key) = coordinate(record.event()) {
            self.coordinate_members
                .entry(key)
                .or_default()
                .insert(EventRank::of(record.event()));
        }
        if record.event().kind == Kind::EventDeletion {
            for target in record.event().tags.event_ids() {
                self.deletions_by_id.entry(target).or_default().insert(id);
            }
            for target in record.event().tags.coordinates() {
                self.deletions_by_coordinate
                    .entry((target.public_key, target.kind, target.identifier))
                    .or_default()
                    .insert(id);
            }
        }
        self.eligible.insert(id, record);
    }

    fn add_impacts(
        &self,
        record: &EventRecord,
        ids: &mut BTreeSet<EventId>,
        coordinates: &mut BTreeSet<CoordinateKey>,
    ) {
        ids.insert(record.event().id);
        if let Some(key) = coordinate(record.event()) {
            self.add_coordinate_impact(&key, ids, coordinates);
        }
        if record.event().kind != Kind::EventDeletion {
            return;
        }
        for target in record.event().tags.event_ids() {
            ids.insert(target);
            if let Some(target_record) = self.eligible.get(&target)
                && deletes(record.event(), target_record.event())
                && let Some(key) = coordinate(target_record.event())
            {
                self.add_coordinate_impact(&key, ids, coordinates);
            }
        }
        for target in record.event().tags.coordinates() {
            let key = (target.public_key, target.kind, target.identifier);
            if let Some(members) = self.coordinate_members.get(&key) {
                for member in members {
                    if let Some(target_record) = self.eligible.get(&member.id)
                        && deletes(record.event(), target_record.event())
                    {
                        ids.insert(member.id);
                    }
                }
            }
            self.add_coordinate_impact(&key, ids, coordinates);
        }
    }

    fn add_coordinate_impact(
        &self,
        key: &CoordinateKey,
        ids: &mut BTreeSet<EventId>,
        coordinates: &mut BTreeSet<CoordinateKey>,
    ) {
        coordinates.insert(key.clone());
        if let Some(members) = self.coordinate_members.get(key) {
            ids.extend(members.iter().map(|rank| rank.id));
        }
        if let Some(winner) = self.coordinate_winners.get(key) {
            ids.insert(*winner);
        }
    }

    fn recompute_coordinate_winner(&mut self, key: &CoordinateKey) {
        let winner = self.coordinate_members.get(key).and_then(|members| {
            members
                .iter()
                .map(|rank| rank.id)
                .find(|id| !self.is_deleted(*id))
        });
        if let Some(winner) = winner {
            self.coordinate_winners.insert(key.clone(), winner);
        } else {
            self.coordinate_winners.remove(key);
        }
    }

    fn visible_record(&self, id: EventId) -> Option<EventRecord> {
        if !self.output_ids.contains(&id) || self.is_deleted(id) {
            return None;
        }
        let record = self.eligible.get(&id)?;
        if let Some(key) = coordinate(record.event())
            && self.coordinate_winners.get(&key) != Some(&id)
        {
            return None;
        }
        Some(record.clone())
    }

    fn is_deleted(&self, id: EventId) -> bool {
        let Some(target) = self.eligible.get(&id) else {
            return false;
        };
        let mut candidates = BTreeSet::new();
        if let Some(deletions) = self.deletions_by_id.get(&id) {
            candidates.extend(deletions);
        }
        if let Some(key) = coordinate(target.event())
            && let Some(deletions) = self.deletions_by_coordinate.get(&key)
        {
            candidates.extend(deletions);
        }
        candidates.into_iter().any(|deletion| {
            self.eligible
                .get(deletion)
                .is_some_and(|deletion| deletes(deletion.event(), target.event()))
        })
    }

    fn apply_selection_changes(&mut self, changes: Vec<(EventId, bool)>) {
        for (id, selected) in changes {
            if selected {
                *self.selection_counts.entry(id).or_default() += 1;
            } else if let Some(count) = self.selection_counts.get_mut(&id) {
                *count -= 1;
                if *count == 0 {
                    self.selection_counts.remove(&id);
                }
            }
        }
    }
}

fn merged_record(
    id: EventId,
    caller: &OrdMap<EventId, EventRecord>,
    support: &OrdMap<EventId, EventRecord>,
    publications: &OrdMap<EventId, EventRecord>,
) -> Option<EventRecord> {
    let accepted = caller.get(&id).or_else(|| support.get(&id));
    let event = accepted
        .map(EventRecord::event_arc)
        .or_else(|| publications.get(&id).map(EventRecord::event_arc))?;
    Some(merge_sources(
        event,
        caller
            .get(&id)
            .into_iter()
            .chain(support.get(&id))
            .chain(publications.get(&id))
            .cloned(),
    ))
}

fn remove_index_value<K: Ord + Clone>(
    index: &mut BTreeMap<K, BTreeSet<EventId>>,
    key: &K,
    id: EventId,
) {
    if let Some(ids) = index.get_mut(key) {
        ids.remove(&id);
        if ids.is_empty() {
            index.remove(key);
        }
    }
}
