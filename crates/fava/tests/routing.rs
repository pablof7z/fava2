//! Routers listed while `Fava` is built, exercised through the whole assembly.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_model::{Delivery, Source, SystemClock};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{MemoryPublicationStore, Publications};
use fava_relay::channel_transport::{ChannelConnection, Control};
use fava_relay::{Decline, OutboundFrame, channel_transport::ChannelTransport};
use fava_router_fallback::Fallback;
use fava_router_outbox::Outbox;
use fava_routing::{Route, Routers};
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl, Tag};

fn relays(route: &Route) -> BTreeSet<RelayUrl> {
    route
        .snapshot()
        .destinations()
        .iter()
        .map(|destination| destination.relay().clone())
        .collect()
}

fn remove_sqlite(path: &Path) {
    let _ = std::fs::remove_file(path);
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        let _ = std::fs::remove_file(sidecar);
    }
}

/// Accepts the connection to `relay`, keeping any other connection attempts pending.
async fn connection(fixture: &mut Control, relay: &RelayUrl) -> ChannelConnection {
    let mut others = Vec::new();
    loop {
        let connect = tokio::time::timeout(Duration::from_secs(2), fixture.connects.recv())
            .await
            .expect("expected a connection attempt")
            .unwrap();
        if &connect.relay == relay {
            drop(others);
            return connect.succeed();
        }
        others.push(connect);
    }
}

async fn relay_list_request(connection: &mut ChannelConnection) -> Vec<Filter> {
    let request = tokio::time::timeout(Duration::from_secs(2), connection.writes.recv())
        .await
        .unwrap()
        .unwrap();
    let filters = match &request.frame {
        OutboundFrame::Req { filters, .. } => filters.clone(),
        frame => panic!("expected a relay-list REQ, got {frame:?}"),
    };
    request.complete();
    filters
}

#[tokio::test]
async fn a_routed_publication_reaches_fallback_at_once_and_keeps_it_after_the_author_list_arrives()
{
    let accounts = Accounts::new();
    let event_path = std::env::temp_dir().join(format!(
        "fava-routing-events-{}.db",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let events = Events::new(
        SqliteEventStore::<SystemClock>::create(&event_path, Default::default()).unwrap(),
    );
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let (transport, mut fixture) = ChannelTransport::new();
    let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
    let fallback: RelayUrl = "wss://fallback.example".parse().unwrap();
    let ordinary: RelayUrl = "wss://ordinary.example".parse().unwrap();
    // The app hands no owner to a router; each router gets the `Fava` being built.
    let fava = Fava::with_transport_and_authentication(
        accounts,
        events.clone(),
        publications,
        transport,
        Arc::new(Decline),
    )
    .routers(|fava| {
        Routers::new()
            .with(Outbox::new(fava, [indexer.clone()]))
            .with(Fallback::new([fallback.clone()]))
    });
    let author = Keys::generate();
    let publication = fava
        .publish(
            EventBuilder::new(Kind::TextNote, "routed")
                .finalize(&author)
                .unwrap(),
        )
        .unwrap();
    let route = publication
        .route()
        .expect("routed publication retains its route");
    assert_eq!(
        relays(&route),
        BTreeSet::from([fallback.clone()]),
        "nothing covers the author yet, so fallback does at once"
    );

    let mut discovery = connection(&mut fixture, &indexer).await;
    assert_eq!(
        relay_list_request(&mut discovery).await,
        vec![
            Filter::new()
                .kind(Kind::RelayList)
                .author(author.public_key())
        ],
        "Outbox asks the indexer about the author, whose list is not cached"
    );

    events
        .accept(&[Delivery {
            event: Arc::new(
                EventBuilder::new(Kind::RelayList, "")
                    .tag(Tag::parse(["r", ordinary.as_str(), "write"]).unwrap())
                    .finalize(&author)
                    .unwrap(),
            ),
            source: Source::Relay(indexer),
            searches: Default::default(),
        }])
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let selected = publication
                .current()
                .unwrap()
                .destinations()
                .map(|destination| destination.relay().clone())
                .collect::<BTreeSet<_>>();
            if selected == BTreeSet::from([fallback.clone(), ordinary.clone()]) {
                break;
            }
            assert!(publication.changed().await);
        }
    })
    .await
    .expect("the author's own relay is added and fallback stays");
    assert_eq!(relays(&route), BTreeSet::from([fallback, ordinary]));
    fava.shutdown().await;
    drop(route);
    drop(publication);
    drop(fava);
    drop(events);
    remove_sqlite(&event_path);
}

#[tokio::test]
async fn shutting_down_fava_with_an_outbox_lookup_open_releases_every_owner_and_connection() {
    let path = std::env::temp_dir().join(format!(
        "fava-routing-release-{}.db",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let accounts = Accounts::new();
    let events =
        Events::new(SqliteEventStore::<SystemClock>::create(&path, Default::default()).unwrap());
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let (transport, mut fixture) = ChannelTransport::new();
    let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
    let fava = Fava::with_transport_and_authentication(
        accounts,
        events,
        publications,
        transport,
        Arc::new(Decline),
    )
    .routers(|fava| Routers::new().with(Outbox::new(fava, [indexer.clone()])));
    let author = Keys::generate().public_key();
    let subscription = fava
        .subscribe(Filter::new().kind(Kind::TextNote).author(author))
        .unwrap();
    let mut discovery = connection(&mut fixture, &indexer).await;
    assert_eq!(
        relay_list_request(&mut discovery).await,
        vec![Filter::new().kind(Kind::RelayList).author(author)]
    );
    drop(subscription);
    let done = fava.shutdown();
    drop(fava);
    done.await;
    let _ = tokio::time::timeout(Duration::from_secs(2), discovery.closed)
        .await
        .expect("the indexer connection is released");
    assert!(
        SqliteEventStore::<SystemClock>::open(&path, Default::default()).is_ok(),
        "no router keeps the event store alive after Fava is gone"
    );
    remove_sqlite(&path);
}
