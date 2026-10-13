//! Durable publication intents and their retained event records.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_event_model::{EventRecord, Names, Source, Supporting, matches_filter};
use fava_scope::ResolvedScope;
use nostr::prelude::{Filter, RelayUrl};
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
    Accepted { message: String },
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
        self.record
            .relays()
            .keys()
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
            publication.answers.entry(relay).or_insert(answer);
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
        }
        support
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use fava_scope::{Scope, Sources};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};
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
}
