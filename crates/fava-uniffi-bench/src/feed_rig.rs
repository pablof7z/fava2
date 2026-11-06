//! A `Feed` over a cache of notes, and the way to make more of them arrive: what the feed rows
//! and delivery rows of the benchmark drive.

use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use fava::{Fava, Filter, Publishable};
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_feed::Feed;
use fava_primitives::{Event, RelayUrl};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_test_support::TestAccount;

struct NoStore;

impl PublicationStore for NoStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

/// A transport that never connects: the notes come from the cache and from `arrive`.
struct NoTransport;

impl Transport for NoTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("the rig has no relays")) })
    }

    fn document(
        &self,
        _: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("the rig has no relays")) })
    }
}

/// A `Fava` with an in-memory cache and one author's kind 1 notes, and a feed of them.
#[derive(uniffi::Object)]
pub struct FeedRig {
    fava: Fava,
    author: TestAccount,
    /// Notes signed ahead of `arrive`, so that signing is not part of what the benchmark times.
    prepared: Mutex<Vec<Event>>,
    /// The `created_at` of the newest note made so far.
    newest: Mutex<u64>,
}

impl FeedRig {
    async fn make(&self, count: u32) -> Vec<Event> {
        let mut made = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let at = {
                let mut newest = self.newest.lock().unwrap();
                *newest += 1;
                *newest
            };
            made.push(self.author.note(&format!("note {at}"), at).await);
        }
        made
    }

    fn arrive_now(&self, notes: Vec<Event>) {
        for note in notes {
            self.fava
                .publish(Publishable::Event(Arc::new(note)))
                .start()
                .expect("a signed note publishes locally");
        }
    }
}

#[fava_uniffi::export]
impl FeedRig {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let fava = Fava::new(
            NoStore,
            Arc::new(EventStore::new(MemoryStoreBackend::new(
                NonZeroUsize::new(100_000).expect("not zero"),
            ))),
            fava_relay_pools::FavaRelayPools::builder(Arc::new(NoTransport)),
            [],
        )
        .expect("the rig's stores open");
        let author = TestAccount::new("rig");
        fava.log_in(author.signer());
        Arc::new(Self {
            fava,
            author,
            prepared: Mutex::default(),
            newest: Mutex::new(1_700_000_000),
        })
    }

    /// Puts `count` notes in the cache, as if relays had sent them.
    pub async fn load(&self, count: u32) {
        let notes = self.make(count).await;
        self.arrive_now(notes);
    }

    /// A feed of the author's newest `limit` notes, with those that arrive later.
    pub fn feed(&self, limit: u32) -> Arc<Feed> {
        let filter = Filter::new()
            .kinds(fava_primitives::KIND_TEXT_NOTE)
            .authors(self.author.public_key())
            .limit(limit as usize);
        Arc::new(Feed::new([self.fava.subscribe(filter).use_relays(false)]))
    }

    /// Signs `count` notes newer than every note so far, to arrive with `arrive`.
    pub async fn prepare(&self, count: u32) {
        let notes = self.make(count).await;
        *self.prepared.lock().unwrap() = notes;
    }

    /// Publishes the prepared notes: each is stored, and each reaches every feed over the rig.
    pub fn arrive(&self) {
        let notes = std::mem::take(&mut *self.prepared.lock().unwrap());
        self.arrive_now(notes);
    }
}
