use std::collections::BTreeSet;
use std::time::Duration;

use fava::Fava;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{AcceptanceError, Events, ManualClock, RelayUrl};
use fava_publications::{MemoryPublicationStore, Publications};
use fava_queries::Query;
use fava_subscriptions::SubscriptionState;
use nostr::prelude::{Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp};

const REPLACEABLE_KIND: Kind = Kind::Custom(10_001);

fn signed(keys: &Keys, at: u64, content: &str, tags: Vec<Tag>) -> Event {
    EventBuilder::new(REPLACEABLE_KIND, content)
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(keys)
        .expect("sign event")
}

fn keys(number: u8) -> Keys {
    Keys::parse(&format!("{number:064x}")).expect("fixed valid proof key")
}

fn ids(state: &SubscriptionState<Event>) -> BTreeSet<String> {
    state
        .accepted()
        .values()
        .iter()
        .map(|value| value.value().id.to_hex())
        .collect()
}

async fn run() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let wrong_relay = RelayUrl::parse("wss://elsewhere.example").unwrap();
    let clock = ManualClock::new(Timestamp::from_secs(100));
    let accounts = fava_accounts::Accounts::new();
    let events =
        Events::with_clock(MemoryEventStore::with_change_limit(16), clock.clone()).unwrap();
    let publications = Publications::with_clock(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let fava = Fava::new(accounts, events, publications);
    let handle = fava
        .subscribe(Query::only_from(
            [Filter::new().kind(REPLACEABLE_KIND)],
            [relay.clone()],
        ))
        .unwrap();
    let mut live = handle.live();

    let initial = handle.snapshot();
    assert!(initial.accepted().values().is_empty());
    println!(
        "initial events_revision={} subscription_revision={} ids={:?}",
        initial.events_revision().get(),
        initial.revision().get(),
        ids(&initial)
    );

    let alice = keys(1);
    let old = signed(&alice, 101, "old winner", vec![]);
    fava.accept(old.clone(), None).unwrap();
    assert!(handle.snapshot().accepted().values().is_empty());
    println!(
        "acceptance events_revision={} subscription_revision={} ids={:?}",
        fava.events().current().unwrap().revision().get(),
        handle.snapshot().revision().get(),
        ids(&handle.snapshot())
    );

    let before_duplicate = fava.events().current().unwrap().revision();
    fava.accept(old.clone(), None).unwrap();
    assert_eq!(
        fava.events().current().unwrap().revision(),
        before_duplicate
    );

    fava.accept(old.clone(), Some(relay.clone())).unwrap();
    live.changed().await.unwrap();
    let occurred = handle.snapshot();
    assert_eq!(ids(&occurred), BTreeSet::from([old.id.to_hex()]));
    println!(
        "occurrence events_revision={} subscription_revision={} ids={:?}",
        occurred.events_revision().get(),
        occurred.revision().get(),
        ids(&occurred)
    );

    let newer = signed(&alice, 102, "new winner", vec![]);
    fava.accept(newer.clone(), Some(relay.clone())).unwrap();
    live.changed().await.unwrap();
    let replaced = handle.snapshot();
    assert_eq!(ids(&replaced), BTreeSet::from([newer.id.to_hex()]));
    println!(
        "replacement events_revision={} subscription_revision={} ids={:?}",
        replaced.events_revision().get(),
        replaced.revision().get(),
        ids(&replaced)
    );

    let deletion = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(newer.id))
        .custom_created_at(Timestamp::from_secs(103))
        .finalize(&alice)
        .unwrap();
    fava.accept(deletion, Some(relay.clone())).unwrap();
    live.changed().await.unwrap();
    let deleted = handle.snapshot();
    assert!(deleted.accepted().values().is_empty());
    println!(
        "deletion events_revision={} subscription_revision={} ids={:?}",
        deleted.events_revision().get(),
        deleted.revision().get(),
        ids(&deleted)
    );

    let bob = keys(2);
    let expiring = signed(
        &bob,
        104,
        "expires",
        vec![Tag::parse(["expiration", "110"]).unwrap()],
    );
    fava.accept(expiring.clone(), Some(relay.clone())).unwrap();
    live.changed().await.unwrap();
    assert_eq!(
        ids(&handle.snapshot()),
        BTreeSet::from([expiring.id.to_hex()])
    );
    println!(
        "expiry-ready events_revision={} subscription_revision={} ids={:?}",
        handle.snapshot().events_revision().get(),
        handle.snapshot().revision().get(),
        ids(&handle.snapshot())
    );

    let wrong_source = signed(&keys(3), 105, "wrong source", vec![]);
    let accepted_before = ids(&handle.snapshot());
    fava.accept(wrong_source, Some(wrong_relay)).unwrap();
    tokio::task::yield_now().await;
    assert_eq!(ids(&handle.snapshot()), accepted_before);

    let mut invalid_signature = signed(&keys(4), 106, "invalid", vec![]);
    invalid_signature.sig = signed(&keys(5), 106, "other", vec![]).sig;
    let events_before = fava.events().current().unwrap().revision();
    assert!(matches!(
        fava.accept(invalid_signature, None),
        Err(AcceptanceError::BadSignature)
    ));
    assert_eq!(fava.events().current().unwrap().revision(), events_before);

    clock.set(Timestamp::from_secs(110));
    let expired = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            live.changed().await.unwrap();
            let state = handle.snapshot();
            if state.accepted().values().is_empty() {
                return state;
            }
        }
    })
    .await
    .expect("expiry update");
    println!(
        "expiry events_revision={} subscription_revision={} ids={:?}",
        expired.events_revision().get(),
        expired.revision().get(),
        ids(&expired)
    );

    assert!(
        tokio::time::timeout(Duration::from_millis(10), live.changed())
            .await
            .is_err(),
        "no false wake after the complete lifecycle"
    );
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    run().await;
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn public_lifecycle() {
        super::run().await;
    }
}
