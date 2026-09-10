use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_publications::{DeliveryState, MemoryPublicationStore, Publications};
use fava_queries::Query;
use fava_relays::{RelayDocumentState, RelayInitialResponseOutcome, RelayReadPhase};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};

/// Opt-in real-relay proof. The caller owns and bounds the disposable relay.
#[tokio::test]
async fn public_fava_api_round_trips_through_an_autonomous_relay() {
    let Ok(raw_relay) = std::env::var("FAVA_TEST_RELAY_URL") else {
        return;
    };
    let relay: RelayUrl = raw_relay
        .parse()
        .expect("FAVA_TEST_RELAY_URL must be a relay URL");

    let accounts = Accounts::new();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let fava = Fava::new(accounts, events, publications);

    let document = fava.relay_document(relay.clone());
    let mut document_live = document.live();
    tokio::time::timeout(Duration::from_secs(10), async {
        while matches!(document.snapshot().as_ref(), RelayDocumentState::Loading) {
            document_live
                .changed()
                .await
                .expect("NIP-11 document observation closed");
        }
    })
    .await
    .expect("NIP-11 document operation exceeded its deadline");
    assert!(matches!(
        document.snapshot().as_ref(),
        RelayDocumentState::Present(_)
    ));

    // The identity exists only for this test process and is never printed.
    let event = EventBuilder::new(
        Kind::TextNote,
        format!("fava autonomous relay proof {}", std::process::id()),
    )
    .finalize(&Keys::generate())
    .unwrap();
    let publication = fava.to([relay.clone()]).publish(event.clone()).unwrap();
    let mut publication_changes = publication.subscribe_changes();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if publication
                .current()
                .unwrap()
                .deliveries()
                .any(|delivery| delivery.state() == DeliveryState::Accepted)
            {
                break;
            }
            publication_changes
                .changed()
                .await
                .expect("publication observation closed");
        }
    })
    .await
    .expect("relay did not acknowledge the Fava publication");

    let subscription = fava
        .subscribe(Query::only_from([Filter::new().id(event.id)], [relay]))
        .unwrap();
    let mut subscription_live = subscription.live();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if subscription
                .snapshot()
                .accepted()
                .values()
                .iter()
                .any(|value| value.value().id == event.id)
            {
                break;
            }
            assert!(
                subscription_live.changed().await.is_ok(),
                "subscription observation closed"
            );
        }
    })
    .await
    .expect("Fava relay read did not accept the exact published event");

    fava.shutdown().await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while !document_live.is_closed() {
            let _ = document_live.changed().await;
        }
    })
    .await
    .expect("Fava shutdown did not close the retained relay document observation");
    assert!(document_live.is_closed());
}

/// Opt-in bounded relay read. It never constructs or sends an event.
#[tokio::test]
async fn relay_read_is_bounded_and_read_only() {
    let Ok(raw_relay) = std::env::var("FAVA_READ_RELAY") else {
        return;
    };
    let relay: RelayUrl = raw_relay
        .parse()
        .expect("FAVA_READ_RELAY must be a relay URL");
    let accounts = Accounts::new();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let fava = Fava::new(accounts, events, publications);
    let since = Timestamp::from_secs(Timestamp::now().as_secs().saturating_sub(3_600));
    let read = fava.relay_read(
        relay,
        [Filter::new().kind(Kind::TextNote).since(since).limit(20)],
    );
    let mut live = read.live();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let state = read.snapshot();
            if let Some(response) = state
                .processed_initial_response
                .as_ref()
                .filter(|response| response.attempt == state.attempt)
            {
                match &response.outcome {
                    RelayInitialResponseOutcome::Succeeded => break,
                    RelayInitialResponseOutcome::AcceptanceFailed(failure) => {
                        panic!("relay initial response failed locally: {failure:?}")
                    }
                }
            }
            if let RelayReadPhase::Ended(end) = &state.phase {
                panic!("relay read ended before EOSE: {end:?}");
            }
            live.changed().await.expect("relay read observation closed");
        }
    })
    .await
    .expect("relay initial response exceeded ten seconds");
    let state = read.snapshot();
    let response = state
        .processed_initial_response
        .as_ref()
        .filter(|response| response.attempt == state.attempt)
        .expect("successful current-attempt initial response disappeared");
    assert!(response.response.eose_received);
    assert_eq!(response.outcome, RelayInitialResponseOutcome::Succeeded);
    fava.shutdown().await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while !live.is_closed() {
            let _ = live.changed().await;
        }
    })
    .await
    .expect("Fava shutdown did not close the retained relay read observation");
    assert!(live.is_closed());
}
