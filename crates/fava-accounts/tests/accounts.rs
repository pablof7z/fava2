use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak, mpsc};
use std::thread;
use std::time::Duration;
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Wake, Waker},
};

use fava_accounts::{AccountError, Accounts, SignError, Signer, SignerAvailability, SignerError};
use fava_event_model::ManualClock;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_signer_local::LocalSigner;
use nostr::prelude::{
    Event, EventBuilder, Filter, FinalizeUnsignedEvent, Keys, Kind, PublicKey, SignEvent,
    Timestamp, UnsignedEvent,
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
    let path = std::env::temp_dir().join(format!(
        "fava-accounts-{}-{}.db",
        std::process::id(),
        event.id
    ));
    let events = Events::new(
        SqliteEventStore::create(path, ManualClock::new(Timestamp::from_secs(1))).unwrap(),
    );

    let (_, opening) = events.watch(vec![Filter::new().id(event.id)]).unwrap();
    assert!(opening.is_empty());
}

type Signing = Option<Result<Event, SignError>>;

/// Waits until the request gives a result or closes without one.
async fn wait_for_request(live: &mut fava_live::Live<Signing>) -> Arc<Signing> {
    loop {
        let state = live.snapshot();
        if state.is_some() || live.is_closed() {
            return state;
        }
        tokio::time::timeout(Duration::from_secs(2), live.changed())
            .await
            .expect("signing request did not change")
            .ok();
    }
}

#[tokio::test]
async fn wait_and_sign_fixes_author_and_resumes_when_signer_arrives() {
    let accounts = Accounts::new();
    let alice = Keys::generate();
    let bob = Keys::generate();
    accounts
        .add_signer(Arc::new(LocalSigner::new(alice.clone())))
        .unwrap();
    accounts.select_account(alice.public_key()).unwrap();

    let builder = EventBuilder::new(Kind::TextNote, "fixed Bob event");
    let request = accounts.wait_and_sign(builder, bob.public_key());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        request.snapshot().as_ref(),
        &None,
        "nothing while Bob's signer is missing"
    );

    accounts
        .add_signer(Arc::new(LocalSigner::new(bob.clone())))
        .unwrap();
    let mut live = request.live();
    let state = wait_for_request(&mut live).await;
    let Some(Ok(event)) = state.as_ref() else {
        panic!("unexpected signing result: {state:?}");
    };
    assert_eq!(event.pubkey, bob.public_key());
    assert_eq!(event.kind, Kind::TextNote);
    assert_eq!(event.content, "fixed Bob event");
    assert_eq!(accounts.current_account(), Some(alice.public_key()));
}

struct RejectSigner(PublicKey);

impl Signer for RejectSigner {
    fn public_key(&self) -> PublicKey {
        self.0
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("user rejected"))
    }
}

struct WrongAuthorSigner {
    advertised: PublicKey,
    actual: Keys,
}

struct WrongEventSigner(Keys);

impl Signer for WrongEventSigner {
    fn public_key(&self) -> PublicKey {
        self.0.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        self.0
            .sign_event(
                EventBuilder::new(Kind::TextNote, "different")
                    .finalize_unsigned(self.0.public_key()),
            )
            .map_err(|error| SignerError::new(error.to_string()))
    }
}

impl Signer for WrongAuthorSigner {
    fn public_key(&self) -> PublicKey {
        self.advertised
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        let builder = EventBuilder::new(event.kind, event.content).tags(event.tags);
        self.actual
            .sign_event(builder.finalize_unsigned(self.actual.public_key()))
            .map_err(|error| SignerError::new(error.to_string()))
    }
}

#[tokio::test]
async fn wait_and_sign_reports_rejection_and_wrong_author() {
    let rejected_key = Keys::generate().public_key();
    let accounts = Accounts::new();
    accounts
        .add_signer(Arc::new(RejectSigner(rejected_key)))
        .unwrap();
    let rejected =
        accounts.wait_and_sign(EventBuilder::new(Kind::TextNote, "reject"), rejected_key);
    let rejected = wait_for_request(&mut rejected.live()).await;
    assert!(matches!(
        rejected.as_ref(),
        Some(Err(SignError::Signer(error))) if error.to_string() == "user rejected"
    ));

    let expected = Keys::generate().public_key();
    let actual = Keys::generate();
    accounts
        .add_signer(Arc::new(WrongAuthorSigner {
            advertised: expected,
            actual: actual.clone(),
        }))
        .unwrap();
    let wrong = accounts.wait_and_sign(EventBuilder::new(Kind::TextNote, "wrong"), expected);
    let wrong = wait_for_request(&mut wrong.live()).await;
    assert_eq!(
        wrong.as_ref(),
        &Some(Err(SignError::WrongAuthor {
            expected,
            actual: actual.public_key(),
        }))
    );

    let changed = Keys::generate();
    accounts
        .add_signer(Arc::new(WrongEventSigner(changed.clone())))
        .unwrap();
    let wrong_event = accounts.wait_and_sign(
        EventBuilder::new(Kind::TextNote, "requested"),
        changed.public_key(),
    );
    let wrong_event = wait_for_request(&mut wrong_event.live()).await;
    assert_eq!(wrong_event.as_ref(), &Some(Err(SignError::WrongEvent)));
}

