//! Durable publication intents and their retained event records.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_event_model::{EventRecord, Names, Source, Supporting, matches_filter, supersedes};
use fava_scope::ResolvedScope;
use nostr::prelude::{Filter, Kind, RelayUrl, Timestamp};
use serde::{Deserialize, Serialize};

/// Stable identity allocated for one publication intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PublicationId(u128);

impl PublicationId {
    pub fn new() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        Self(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock before unix epoch")
                .as_nanos()
                << 32
                | u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed) as u32),
        )
    }
}

impl fmt::Display for PublicationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// A relay's first answer for one publication intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayAnswer {
    Accepted { message: String, at: Timestamp },
    Refused { message: String },
}

/// All durable facts of one independently resumable publication intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationRecord {
    pub id: PublicationId,
    pub record: EventRecord,
    pub scope: ResolvedScope,
    pub answers: BTreeMap<RelayUrl, RelayAnswer>,
    pub stopped: bool,
}

impl PublicationRecord {
    pub fn unanswered_relays(&self) -> impl Iterator<Item = &RelayUrl> {
        self.scope
            .work_relays()
            .iter()
            .filter(|relay| !self.answers.contains_key(*relay))
    }
}

/// Physical persistence failure from the selected publication store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreFailure(String);

impl StoreFailure {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for StoreFailure {}

/// Per-intent persistence. The adapter owns its format and retention.
pub trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}

/// A publication could not be admitted.
#[derive(Debug)]
pub enum PublishError {
    NoDeliveryPath,
    Store(StoreFailure),
}

