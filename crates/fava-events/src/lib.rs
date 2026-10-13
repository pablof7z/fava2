//! Combined event selection and observations.
#![doc = include_str!("../README.md")]

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};

use fava_event_model::{Event, EventRecord, Names, Source, deletes, expired, supersedes};
use fava_live::{Live, Value};
use nostr::prelude::{Coordinate, EventId, Filter, Kind, RelayUrl, SingleLetterTag, Timestamp};

/// The owner of useful-event selection across all event sources.
#[derive(Clone, Default)]
pub struct Events {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    records: Mutex<BTreeMap<EventId, EventRecord>>,
    sources: Mutex<Vec<Arc<dyn Source>>>,
    observations: Mutex<Vec<Weak<ObservationInner>>>,
}

impl Events {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a source to the one combined read path.
    pub fn add_source(&self, source: Arc<dyn Source>) {
        self.inner
            .sources
            .lock()
            .expect("event sources lock poisoned")
            .push(source);
        self.refresh_observations();
    }

    /// Updates the record known directly by Events.
    ///
    /// A later body for the same id replaces the earlier body; relay facts are
    /// accumulated, so an intended relay never erases an observation.
    pub fn update(&self, record: EventRecord) {
        self.inner
            .records
            .lock()
            .expect("event records lock poisoned")
            .entry(record.id())
            .and_modify(|held| merge_record(held, &record))
            .or_insert(record);
        self.refresh_observations();
    }

    /// Returns the current combined selection.
    pub fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        let sources = self
            .inner
            .sources
            .lock()
            .expect("event sources lock poisoned")
            .clone();
        let mut candidates: Vec<_> = self
            .inner
            .records
            .lock()
            .expect("event records lock poisoned")
            .values()
            .filter(|record| matches_any(record.event(), filters))
            .cloned()
            .collect();
        for source in &sources {
            candidates.extend(source.select(filters));
        }

        let names = Names {
            ids: candidates.iter().map(EventRecord::id).collect(),
            addresses: candidates
                .iter()
                .filter_map(|record| record.event().coordinate())
                .collect(),
        };
        let support: Vec<_> = sources
            .iter()
            .map(|source| source.support(&names))
            .collect();
        select(candidates, support, Timestamp::now())
    }

    /// Counts the current combined selection without each filter's read limit.
    pub fn count(&self, filters: &[Filter]) -> u64 {
        let filters: Vec<_> = filters
            .iter()
            .cloned()
            .map(|mut filter| {
                filter.limit = None;
                filter
            })
            .collect();
        self.query(&filters).len() as u64
    }

    /// Starts a source-neutral observation of the combined selection.
    pub fn observe(&self, filters: Vec<Filter>) -> Observation {
        let records = Arc::<[EventRecord]>::from(self.query(&filters));
        let inner = Arc::new(ObservationInner {
            filters: Mutex::new(filters),
            records: Value::new(records),
        });
        self.inner
            .observations
            .lock()
            .expect("event observations lock poisoned")
            .push(Arc::downgrade(&inner));
        Observation {
            events: self.clone(),
            inner,
        }
    }

    fn refresh_observations(&self) {
        let observations = {
            let mut observations = self
                .inner
                .observations
                .lock()
                .expect("event observations lock poisoned");
            observations.retain(|observation| observation.strong_count() != 0);
            observations
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for observation in observations {
            let filters = observation
                .filters
                .lock()
                .expect("observation filters lock poisoned")
                .clone();
            observation
                .records
                .replace(Arc::<[EventRecord]>::from(self.query(&filters)))
                .ok();
        }
    }
}

/// A live view of one combined selection.
pub struct Observation {
    events: Events,
    inner: Arc<ObservationInner>,
}

struct ObservationInner {
    filters: Mutex<Vec<Filter>>,
    records: Value<Arc<[EventRecord]>>,
}

impl Observation {
    pub fn records(&self) -> Live<Arc<[EventRecord]>> {
        self.inner.records.live()
    }

    pub fn refilter(&self, filters: Vec<Filter>) {
        *self
            .inner
            .filters
            .lock()
            .expect("observation filters lock poisoned") = filters;
        self.events.refresh_observations();
    }

    pub fn close(self) {}
}

fn select(
    candidates: Vec<EventRecord>,
    support: Vec<fava_event_model::Supporting>,
    now: Timestamp,
) -> Vec<EventRecord> {
    let mut records = BTreeMap::<EventId, EventRecord>::new();
    let mut newest = BTreeMap::<Coordinate, Arc<Event>>::new();
    let mut deletions = Vec::new();

    for candidate in candidates {
        if candidate.event().kind == Kind::EventDeletion {
            deletions.push(Arc::clone(candidate.event()));
        }
        records
            .entry(candidate.id())
            .and_modify(|held| merge_record(held, &candidate))
            .or_insert(candidate);
    }
    for source in support {
        for (id, event) in source.events {
            if let Some(record) = records.get_mut(&id) {
                merge_body(record, event);
            }
        }
        for (id, relays) in source.relays {
            if let Some(record) = records.get_mut(&id) {
                merge_relays(record, &relays);
            }
        }
        for (coordinate, event) in source.newest {
            newest
                .entry(coordinate)
                .and_modify(|held| {
                    if supersedes(&event, held) {
                        *held = event.clone();
                    }
                })
                .or_insert(event);
        }
        deletions.extend(source.deletions);
    }

    records.retain(|_, record| {
        let event = record.event();
        !expired(event, now)
            && !deletions.iter().any(|deletion| deletes(deletion, event))
            && !event.coordinate().is_some_and(|coordinate| {
                newest
                    .get(&coordinate)
                    .is_some_and(|newer| supersedes(newer, event))
            })
    });

    let mut records: Vec<_> = records.into_values().collect();
    records.sort_by(|left, right| event_order(left.event(), right.event()));
    records
}

