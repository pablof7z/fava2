use cucumber::{World, given, then, when};
use fava_event_model::{EventChange, EventWithRelays};
use fava_event_store::{EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_events::FavaEvents;
use fava_primitives::Event;
use fava_primitives::EventBuilder;
use fava_test_support::TestAccount;
use nostr::prelude::{EventId, Filter, Kind, Tag, Timestamp};
use std::sync::{Arc, mpsc};
use std::time::Duration;

#[derive(Default, World)]
struct W {
    owner: Option<FavaEvents>,
    cache: Option<Arc<dyn EventCache>>,
    changes: Option<mpsc::Receiver<EventChange>>,
    events: Option<[EventWithRelays; 3]>,
    emitted: Vec<EventChange>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").field("emitted", &self.emitted).finish()
    }
}

impl W {
    fn event(&self, index: usize) -> &EventWithRelays {
        &self.events.as_ref().unwrap()[index]
    }

    fn submit(&self, index: usize) {
        self.owner
            .as_ref()
            .unwrap()
            .accept(self.event(index).clone());
    }

    fn receive(&self) -> EventChange {
        self.changes
            .as_ref()
            .unwrap()
            .recv_timeout(Duration::from_secs(3))
            .expect("fava-events did not deliver the expected change")
    }

    fn collect_through(&mut self, id: EventId) {
        loop {
            let change = self.receive();
            let reached = change.event.as_ref().is_some_and(|event| event.id() == id);
            self.emitted.push(change);
            if reached {
                return;
            }
        }
    }

    fn emitted(&self, index: usize) -> bool {
        self.emitted.iter().any(|change| {
            change
                .event
                .as_ref()
                .is_some_and(|event| event.id() == self.event(index).id())
        })
    }
}

fn with_relays(event: Event) -> EventWithRelays {
    EventWithRelays {
        event: Arc::new(event),
        relays: Default::default(),
    }
}

#[given("event 1 belongs to Alice and event 2 belongs to Bob")]
async fn authorship(w: &mut W) {
    let alice = TestAccount::new("alice");
    let first = with_relays(alice.note("event 1", 1).await);
    let second = with_relays(TestAccount::new("bob").note("event 2", 1).await);
    let deletion = alice
        .sign(
            EventBuilder::new(Kind::EventDeletion, "")
                .tags([Tag::event(first.id()), Tag::event(second.id())])
                .created_at(Timestamp::from_secs(2))
                .finalize(alice.public_key()),
        )
        .await;
    let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(
        SqliteStoreBackend::open(":memory:").unwrap(),
    ));
    let owner = FavaEvents::new(Arc::clone(&cache));
    let (sender, receiver) = mpsc::channel();
    owner.on_change(Arc::new(move |change| sender.send(change).unwrap()));
    w.owner = Some(owner);
    w.cache = Some(cache);
    w.changes = Some(receiver);
    w.events = Some([first, second, with_relays(deletion)]);
}

#[given("Alice's deletion naming both events has been processed")]
fn deletion_processed(w: &mut W) {
    w.submit(2);
    // Only the deletion has been submitted. Receiving its change establishes the Given;
    // the scenario's assertions start after it, independent of its event output.
    w.receive();
}

#[when("event 1 arrives")]
fn first_arrives(w: &mut W) {
    w.submit(0);
}

#[when("event 2 arrives")]
fn second_arrives(w: &mut W) {
    w.submit(1);
    // The ordered worker has passed event 1 when it delivers event 2. Silence for
    // event 1 is checked from these completed outputs, never from elapsed time.
    w.collect_through(w.event(1).id());
}

#[when("event 1 and event 2 arrive")]
fn both_arrive(w: &mut W) {
    first_arrives(w);
    second_arrives(w);
}

#[when("Alice's deletion naming both events arrives")]
fn deletion_arrives(w: &mut W) {
    w.emitted.clear();
    w.submit(2);
    let change = w.receive();
    w.emitted.push(change);
}

#[then("event 2 is emitted")]
fn second_emitted(w: &mut W) {
    assert!(w.emitted(1), "Bob's event was not emitted");
}

#[then("processing event 1 produces no output")]
fn first_silent(w: &mut W) {
    assert_eq!(
        w.emitted.len(),
        1,
        "only Bob's arrival should emit a change"
    );
    let id = w.event(0).id();
    assert!(w.emitted.iter().all(|change| {
        change.event.as_ref().is_none_or(|event| event.id() != id)
            && !change.replaces.contains(&id)
            && !change.deletes.contains(&id)
    }));
}

#[then("both events are emitted")]
fn both_emitted(w: &mut W) {
    assert!(w.emitted(0), "Alice's event was not emitted");
    second_emitted(w);
}

#[then("a removal for event 1 is emitted")]
fn first_removed(w: &mut W) {
    assert!(
        w.emitted
            .iter()
            .any(|change| change.deletes.contains(&w.event(0).id())),
        "Alice's event was not reported deleted"
    );
}

#[then("no removal for event 2 is emitted")]
fn second_not_removed(w: &mut W) {
    assert!(
        w.emitted
            .iter()
            .all(|change| !change.deletes.contains(&w.event(1).id())),
        "Bob's event was reported deleted by Alice"
    );
}

#[then("Alice's deletion is stored")]
fn deletion_stored(w: &mut W) {
    let deletion = w.event(2);
    assert!(
        w.cache
            .as_ref()
            .unwrap()
            .query(&[Filter::new().id(deletion.id())])
            .iter()
            .any(|event| event.id() == deletion.id()),
        "Alice's deletion was not stored in the logical cache"
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
