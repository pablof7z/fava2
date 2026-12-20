//! `close_on_eose()` over a controllable relay: each relay's request ends at its own `EOSE`, the
//! observation stays open, and a nested query chooses for itself.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Filter};
use fava_event_builder::EventBuilder;
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_primitives::{
    Event, KIND_CONTACT_LIST, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag, Timestamp, public_keys,
};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay_pools::FavaRelayPools;
use fava_test_support::TestAccount;
use fava_transport_mock::{MockTransport, Sent};

#[derive(Clone, Default)]
struct NoPublications;

impl PublicationStore for NoPublications {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }
    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

fn fava_over(transport: &MockTransport) -> Fava {
    Fava::builder(
        NoPublications,
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(10_000).unwrap(),
        ))),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap()
}

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

async fn until(mut done: impl FnMut() -> bool) {
    for _ in 0..3000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("the condition was never reached");
}

fn asked(subscription: &fava::Subscription) -> BTreeSet<RelayUrl> {
    subscription
        .requests()
        .snapshot()
        .iter()
        .map(|request| request.relay.url().clone())
        .collect()
}

/// The kinds of the `REQ`s written to `relay` that were closed there.
fn closed_kinds(transport: &MockTransport, relay: &RelayUrl) -> BTreeSet<u16> {
    let sent = transport.sent();
    sent.iter()
        .filter_map(|message| match message {
            Sent::Close { relay: to, id } if to == relay => Some(id),
            _ => None,
        })
        .flat_map(|id| {
            sent.iter().filter_map(move |message| match message {
                Sent::Req {
                    id: req, filters, ..
                } if req == id => Some(filters.iter().filter_map(|filter| filter.kinds.clone())),
                _ => None,
            })
        })
        .flatten()
        .flatten()
        .collect()
}

#[tokio::test]
async fn each_relay_ends_at_its_own_eose_after_its_events_and_the_observation_stays_open() {
    let transport = MockTransport::new();
    let fava = fava_over(&transport);
    let (r1, r2) = (relay("r1"), relay("r2"));
    let author = TestAccount::new("close-on-eose-a");
    let stored = author.note("stored on r1", 1).await;
    transport.relay(&r1).store([stored.clone()]);
    transport.silent(true);

    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let (changes, answers) = (Arc::clone(&log), Arc::clone(&log));
    let subscription = fava
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
        .on_relays([r1.clone(), r2.clone()])
        .close_on_eose()
        .on_change(move |change| {
            changes
                .lock()
                .unwrap()
                .push(format!("change {}", change.added_or_updated.len()));
        })
        .on_eose(move |_, relay| answers.lock().unwrap().push(format!("eose {relay}")))
        .start();
    until(|| transport.reqs().len() == 2).await;

    transport.relay(&r1).answer_held().await;
    until(|| asked(&subscription) == BTreeSet::from([r2.clone()])).await;
    let log_now = log.lock().unwrap().clone();
    let event = log_now.iter().position(|line| line == "change 1").unwrap();
    let eose = log_now
        .iter()
        .position(|line| line == &format!("eose {r1}"))
        .unwrap();
    assert!(event < eose, "{log_now:?}");
    // The logical request disappears before the relay task writes CLOSE.
    until(|| {
        transport
            .sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Close { relay, .. } if relay == &r1))
    })
    .await;
    assert!(
        !transport
            .sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Close { relay, .. } if relay == &r2)),
        "r2 is still being asked"
    );

    transport.relay(&r2).answer_held().await;
    until(|| asked(&subscription).is_empty()).await;

    // Only the relay demand ended: the observation still takes in what reaches the cache.
    let later = author.note("published later", 2).await;
    fava.publish(later.clone())
        .only_on_relays([r1.clone()])
        .start()
        .unwrap();
    until(|| {
        log.lock()
            .unwrap()
            .iter()
            .filter(|line| *line == "change 1")
            .count()
            == 2
    })
    .await;
    subscription.stop();
}

async fn contact_list(me: &TestAccount, followed: &[PublicKey]) -> Event {
    let event = EventBuilder::new()
        .kind(KIND_CONTACT_LIST)
        .add_tags(followed.iter().map(|key| Tag::public_key(*key)))
        .created_at(Timestamp::from_secs(1))
        .finalize(me.public_key())
        .unwrap();
    me.sign(event).await
}

/// Starts a note subscription whose `authors` are the keys a contact list names, with the outer
/// and the nested builder each closing on `EOSE` or not, and says which kinds were closed.
async fn closed_after_eose(outer: bool, nested: bool) -> BTreeSet<u16> {
    let transport = MockTransport::new();
    let fava = fava_over(&transport);
    let r1 = relay("r1");
    let (me, friend) = (
        TestAccount::new("nested-me"),
        TestAccount::new("nested-friend"),
    );
    transport
        .relay(&r1)
        .store([contact_list(&me, &[friend.public_key()]).await]);

    let list = fava.subscribe(
        Filter::new()
            .kinds(KIND_CONTACT_LIST)
            .authors(me.public_key()),
    );
    let list = if nested { list.close_on_eose() } else { list };
    let notes = fava
        .subscribe(
            Filter::new()
                .kinds(KIND_TEXT_NOTE)
                .authors(list.flat_map(public_keys)),
        )
        .only_on_relays([r1.clone()]);
    let notes = if outer { notes.close_on_eose() } else { notes };
    let subscription = notes.start();
    // The list's REQ, then the notes REQ it feeds, each answered with `EOSE`.
    until(|| transport.reqs().len() == 2).await;
    let wanted = usize::from(outer) + usize::from(nested);
    until(|| closed_kinds(&transport, &r1).len() == wanted).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let closed = closed_kinds(&transport, &r1);
    subscription.stop();
    closed
}

#[tokio::test]
async fn a_nested_query_chooses_close_on_eose_for_itself() {
    assert_eq!(
        closed_after_eose(true, false).await,
        BTreeSet::from([KIND_TEXT_NOTE])
    );
    assert_eq!(
        closed_after_eose(false, true).await,
        BTreeSet::from([KIND_CONTACT_LIST])
    );
    assert_eq!(
        closed_after_eose(true, true).await,
        BTreeSet::from([KIND_TEXT_NOTE, KIND_CONTACT_LIST])
    );
    assert_eq!(closed_after_eose(false, false).await, BTreeSet::new());
}