impl fmt::Display for PublishError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDeliveryPath => formatter.write_str("publication has no delivery path"),
            Self::Store(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PublishError {}

/// Owns independent durable publication intents and supplies their retained records.
#[derive(Clone)]
pub struct Publications {
    store: Arc<dyn PublicationStore>,
    records: Arc<Mutex<BTreeMap<PublicationId, PublicationRecord>>>,
}

impl Publications {
    pub fn open(store: impl PublicationStore) -> Result<Self, StoreFailure> {
        let store = Arc::new(store);
        let records = store
            .load()?
            .into_iter()
            .map(|record| (record.id, record))
            .collect();
        Ok(Self {
            store,
            records: Arc::new(Mutex::new(records)),
        })
    }

    /// Retains one full record and the resolved scope that directed it.
    pub fn publish(
        &self,
        record: EventRecord,
        scope: ResolvedScope,
    ) -> Result<PublicationId, PublishError> {
        if !scope.relays() || (scope.work_relays().is_empty() && !scope.uses_routers()) {
            return Err(PublishError::NoDeliveryPath);
        }
        let mut relays = record.relays().clone();
        for relay in scope.work_relays() {
            relays.entry(relay.clone()).or_insert(None);
        }
        let publication = PublicationRecord {
            id: PublicationId::new(),
            record: EventRecord::new(Arc::clone(record.event()), relays),
            scope,
            answers: BTreeMap::new(),
            stopped: false,
        };
        self.store.save(&publication).map_err(PublishError::Store)?;
        let id = publication.id;
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .insert(id, publication);
        Ok(id)
    }

    pub fn publication(&self, id: PublicationId) -> Option<PublicationRecord> {
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .get(&id)
            .cloned()
    }

    pub fn answer(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        answer: RelayAnswer,
    ) -> Result<(), StoreFailure> {
        self.change(id, |publication| {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                publication.answers.entry(relay.clone())
            {
                if let RelayAnswer::Accepted { at, .. } = &answer {
                    let mut relays = publication.record.relays().clone();
                    relays.insert(relay.clone(), Some(*at));
                    publication.record =
                        EventRecord::new(Arc::clone(publication.record.event()), relays);
                }
                entry.insert(answer);
            }
        })
    }

    pub fn stop(&self, id: PublicationId) -> Result<(), StoreFailure> {
        self.change(id, |publication| publication.stopped = true)
    }

    fn change(
        &self,
        id: PublicationId,
        change: impl FnOnce(&mut PublicationRecord),
    ) -> Result<(), StoreFailure> {
        let mut records = self
            .records
            .lock()
            .expect("publication records lock poisoned");
        let Some(publication) = records.get(&id).cloned() else {
            return Ok(());
        };
        let mut publication = publication;
        change(&mut publication);
        self.store.save(&publication)?;
        records.insert(id, publication);
        Ok(())
    }
}

impl Source for Publications {
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .values()
            .filter(|publication| {
                filters
                    .iter()
                    .any(|filter| matches_filter(publication.record.event(), filter))
            })
            .map(|publication| publication.record.clone())
            .collect()
    }

    fn support(&self, names: &Names) -> Supporting {
        let mut support = Supporting::default();
        for publication in self
            .records
            .lock()
            .expect("publication records lock poisoned")
            .values()
        {
            if names.ids.contains(&publication.record.id()) {
                support.events.insert(
                    publication.record.id(),
                    Arc::clone(publication.record.event()),
                );
                support
                    .relays
                    .insert(publication.record.id(), publication.record.relays().clone());
            }
            let event = publication.record.event();
            if event.kind == Kind::EventDeletion {
                support.deletions.push(Arc::clone(event));
            }
            if let Some(coordinate) = event
                .coordinate()
                .filter(|coordinate| names.addresses.contains(coordinate))
            {
                support
                    .newest
                    .entry(coordinate)
                    .and_modify(|held| {
                        if supersedes(event, held) {
                            *held = Arc::clone(event);
                        }
                    })
                    .or_insert_with(|| Arc::clone(event));
            }
        }
        support
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use fava_scope::{Scope, Sources};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};
    use std::collections::BTreeSet;

    #[derive(Default)]
    struct MemoryStore(Mutex<Vec<PublicationRecord>>);

    impl PublicationStore for MemoryStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    #[test]
    fn retains_a_full_record_scope_and_intended_relay() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "hello")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let publications = Publications::open(MemoryStore::default()).unwrap();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        });

        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();

        let publication = publications.publication(id).unwrap();
        assert_eq!(publication.scope, scope);
        assert_eq!(publication.record.relays().get(&relay), Some(&None));
        assert_eq!(
            publications.select(&[Filter::new()]),
            vec![publication.record]
        );
    }

    #[test]
    fn support_and_answers_keep_facts_separate_from_delivery_targets() {
        let keys = Keys::generate();
        let observed = RelayUrl::parse("wss://observed.example").unwrap();
        let target = RelayUrl::parse("wss://target.example").unwrap();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([target.clone()])),
                ..Default::default()
            },
            ..Default::default()
        });
        fn make(
            keys: &Keys,
            kind: Kind,
            created_at: u64,
            tags: impl IntoIterator<Item = Tag>,
        ) -> Event {
            EventBuilder::new(kind, "")
                .tags(tags)
                .custom_created_at(Timestamp::from_secs(created_at))
                .finalize(keys)
                .unwrap()
                .into()
        }
        let old = make(&keys, Kind::Metadata, 1, []);
        let new = make(&keys, Kind::Metadata, 2, []);
        let note = make(&keys, Kind::TextNote, 3, []);
        let deletion = make(&keys, Kind::EventDeletion, 4, [Tag::event(note.id)]);
        let publications = Publications::open(MemoryStore::default()).unwrap();
        let old_id = publications
            .publish(
                EventRecord::new(Arc::new(old.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(new.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(note.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(deletion.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();

        let support = publications.support(&Names {
            ids: BTreeSet::from([note.id]),
            addresses: BTreeSet::from([old.coordinate().unwrap()]),
        });
        assert_eq!(support.events.get(&note.id), Some(&Arc::new(note)));
        assert_eq!(
            support.newest.get(&old.coordinate().unwrap()),
            Some(&Arc::new(new))
        );
        assert_eq!(support.deletions, vec![Arc::new(deletion)]);

        let incoming: Event = EventBuilder::new(Kind::TextNote, "incoming")
            .finalize(&keys)
            .unwrap()
            .into();
        let incoming_id = publications
            .publish(
                EventRecord::new(
                    Arc::new(incoming),
                    BTreeMap::from([(observed.clone(), Some(Timestamp::from_secs(5)))]),
                ),
                scope,
            )
            .unwrap();
        assert_eq!(
            publications
                .publication(incoming_id)
                .unwrap()
                .unanswered_relays()
                .cloned()
                .collect::<Vec<_>>(),
            vec![target.clone()]
        );

        let accepted_at = Timestamp::from_secs(6);
        publications
            .answer(
                old_id,
                target.clone(),
                RelayAnswer::Accepted {
                    message: "stored".into(),
                    at: accepted_at,
                },
            )
            .unwrap();
        let accepted = publications.publication(old_id).unwrap();
        assert_eq!(
            accepted.record.relays().get(&target),
            Some(&Some(accepted_at))
        );
        assert_eq!(
            accepted.answers.get(&target),
            Some(&RelayAnswer::Accepted {
                message: "stored".into(),
                at: accepted_at,
            })
        );
    }
}
