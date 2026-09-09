use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use fava_accounts::{Accounts, SignError, Signer, SignerAvailability, SignerError};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, ManualClock};
use fava_signer_local::LocalSigner;
use nostr::prelude::{
    Event, EventBuilder, Keys, Kind, PublicKey, SignEvent, Timestamp, UnsignedEvent,
};

struct ToggleSigner {
    keys: Keys,
    available: Arc<AtomicBool>,
}

impl Signer for ToggleSigner {
    fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        if self.available.load(Ordering::SeqCst) {
            SignerAvailability::Available
        } else {
            SignerAvailability::Unavailable
        }
    }

    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        self.keys
            .sign_event(event)
            .map_err(|error| SignerError::new(error.to_string()))
    }
}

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

#[test]
fn app_reconstructs_public_keys_then_selects_and_reattaches_a_signer() {
    let keys = Keys::generate();
    let public_key = keys.public_key();
    let accounts = Accounts::new();

    accounts.add_account(public_key).unwrap();
    accounts.select_account(public_key).unwrap();

    let snapshot = accounts.snapshot();
    assert_eq!(snapshot.current(), Some(public_key));
    assert_eq!(snapshot.accounts().len(), 1);
    assert_eq!(snapshot.accounts()[0].public_key(), public_key);
    assert!(!accounts.can_sign_as(public_key));

    accounts
        .replace_signer(Arc::new(LocalSigner::new(keys)))
        .unwrap();
    let event = accounts
        .sign(EventBuilder::new(Kind::TextNote, "reattached"), None)
        .unwrap();

    assert_eq!(event.pubkey, public_key);
    assert!(event.verify_id() && event.verify_signature());
}

#[tokio::test]
async fn direct_and_live_snapshots_publish_committed_availability_changes() {
    let accounts = Accounts::new();
    let keys = Keys::generate();
    let public_key = keys.public_key();
    let available = Arc::new(AtomicBool::new(false));
    accounts
        .add_signer(Arc::new(ToggleSigner {
            keys,
            available: Arc::clone(&available),
        }))
        .unwrap();
    accounts.select_account(public_key).unwrap();
    let mut live = accounts.live();
    let before = accounts.snapshot();
    assert_eq!(before.current(), Some(public_key));
    assert!(!before.account(public_key).unwrap().can_sign());

    available.store(true, Ordering::SeqCst);
    accounts.refresh_signer_availability(public_key).unwrap();
    live.changed().await.unwrap();

    let direct = accounts.snapshot();
    let observed = live.snapshot();
    assert!(Arc::ptr_eq(&direct, &observed));
    assert!(direct.account(public_key).unwrap().can_sign());
    assert!(direct.revision() > before.revision());
}

#[test]
fn idempotent_public_input_does_not_publish_an_owner_revision() {
    let accounts = Accounts::new();
    let keys = Keys::generate();
    let public_key = keys.public_key();
    accounts
        .add_signer(Arc::new(LocalSigner::new(keys.clone())))
        .unwrap();
    accounts.select_account(public_key).unwrap();
    let revision = accounts.snapshot().revision();

    accounts.add_account(public_key).unwrap();
    accounts.select_account(public_key).unwrap();
    accounts.refresh_signer_availability(public_key).unwrap();
    accounts
        .replace_signer(Arc::new(LocalSigner::new(keys)))
        .unwrap();

    assert_eq!(accounts.snapshot().revision(), revision);
}

#[test]
fn live_snapshot_does_not_keep_the_accounts_owner_open() {
    let accounts = Accounts::new();
    let public_key = Keys::generate().public_key();
    accounts.add_account(public_key).unwrap();
    let live = accounts.live();

    drop(accounts);

    assert!(live.is_closed());
    assert_eq!(live.snapshot().accounts()[0].public_key(), public_key);
}

struct DelayedAvailabilitySigner {
    keys: Keys,
    calls: AtomicUsize,
    started: mpsc::Sender<()>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl Signer for DelayedAvailabilitySigner {
    fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return SignerAvailability::Available;
        }
        self.started.send(()).unwrap();
        let (released, wake) = &*self.release;
        let mut released = released.lock().unwrap();
        while !*released {
            released = wake.wait(released).unwrap();
        }
        SignerAvailability::Unavailable
    }

    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        self.keys
            .sign_event(event)
            .map_err(|error| SignerError::new(error.to_string()))
    }
}

#[test]
fn stale_availability_sample_cannot_overwrite_a_replacement_attachment() {
    let keys = Keys::generate();
    let public_key = keys.public_key();
    let accounts = Accounts::new();
    let (started, observed_start) = mpsc::channel();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    accounts
        .add_signer(Arc::new(DelayedAvailabilitySigner {
            keys: keys.clone(),
            calls: AtomicUsize::new(0),
            started,
            release: Arc::clone(&release),
        }))
        .unwrap();
    let refresher = accounts.clone();
    let (returned, observed_return) = mpsc::channel();
    let refresh = thread::spawn(move || {
        let result = refresher.refresh_signer_availability(public_key);
        returned.send(result).unwrap();
    });
    observed_start.recv_timeout(Duration::from_secs(1)).unwrap();

    accounts
        .replace_signer(Arc::new(LocalSigner::new(keys)))
        .unwrap();
    let (released, wake) = &*release;
    *released.lock().unwrap() = true;
    wake.notify_all();

    observed_return
        .recv_timeout(Duration::from_secs(1))
        .expect("availability refresh did not return")
        .unwrap();
    refresh.join().unwrap();
    assert_eq!(
        accounts
            .snapshot()
            .account(public_key)
            .unwrap()
            .signer_availability(),
        Some(SignerAvailability::Available)
    );
}
