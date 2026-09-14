use std::collections::BTreeSet;
use std::time::Duration;

use fava::{Fava, Results};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{AcceptanceError, Events, ManualClock, RelayUrl};
use fava_live::Live;
use fava_publications::{MemoryPublicationStore, Publications};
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

fn ids(results: &Results) -> BTreeSet<String> {
    results.events.keys().map(|id| id.to_hex()).collect()
}

/// Reads the results until `done` holds, waking on each change.
async fn wait_for(
    live: &mut Live<Results>,
    done: impl Fn(&Results) -> bool,
    description: &str,
) -> Results {
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let results = live.snapshot();
            if done(&results) {
                return (*results).clone();
            }
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{description} was not observed"))
}

async fn run() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let other_relay = RelayUrl::parse("wss://elsewhere.example").unwrap();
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
    // No routers are installed, so the subscription asks no relay: relay
    // URLs below are only the source each event is accepted from.
    let fava = Fava::new(accounts, events, publications);
    let subscription = fava
        .subscribe(Filter::new().kind(REPLACEABLE_KIND))
        .unwrap();
    let mut live = subscription.live();
    let events_revision = || fava.events().current().unwrap().revision();

    let initial = live.snapshot();
    assert!(initial.events.is_empty());
    assert!(initial.relays.is_empty());
    println!(
        "initial events_revision={} ids={:?}",
        events_revision().get(),
        ids(&initial)
    );

    // Results come from the event cache, whatever relay (or none) an event
    // was accepted from.
    let alice = keys(1);
    let old = signed(&alice, 101, "old winner", vec![]);
    fava.accept(old.clone(), None).unwrap();
    let accepted = wait_for(
        &mut live,
        |results| ids(results) == BTreeSet::from([old.id.to_hex()]),
        "acceptance without a relay",
    )
    .await;
    println!(
        "acceptance events_revision={} ids={:?}",
        events_revision().get(),
        ids(&accepted)
    );

    let before_duplicate = events_revision();
    fava.accept(old.clone(), None).unwrap();
    assert_eq!(events_revision(), before_duplicate);
    assert_eq!(ids(&live.snapshot()), BTreeSet::from([old.id.to_hex()]));

    // Seeing the same event on a relay adds no second match.
    fava.accept(old.clone(), Some(relay.clone())).unwrap();
    let occurred = live.snapshot();
    assert_eq!(ids(&occurred), BTreeSet::from([old.id.to_hex()]));
    println!(
        "occurrence events_revision={} ids={:?}",
        events_revision().get(),
        ids(&occurred)
    );

    let newer = signed(&alice, 102, "new winner", vec![]);
    fava.accept(newer.clone(), Some(relay.clone())).unwrap();
    let replaced = wait_for(
        &mut live,
        |results| ids(results) == BTreeSet::from([newer.id.to_hex()]),
        "replacement",
    )
    .await;
    println!(
        "replacement events_revision={} ids={:?}",
        events_revision().get(),
        ids(&replaced)
    );

    let deletion = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::event(newer.id))
        .custom_created_at(Timestamp::from_secs(103))
        .finalize(&alice)
        .unwrap();
    fava.accept(deletion, Some(relay.clone())).unwrap();
    let deleted = wait_for(&mut live, |results| results.events.is_empty(), "deletion").await;
    println!(
        "deletion events_revision={} ids={:?}",
        events_revision().get(),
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
    let ready = wait_for(
        &mut live,
        |results| ids(results) == BTreeSet::from([expiring.id.to_hex()]),
        "expiring event",
    )
    .await;
    println!(
        "expiry-ready events_revision={} ids={:?}",
        events_revision().get(),
        ids(&ready)
    );

    // An event the filter does not select advances Events and leaves the
    // results alone.
    let unselected = EventBuilder::new(Kind::TextNote, "not selected")
        .custom_created_at(Timestamp::from_secs(105))
        .finalize(&keys(3))
        .unwrap();
    let ids_before = ids(&live.snapshot());
    let before_unselected = events_revision();
    fava.accept(unselected, Some(other_relay)).unwrap();
    assert!(events_revision() > before_unselected);
    assert_eq!(ids(&live.snapshot()), ids_before);

    let mut invalid_signature = signed(&keys(4), 106, "invalid", vec![]);
    invalid_signature.sig = signed(&keys(5), 106, "other", vec![]).sig;
    let events_before = events_revision();
    assert!(matches!(
        fava.accept(invalid_signature, None),
        Err(AcceptanceError::BadSignature)
    ));
    assert_eq!(events_revision(), events_before);
    assert_eq!(ids(&live.snapshot()), ids_before);

    let expected_expiry_revision = events_revision().get() + 1;
    clock.set(Timestamp::from_secs(110));
    let expired = wait_for(&mut live, |results| results.events.is_empty(), "expiry").await;
    assert_eq!(events_revision().get(), expected_expiry_revision);
    println!(
        "expiry events_revision={} ids={:?}",
        events_revision().get(),
        ids(&expired)
    );
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    run().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use fava::{RelayReply, RelayStatus, Request};
    use fava_relay::{Decline, InboundFrame, OutboundFrame, channel_transport::ChannelTransport};

    #[tokio::test]
    async fn public_lifecycle() {
        super::run().await;
    }

    #[tokio::test]
    async fn only_from_relay_eose_wakes_without_changing_results() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let accounts = fava_accounts::Accounts::new();
        let events = Events::with_clock(
            MemoryEventStore::with_change_limit(16),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        let publications = Publications::with_clock(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Decline),
        );
        let subscription = fava
            .subscribe(
                Request::new([Filter::new().kind(REPLACEABLE_KIND)])
                    .only_from(Live::fixed(BTreeSet::from([relay.clone()]))),
            )
            .unwrap();
        let mut live = subscription.live();
        let before = live.snapshot();
        assert!(before.events.is_empty());
        assert!(before.relays.get(&relay).is_none_or(|reply| !reply.eose));

        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let write = connection.writes.recv().await.unwrap();
        let subscription_id = match &write.frame {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id.clone(),
            other => panic!("expected REQ, got {other:?}"),
        };
        write.complete();
        // The REQ is out and the relay has not answered yet.
        let asked = live.snapshot();
        let reply = asked.relays.get(&relay).unwrap();
        assert_eq!(reply.filters, [Filter::new().kind(REPLACEABLE_KIND)]);
        assert_eq!(reply.status, RelayStatus::Asked);
        assert!(!reply.eose);
        assert!(reply.closed.is_none());
        let events_revision = fava.events().current().unwrap().revision();
        let ids_before = ids(&before);
        connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();

        let after = wait_for(
            &mut live,
            |results| results.relays.get(&relay).is_some_and(|reply| reply.eose),
            "the only_from relay's EOSE",
        )
        .await;
        assert_eq!(
            after.relays.get(&relay),
            Some(&RelayReply {
                filters: vec![Filter::new().kind(REPLACEABLE_KIND)],
                status: RelayStatus::Eosed,
                eose: true,
                closed: None
            })
        );
        assert_eq!(fava.events().current().unwrap().revision(), events_revision);
        assert_eq!(ids(&after), ids_before);
    }
}