struct BlockingSigner {
    keys: Keys,
    started: mpsc::Sender<()>,
    release: Arc<(Mutex<bool>, Condvar)>,
}

impl Signer for BlockingSigner {
    fn public_key(&self) -> PublicKey {
        self.keys.public_key()
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
        self.started.send(()).unwrap();
        let (released, wake) = &*self.release;
        let mut released = released.lock().unwrap();
        while !*released {
            released = wake.wait(released).unwrap();
        }
        self.keys
            .sign_event(event)
            .map_err(|error| SignerError::new(error.to_string()))
    }
}

#[tokio::test]
async fn slow_signing_is_independent_and_release_ignores_its_late_result() {
    let accounts = Accounts::new();
    let alice = Keys::generate();
    let bob = Keys::generate();
    let (started, observed_start) = mpsc::channel();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    accounts
        .add_signer(Arc::new(BlockingSigner {
            keys: alice.clone(),
            started,
            release: Arc::clone(&release),
        }))
        .unwrap();
    accounts
        .add_signer(Arc::new(LocalSigner::new(bob.clone())))
        .unwrap();

    let alice_request = accounts.wait_and_sign(
        EventBuilder::new(Kind::TextNote, "slow Alice"),
        alice.public_key(),
    );
    tokio::task::spawn_blocking(move || observed_start.recv_timeout(Duration::from_secs(2)))
        .await
        .unwrap()
        .expect("Alice signer did not start");

    let bob_request = accounts.wait_and_sign(
        EventBuilder::new(Kind::TextNote, "ready Bob"),
        bob.public_key(),
    );
    let bob_state = wait_for_request(&mut bob_request.live()).await;
    assert!(matches!(bob_state.as_ref(), Some(Ok(_))));

    let mut alice_final = alice_request.release();
    let (released, wake) = &*release;
    *released.lock().unwrap() = true;
    wake.notify_all();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !alice_final.is_closed() {
            alice_final.changed().await.ok();
        }
    })
    .await
    .expect("released request did not close");
    assert_eq!(
        alice_final.snapshot().as_ref(),
        &None,
        "the late result of a released request is ignored"
    );
}

#[tokio::test]
async fn shutdown_waits_for_actual_blocking_signer_work() {
    let accounts = Accounts::new();
    let keys = Keys::generate();
    let (started, observed_start) = mpsc::channel();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    accounts
        .add_signer(Arc::new(BlockingSigner {
            keys: keys.clone(),
            started,
            release: Arc::clone(&release),
        }))
        .unwrap();
    let request = accounts.wait_and_sign(
        EventBuilder::new(Kind::TextNote, "shutdown"),
        keys.public_key(),
    );
    tokio::task::spawn_blocking(move || observed_start.recv_timeout(Duration::from_secs(2)))
        .await
        .unwrap()
        .expect("signer did not start");

    let mut shutdown = std::pin::pin!(accounts.shutdown());
    let waker = Waker::noop();
    assert!(
        shutdown
            .as_mut()
            .poll(&mut Context::from_waker(waker))
            .is_pending()
    );
    assert!(accounts.is_shutdown());

    let (released, wake) = &*release;
    *released.lock().unwrap() = true;
    wake.notify_all();
    tokio::time::timeout(Duration::from_secs(2), shutdown)
        .await
        .expect("shutdown did not wait for signer destruction");
    assert_eq!(request.snapshot().as_ref(), &None);
    assert!(request.live().is_closed());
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

const OWNER_TRANSITION_BOUND: Duration = Duration::from_secs(2);

struct Reenter {
    progress: mpsc::Sender<&'static str>,
    call: Box<dyn Fn() + Send + Sync>,
}

impl Wake for Reenter {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.progress.send("callback entered").unwrap();
        (self.call)();
        self.progress.send("callback returned").unwrap();
    }
}

fn arm_reentry<F: Future>(
    future: Pin<&mut F>,
    progress: mpsc::Sender<&'static str>,
    call: impl Fn() + Send + Sync + 'static,
) {
    let waker = Waker::from(Arc::new(Reenter {
        progress,
        call: Box::new(call),
    }));
    assert!(future.poll(&mut Context::from_waker(&waker)).is_pending());
}

