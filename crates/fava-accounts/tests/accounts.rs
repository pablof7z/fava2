use std::sync::Arc;
use std::thread;

use fava_accounts::{Accounts, SignError};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Keys, Kind, Timestamp};

#[test]
fn selected_and_overridden_accounts_sign_concurrently_without_changing_selection() {
    let accounts = Accounts::new();
    let alice = Keys::generate();
    let bob = Keys::generate();
    accounts
        .add_signer(Arc::new(LocalSigner::new(alice.clone())))
        .unwrap();
    accounts
        .add_signer(Arc::new(LocalSigner::new(bob.clone())))
        .unwrap();
    accounts.select_account(alice.public_key()).unwrap();

    let first = accounts.clone();
    let alice_key = alice.public_key();
    let first = thread::spawn(move || {
        first
            .sign(EventBuilder::new(Kind::TextNote, "alice"), Some(alice_key))
            .unwrap()
    });
    let second = accounts.clone();
    let bob_key = bob.public_key();
    let second = thread::spawn(move || {
        second
            .sign(EventBuilder::new(Kind::TextNote, "bob"), Some(bob_key))
            .unwrap()
    });

    assert_eq!(first.join().unwrap().pubkey, alice.public_key());
    assert_eq!(second.join().unwrap().pubkey, bob.public_key());
    assert_eq!(accounts.current_account(), Some(alice.public_key()));
}

#[test]
fn direct_signing_does_not_accept_an_event() {
    let accounts = Accounts::new();
    let keys = Keys::generate();
    let public_key = keys.public_key();
    accounts
        .add_signer(Arc::new(LocalSigner::new(keys)))
        .unwrap();
    accounts.select_account(public_key).unwrap();
    let event = accounts
        .sign(EventBuilder::new(Kind::TextNote, "direct"), None)
        .unwrap();
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(1)),
    )
    .unwrap();

    assert!(events.current().unwrap().record(&event.id).is_none());
}

#[test]
fn absent_or_unselected_accounts_cannot_sign() {
    let accounts = Accounts::new();
    assert_eq!(
        accounts.sign(EventBuilder::new(Kind::TextNote, "missing"), None),
        Err(SignError::NoCurrentAccount)
    );
}
