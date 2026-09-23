use std::collections::BTreeSet;
use std::time::Duration;

use fava::{Fava, ReqState, Request, Scope, Sources};
use fava_accounts::Accounts;
use fava_event_model::SystemClock;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{MemoryPublicationStore, Publications};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

fn event_owner(name: &str) -> Events {
    let path =
        std::env::temp_dir().join(format!("fava-autonomous-{name}-{}.db", std::process::id()));
    Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap())
}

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
    let events = event_owner("round-trip");
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let fava = Fava::new(accounts, events, publications);

    let document = fava.relays().relay(relay.clone()).nip11();
    tokio::time::timeout(Duration::from_secs(10), async {
        while document.snapshot().is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("NIP-11 document fetch exceeded its deadline");
    assert!(matches!(document.snapshot().as_ref(), Some(Ok(_))));

    // The identity exists only for this test process and is never printed.
    let event = EventBuilder::new(
        Kind::TextNote,
        format!("fava autonomous relay proof {}", std::process::id()),
    )
    .finalize(&Keys::generate())
    .unwrap();
    let publication = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap()
        .publish(event.clone())
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if publication
                .current()
                .unwrap()
                .answers()
                .any(|(_, answer)| matches!(answer, fava::Sent::Accepted { .. }))
            {
                break;
            }
            assert!(
                publication.changed().await,
                "publication observation closed"
            );
        }
    })
    .await
    .expect("relay did not acknowledge the Fava publication");

    let subscription = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay])),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap()
        .subscribe(Request::new([Filter::new().id(event.id)]))
        .unwrap();
    let results = subscription.live();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !results.snapshot().events.contains_key(&event.id) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Fava did not read back the exact published event");

    fava.shutdown().await;
}

/// Opt-in bounded relay read. It never constructs or sends an event.
#[tokio::test]
async fn reading_a_relay_is_bounded_and_read_only() {
    let Ok(raw_relay) = std::env::var("FAVA_READ_RELAY") else {
        return;
    };
    let relay: RelayUrl = raw_relay
        .parse()
        .expect("FAVA_READ_RELAY must be a relay URL");
    let accounts = Accounts::new();
    let events = event_owner("read-only");
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let fava = Fava::new(accounts, events, publications);
    let since = Timestamp::from_secs(Timestamp::now().as_secs().saturating_sub(3_600));
    let req = fava
        .relays()
        .relay(relay)
        .req([Filter::new().kind(Kind::TextNote).since(since).limit(20)]);
    let mut live = req.state();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match (*live.snapshot()).clone() {
                ReqState::Eosed => return,
                ReqState::Closed(message) => panic!("relay closed the REQ: {message}"),
                ReqState::WaitingRelay | ReqState::Asked => {}
            }
            let _ = live.changed().await;
        }
    })
    .await
    .expect("relay initial response exceeded ten seconds");
    fava.shutdown().await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while !live.is_closed() {
            let _ = live.changed().await;
        }
    })
    .await
    .expect("Fava shutdown did not end the REQ");
}
