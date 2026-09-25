use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fava::{Fava, FavaHandle, Scope, Sources, Update};
use fava_accounts::Accounts;
use fava_event_model::SystemClock;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{MemoryPublicationStore, Publications, PublishError};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Filter, Keys, Kind, RelayUrl};

static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);
type App = Fava<MemoryPublicationStore>;

fn app() -> App {
    let accounts = Accounts::new();
    let path = std::env::temp_dir().join(format!(
        "fava-scoped-api-{}-{}.db",
        std::process::id(),
        NEXT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let events =
        Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap());
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    Fava::new(accounts, events, publications)
}

fn clone_handle(handle: &FavaHandle<MemoryPublicationStore>) -> FavaHandle<MemoryPublicationStore> {
    handle.clone()
}

#[tokio::test]
async fn scoped_surface_has_one_snapshot_handle_and_six_operations() {
    let fava = app();
    let clone = fava.clone();
    let bob = Keys::generate();
    let relay: RelayUrl = "wss://relay.example".parse().unwrap();
    fava.accounts()
        .add_signer(Arc::new(LocalSigner::new(bob.clone())))
        .unwrap();

    fava.apply(Scope {
        sources: Sources {
            cache: Some(false),
            ..Default::default()
        },
        ..Default::default()
    })
    .unwrap();
    let handle = clone
        .scoped(Scope {
            account: Update::set(Some(bob.public_key())),
            sources: Sources {
                relays: Some(false),
                on_relays: Some(BTreeSet::from([relay.clone()])),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                ..Default::default()
            },
        })
        .unwrap();
    let cloned = clone_handle(&handle);
    let filter = Filter::new().kind(Kind::TextNote);

    let signed = cloned
        .sign(EventBuilder::new(Kind::TextNote, "sign"))
        .unwrap();
    assert_eq!(signed.pubkey, bob.public_key());
    assert!(matches!(
        handle.publish(EventBuilder::new(Kind::TextNote, "publish")),
        Err(PublishError::NoDeliveryPath { .. })
    ));
    assert!(
        handle
            .query(std::slice::from_ref(&filter))
            .unwrap()
            .is_empty()
    );
    assert_eq!(handle.count(std::slice::from_ref(&filter)).unwrap(), 0);
    let _watch = handle.watch(vec![filter.clone()]).unwrap();
    let _subscription = handle.subscribe(filter.clone()).unwrap();

    let _temporary_subscription = fava
        .scoped(Scope {
            sources: Sources {
                relays: Some(false),
                cache: Some(false),
                ..Default::default()
            },
            ..Default::default()
        })
        .unwrap()
        .subscribe(filter)
        .unwrap();

    fava.shutdown().await;
}
