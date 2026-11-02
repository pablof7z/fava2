mod support;

use cucumber::{World, given, then, when};
use fava_event_model::{EventChange, EventWithRelays};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_primitives::FilterSnapshot;
use fava_test_support::TestAccount;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use support::{Gated, gated};

#[derive(Default, World)]
struct W {
    fixture: Option<Fixture>,
    event: Option<EventWithRelays>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").field("event", &self.event).finish()
    }
}

struct Fixture {
    backend: SqliteStoreBackend,
    cache: EventStore<Gated>,
    started: mpsc::Receiver<()>,
    permit: mpsc::SyncSender<()>,
    done: mpsc::Receiver<()>,
    accepted: bool,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if self.accepted {
            // Release only at scenario teardown, after its assertions (also on failure).
            self.permit.send(()).unwrap();
            self.done.recv_timeout(Duration::from_secs(3)).unwrap();
        }
    }
}

#[given("physical writes are blocked")]
fn block_writes(w: &mut W) {
    let (backend, cache, started, permit, done) = gated(1);
    w.fixture = Some(Fixture {
        backend,
        cache,
        started,
        permit,
        done,
        accepted: false,
    });
}

#[when("the cache accepts event A")]
async fn accept_event(w: &mut W) {
    let event = EventWithRelays {
        event: Arc::new(TestAccount::new("alice").note("event A", 1).await),
        relays: Default::default(),
    };
    let fixture = w.fixture.as_mut().unwrap();
    fixture.cache.write(&EventChange {
        event: Some(event.clone()),
        ..Default::default()
    });
    fixture.accepted = true;
    // The physical writer has reached the closed gate, so this is an uncompleted write,
    // not merely a write that happened not to run before the query.
    fixture
        .started
        .recv_timeout(Duration::from_secs(3))
        .expect("the physical writer did not reach the gate");
    w.event = Some(event);
}

#[then("a matching cache query returns event A")]
fn event_readable(w: &mut W) {
    let event = w.event.as_ref().unwrap();
    assert_eq!(
        w.fixture
            .as_ref()
            .unwrap()
            .cache
            .query(&[FilterSnapshot::new().id(event.id())], None),
        vec![event.clone()]
    );
}

#[then("the physical backend still lacks event A")]
fn event_not_written(w: &mut W) {
    assert!(
        w.fixture
            .as_ref()
            .unwrap()
            .backend
            .read(&[FilterSnapshot::new().id(w.event.as_ref().unwrap().id())])
            .unwrap()
            .is_empty()
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