fn merge_record(held: &mut EventRecord, incoming: &EventRecord) {
    merge_body(held, Arc::clone(incoming.event()));
    merge_relays(held, incoming.relays());
}

fn merge_body(held: &mut EventRecord, incoming: Arc<Event>) {
    if held.event().sig.is_none() && incoming.sig.is_some() {
        *held = EventRecord::new(incoming, held.relays().clone());
    }
}

fn merge_relays(held: &mut EventRecord, incoming: &BTreeMap<RelayUrl, Option<Timestamp>>) {
    let mut relays = held.relays().clone();
    for (relay, incoming) in incoming {
        relays
            .entry(relay.clone())
            .and_modify(|known| {
                if incoming > known {
                    *known = *incoming;
                }
            })
            .or_insert(*incoming);
    }
    *held = EventRecord::new(Arc::clone(held.event()), relays);
}

fn event_order(left: &Event, right: &Event) -> Ordering {
    right
        .created_at
        .cmp(&left.created_at)
        .then_with(|| left.id.cmp(&right.id))
}

fn matches_any(event: &Event, filters: &[Filter]) -> bool {
    filters.iter().any(|filter| matches(event, filter))
}

fn matches(event: &Event, filter: &Filter) -> bool {
    filter
        .ids
        .as_ref()
        .is_none_or(|ids| ids.is_empty() || ids.contains(&event.id))
        && filter
            .authors
            .as_ref()
            .is_none_or(|authors| authors.is_empty() || authors.contains(&event.pubkey))
        && filter
            .kinds
            .as_ref()
            .is_none_or(|kinds| kinds.is_empty() || kinds.contains(&event.kind))
        && filter.since.is_none_or(|since| event.created_at >= since)
        && filter.until.is_none_or(|until| event.created_at <= until)
        && tags_match(event, filter)
}

fn tags_match(event: &Event, filter: &Filter) -> bool {
    if filter.generic_tags.is_empty() {
        return true;
    }
    let mut tags = BTreeMap::<SingleLetterTag, BTreeSet<&str>>::new();
    for tag in event.tags.iter() {
        if let (Some(letter), Some(content)) = (tag.single_letter_tag(), tag.content()) {
            tags.entry(letter).or_default().insert(content);
        }
    }
    filter.generic_tags.iter().all(|(letter, values)| {
        tags.get(letter)
            .is_some_and(|contents| values.iter().any(|value| contents.contains(value.as_str())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};

    fn event(keys: &Keys, kind: Kind, created_at: u64) -> Event {
        EventBuilder::new(kind, "")
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(keys)
            .unwrap()
            .into()
    }

    fn record(event: Event, relay: Option<Timestamp>) -> EventRecord {
        EventRecord::new(
            Arc::new(event),
            BTreeMap::from([(RelayUrl::parse("wss://relay.example").unwrap(), relay)]),
        )
    }

    #[test]
    fn signed_update_keeps_the_same_id_and_accumulates_relay_observation() {
        let events = Events::new();
        let signed = event(&Keys::generate(), Kind::TextNote, 1);
        let unsigned = Event {
            sig: None,
            ..signed.clone()
        };
        events.update(record(unsigned, None));
        events.update(record(signed.clone(), Some(Timestamp::from_secs(2))));

        let records = events.query(&[Filter::new().id(signed.id)]);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].event().sig, signed.sig);
        assert_eq!(
            records[0].relays().values().next(),
            Some(&Some(Timestamp::from_secs(2)))
        );
    }

    #[test]
    fn newer_source_support_excludes_an_older_candidate() {
        struct Current(EventRecord);

        impl Source for Current {
            fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
                matches_any(self.0.event(), filters)
                    .then(|| self.0.clone())
                    .into_iter()
                    .collect()
            }

            fn support(&self, names: &Names) -> fava_event_model::Supporting {
                let event = Arc::clone(self.0.event());
                let coordinate = event.coordinate().unwrap();
                names
                    .addresses
                    .contains(&coordinate)
                    .then(|| fava_event_model::Supporting {
                        newest: BTreeMap::from([(coordinate, event)]),
                        ..Default::default()
                    })
                    .unwrap_or_default()
            }
        }

        let keys = Keys::generate();
        let old = record(
            event(&keys, Kind::Metadata, 1),
            Some(Timestamp::from_secs(1)),
        );
        let new = record(
            event(&keys, Kind::Metadata, 2),
            Some(Timestamp::from_secs(2)),
        );
        let events = Events::new();
        events.update(old.clone());
        events.add_source(Arc::new(Current(new.clone())));

        assert_eq!(
            events.query(&[Filter::new().id(old.id())]),
            Vec::<EventRecord>::new()
        );
        assert_eq!(events.query(&[Filter::new().id(new.id())]), vec![new]);
    }

    #[test]
    fn observation_refreshes_through_the_same_selection_as_query() {
        let events = Events::new();
        let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)]);
        let note = event(&Keys::generate(), Kind::TextNote, 1);
        events.update(record(note.clone(), None));

        assert_eq!(
            observation.records().snapshot().as_ref().as_ref(),
            &[record(note, None)]
        );
    }
}
