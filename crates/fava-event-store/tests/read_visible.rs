use fava_event_model::{Event, EventFacts, EventLookup, EventRecord};
use fava_event_store::*;
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone)]
struct Gated {
    backend: SqliteStoreBackend,
    entered: mpsc::SyncSender<()>,
    release: Arc<Mutex<mpsc::Receiver<()>>>,
    applied: mpsc::SyncSender<()>,
}
impl StoreBackend for Gated {
    type Error = fava_event_store_sqlite::SqliteStoreError;
    fn write(&self, records: &[EventRecord], facts: &EventFacts) -> Result<(), Self::Error> {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        self.backend.write(records, facts)?;
        self.applied.send(()).unwrap();
        Ok(())
    }
    fn read(&self, f: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        self.backend.read(f)
    }
    fn read_facts(&self, lookup: &EventLookup) -> Result<EventFacts, Self::Error> {
        self.backend.read_facts(lookup)
    }
    fn count(&self) -> Result<u64, Self::Error> {
        self.backend.count()
    }
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        self.backend.contains(id)
    }
    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
        self.backend.remove(ids)
    }
}

#[test]
fn unflushed_body_and_facts_are_readable_without_waiting_for_writer() {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let (entered, started) = mpsc::sync_channel(1);
    let (permit, release) = mpsc::sync_channel(1);
    let (applied, done) = mpsc::sync_channel(1);
    let store = EventStore::new(Gated {
        backend: backend.clone(),
        entered,
        release: Arc::new(Mutex::new(release)),
        applied,
    });
    let event: Event = EventBuilder::new(Kind::Metadata, "profile")
        .finalize(&Keys::generate())
        .unwrap()
        .into();
    let record = EventRecord::new(Arc::new(event), Default::default());
    let coordinate = record.event().coordinate().unwrap();
    let mut facts = EventFacts::default();
    facts
        .latest_versions
        .insert(coordinate.clone(), Arc::clone(record.event()));
    store.persist(CacheWrite {
        records: vec![record.clone()],
        facts,
        ..Default::default()
    });
    started.recv().unwrap();
    assert_eq!(backend.count().unwrap(), 0);
    assert_eq!(
        store.read(&[Filter::new().id(record.id())]).records,
        vec![record.clone()]
    );
    let facts = store.read_facts(&EventLookup {
        ids: BTreeSet::from([record.id()]),
        coordinates: BTreeSet::from([coordinate.clone()]),
    });
    assert_eq!(facts.events[&record.id()].id, record.id());
    assert_eq!(facts.latest_versions[&coordinate].id, record.id());
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(backend.count().unwrap(), 1);
}
