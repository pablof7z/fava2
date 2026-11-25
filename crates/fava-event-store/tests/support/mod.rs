use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
use fava_event_store::{EventStore, StoreBackend};
use fava_event_store_sqlite::{SqliteStoreBackend, SqliteStoreError};
use fava_primitives::{Coordinate, Event, EventId, FilterSnapshot, PublicKey};
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone)]
pub(super) struct Gated {
    backend: SqliteStoreBackend,
    entered: mpsc::SyncSender<()>,
    release: Arc<Mutex<mpsc::Receiver<()>>>,
    applied: mpsc::SyncSender<()>,
}
impl Gated {
    fn gate(&self) {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
    }
}
impl StoreBackend for Gated {
    type Error = SqliteStoreError;
    fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
        self.gate();
        self.backend.write(change)?;
        self.applied.send(()).unwrap();
        Ok(())
    }
    fn stop(
        &self,
        stopped: &Event,
        restored: Option<&EventWithRelays>,
        unmark: &[DeletionTarget],
    ) -> Result<(), Self::Error> {
        self.gate();
        self.backend.stop(stopped, restored, unmark)?;
        self.applied.send(()).unwrap();
        Ok(())
    }
    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        self.backend.read(filters)
    }
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        self.backend.latest(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        self.backend.is_deleted(id, author)
    }
    fn count(&self) -> Result<u64, Self::Error> {
        self.backend.count()
    }
}

pub(super) fn gated(
    capacity: usize,
) -> (
    SqliteStoreBackend,
    EventStore<Gated>,
    mpsc::Receiver<()>,
    mpsc::SyncSender<()>,
    mpsc::Receiver<()>,
) {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let (entered, started) = mpsc::sync_channel(capacity);
    let (permit, release) = mpsc::sync_channel(capacity);
    let (applied, done) = mpsc::sync_channel(capacity);
    let store = EventStore::new(Gated {
        backend: backend.clone(),
        entered,
        release: Arc::new(Mutex::new(release)),
        applied,
    });
    (backend, store, started, permit, done)
}