fn assert_reentry_returns(run: impl FnOnce(mpsc::Sender<&'static str>) + Send + 'static) {
    let (progress_tx, progress_rx) = mpsc::channel();
    std::thread::spawn(move || run(progress_tx));

    assert_eq!(
        progress_rx.recv_timeout(OWNER_TRANSITION_BOUND),
        Ok("callback entered")
    );
    assert_eq!(
        progress_rx.recv_timeout(OWNER_TRANSITION_BOUND),
        Ok("callback returned"),
        "synchronous observer callback did not return after reentering its owner"
    );
    assert_eq!(
        progress_rx.recv_timeout(OWNER_TRANSITION_BOUND),
        Ok("outer transition returned"),
        "outer owner transition did not return after observer reentry"
    );
}

#[test]
fn accounts_observer_can_reenter_accounts() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let reentrant = accounts.clone();
        let mut live = accounts.live();
        let mut changed = std::pin::pin!(live.changed());
        arm_reentry(changed.as_mut(), progress.clone(), move || {
            reentrant.clear_current_account().unwrap();
        });

        accounts.add_account(Keys::generate().public_key()).unwrap();
        progress.send("outer transition returned").unwrap();
    });
}

struct DropReenterSigner {
    public_key: PublicKey,
    progress: mpsc::Sender<&'static str>,
    callback: Weak<dyn Fn() + Send + Sync>,
}

impl Drop for DropReenterSigner {
    fn drop(&mut self) {
        self.progress.send("callback entered").unwrap();
        self.callback.upgrade().unwrap()();
        self.progress.send("callback returned").unwrap();
    }
}

impl Signer for DropReenterSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("unused test signer"))
    }
}

struct PassiveSigner(PublicKey);

impl Signer for PassiveSigner {
    fn public_key(&self) -> PublicKey {
        self.0
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("unused test signer"))
    }
}

fn assert_signer_destructor_reentry_returns(
    operation: impl FnOnce(&Accounts, PublicKey) + Send + 'static,
) {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let reentrant = accounts.clone();
        let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            reentrant.clear_current_account().unwrap();
        });
        let public_key = Keys::generate().public_key();
        accounts
            .add_signer(Arc::new(DropReenterSigner {
                public_key,
                progress: progress.clone(),
                callback: Arc::downgrade(&callback),
            }))
            .unwrap();

        operation(&accounts, public_key);
        progress.send("outer transition returned").unwrap();
    });
}

#[test]
fn add_signer_can_drop_a_reentering_replaced_signer() {
    assert_signer_destructor_reentry_returns(|accounts, public_key| {
        accounts
            .add_signer(Arc::new(PassiveSigner(public_key)))
            .unwrap();
    });
}

#[test]
fn replace_signer_can_drop_a_reentering_replaced_signer() {
    assert_signer_destructor_reentry_returns(|accounts, public_key| {
        accounts
            .replace_signer(Arc::new(PassiveSigner(public_key)))
            .unwrap();
    });
}

#[test]
fn remove_account_can_drop_a_reentering_signer() {
    assert_signer_destructor_reentry_returns(|accounts, public_key| {
        accounts.remove_account(public_key).unwrap();
    });
}

struct AvailabilityReenterSigner {
    public_key: PublicKey,
    armed: AtomicBool,
    progress: mpsc::Sender<&'static str>,
    callback: Weak<dyn Fn() + Send + Sync>,
}

impl Signer for AvailabilityReenterSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn availability(&self) -> SignerAvailability {
        if self.armed.swap(false, Ordering::SeqCst) {
            self.progress.send("callback entered").unwrap();
            self.callback.upgrade().unwrap()();
            self.progress.send("callback returned").unwrap();
        }
        SignerAvailability::Available
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("unused test signer"))
    }
}

#[test]
fn signer_availability_callback_can_reenter_accounts_during_refresh() {
    assert_reentry_returns(|progress| {
        let accounts = Accounts::new();
        let reentrant = accounts.clone();
        let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            reentrant.clear_current_account().unwrap();
        });
        let signer = Arc::new(AvailabilityReenterSigner {
            public_key: Keys::generate().public_key(),
            armed: AtomicBool::new(false),
            progress: progress.clone(),
            callback: Arc::downgrade(&callback),
        });
        accounts.add_signer(signer.clone()).unwrap();
        signer.armed.store(true, Ordering::SeqCst);

        accounts
            .refresh_signer_availability(signer.public_key)
            .unwrap();
        progress.send("outer transition returned").unwrap();
    });
}

#[tokio::test]
async fn account_changes_after_shutdown_return_closed() {
    let accounts = Accounts::new();
    let keys = Keys::generate();
    let public_key = keys.public_key();
    accounts
        .add_signer(Arc::new(LocalSigner::new(keys.clone())))
        .unwrap();
    accounts.shutdown().await;

    assert_eq!(
        accounts.add_account(Keys::generate().public_key()),
        Err(AccountError::Closed)
    );
    assert_eq!(
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .err(),
        Some(AccountError::Closed)
    );
    assert_eq!(
        accounts.select_account(public_key),
        Err(AccountError::Closed)
    );
    assert_eq!(
        accounts.remove_account(public_key),
        Err(AccountError::Closed)
    );
    assert_eq!(accounts.clear_current_account(), Err(AccountError::Closed));
    assert_eq!(
        accounts.refresh_signer_availability(public_key),
        Err(AccountError::Closed)
    );
    assert_eq!(AccountError::Closed.to_string(), "accounts are shut down");
}
