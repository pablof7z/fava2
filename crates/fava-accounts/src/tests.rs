use super::*;
use fava_event_builder::EventBuilder;
use fava_primitives::{EventId, Kind, Tag, Timestamp};
use std::future::poll_fn;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;

struct TestSigner {
    key: PublicKey,
    available: AtomicBool,
    calls: AtomicUsize,
    seen: Mutex<Vec<Event>>,
    answer: Result<Signature, SignerError>,
}
impl TestSigner {
    fn new(key: PublicKey, available: bool) -> Arc<Self> {
        Arc::new(Self {
            key,
            available: AtomicBool::new(available),
            calls: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
            answer: Ok(signature()),
        })
    }
}
impl Signer for TestSigner {
    fn public_key(&self) -> PublicKey {
        self.key
    }
    fn availability(&self) -> SignerAvailability {
        if self.available.load(Ordering::Relaxed) {
            SignerAvailability::Available
        } else {
            SignerAvailability::Unavailable
        }
    }
    fn sign(&self, event: &Event) -> Result<Signature, SignerError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.seen.lock().unwrap().push(event.clone());
        self.answer.clone()
    }
}
fn signature() -> Signature {
    Signature::from_byte_array([1; 64])
}
fn key(seed: u8) -> PublicKey {
    PublicKey::from_byte_array([seed; 32])
}
fn event(author: PublicKey) -> Event {
    EventBuilder::new()
        .kind(Kind::TEXT_NOTE)
        .content("fixed event")
        .created_at(Timestamp::from_secs(17))
        .tag(Tag::hashtag("rust"))
        .finalize(author)
        .unwrap()
}
async fn pending(future: &mut std::pin::Pin<Box<impl Future>>) {
    poll_fn(|context| {
        assert!(future.as_mut().poll(context).is_pending());
        Poll::Ready(())
    })
    .await;
}

#[tokio::test]
async fn fixed_event_and_returned_signature_pass_through_without_reverification() {
    let accounts = FavaAccounts::new();
    let alice = key(1);
    let bob = key(2);
    let signer = TestSigner::new(alice, true);
    accounts.add_signer(signer.clone());
    accounts.add_account(bob);
    accounts.select_account(bob).unwrap();
    let mut unsigned = event(alice);
    // A deliberately supplied ID proves this path passes it through instead of hashing again.
    unsigned.id = EventId::from_byte_array([7; 32]);
    let signed = accounts.sign(Some(alice), unsigned.clone()).await.unwrap();
    assert_eq!(signed.id, unsigned.id);
    assert_eq!(signed.pubkey, unsigned.pubkey);
    assert_eq!(signed.created_at, unsigned.created_at);
    assert_eq!(signed.kind, unsigned.kind);
    assert_eq!(signed.tags, unsigned.tags);
    assert_eq!(signed.content, unsigned.content);
    assert_eq!(signed.sig, Some(signature()));
    assert_eq!(*signer.seen.lock().unwrap(), vec![unsigned]);
}

#[tokio::test]
async fn the_named_account_signs_regardless_of_event_pubkey_or_current_selection() {
    let accounts = FavaAccounts::new();
    let alice = key(1);
    let bob = key(2);
    let carol = key(3);
    let alice_signer = TestSigner::new(alice, true);
    let bob_signer = TestSigner::new(bob, true);
    accounts.add_signer(alice_signer.clone());
    accounts.add_signer(bob_signer.clone());
    accounts.select_account(bob).unwrap();
    // The event is authored by carol, who has no signer; the named account alone chooses.
    let signed = accounts.sign(Some(alice), event(carol)).await.unwrap();
    assert_eq!(signed.pubkey, carol);
    assert_eq!(alice_signer.calls.load(Ordering::Relaxed), 1);
    assert_eq!(bob_signer.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn no_account_fails_without_falling_back_to_author_or_current_account() {
    let accounts = FavaAccounts::new();
    let alice = key(1);
    let bob = key(2);
    let alice_signer = TestSigner::new(alice, true);
    let bob_signer = TestSigner::new(bob, true);
    accounts.add_signer(alice_signer.clone());
    accounts.add_signer(bob_signer.clone());
    accounts.select_account(bob).unwrap();
    assert_eq!(
        accounts.sign(None, event(alice)).await,
        Err(SignError::NoAccount)
    );
    assert_eq!(alice_signer.calls.load(Ordering::Relaxed), 0);
    assert_eq!(bob_signer.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn unknown_account_waits_for_attachment_and_refreshed_availability() {
    let accounts = FavaAccounts::new();
    let author = key(1);
    let mut operation = Box::pin(accounts.sign(Some(author), event(author)));
    pending(&mut operation).await;
    let signer = TestSigner::new(author, false);
    accounts.add_signer(signer.clone());
    pending(&mut operation).await;
    signer.available.store(true, Ordering::Relaxed);
    pending(&mut operation).await;
    assert_eq!(signer.calls.load(Ordering::Relaxed), 0);
    accounts.refresh_signer_availability(author).unwrap();
    let signed = tokio::time::timeout(Duration::from_secs(1), operation)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(signed.pubkey, author);
    assert_eq!(signer.calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn owned_future_retains_accounts_and_drop_releases_the_wait() {
    let accounts = FavaAccounts::new();
    let retained = Arc::downgrade(&accounts.inner);
    let mut operation = Box::pin(accounts.sign(Some(key(1)), event(key(1))));
    drop(accounts);
    assert!(retained.upgrade().is_some());
    pending(&mut operation).await;
    drop(operation);
    assert!(retained.upgrade().is_none());
}

struct GatedSigner {
    key: PublicKey,
    caller: std::thread::ThreadId,
    entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    finished: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}
impl Signer for GatedSigner {
    fn public_key(&self) -> PublicKey {
        self.key
    }
    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Available
    }
    fn sign(&self, _: &Event) -> Result<Signature, SignerError> {
        let entered = self.entered.lock().unwrap().take().unwrap();
        assert_ne!(std::thread::current().id(), self.caller);
        entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        let _ = self.finished.lock().unwrap().take().unwrap().send(());
        Ok(signature())
    }
}

#[tokio::test]
async fn blocking_signer_does_not_block_account_changes_or_another_signing() {
    let accounts = FavaAccounts::new();
    let alice = key(1);
    let bob = key(2);
    let (entered, ready) = tokio::sync::oneshot::channel();
    let (finished, done) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel();
    accounts.add_signer(Arc::new(GatedSigner {
        key: alice,
        caller: std::thread::current().id(),
        entered: Mutex::new(Some(entered)),
        release: Mutex::new(blocked),
        finished: Mutex::new(Some(finished)),
    }));
    let operation = tokio::spawn(accounts.sign(Some(alice), event(alice)));
    ready.await.unwrap();
    accounts.add_signer(TestSigner::new(bob, true));
    accounts.select_account(bob).unwrap();
    let signed = tokio::time::timeout(Duration::from_secs(1), accounts.sign(Some(bob), event(bob)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(signed.pubkey, bob);
    release.send(()).unwrap();
    done.await.unwrap();
    assert_eq!(operation.await.unwrap().unwrap().pubkey, alice);
}

#[tokio::test]
async fn dropping_an_inflight_future_releases_accounts_while_signer_finishes() {
    let accounts = FavaAccounts::new();
    let retained = Arc::downgrade(&accounts.inner);
    let author = key(1);
    let (entered, ready) = tokio::sync::oneshot::channel();
    let (finished, done) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel();
    accounts.add_signer(Arc::new(GatedSigner {
        key: author,
        caller: std::thread::current().id(),
        entered: Mutex::new(Some(entered)),
        release: Mutex::new(blocked),
        finished: Mutex::new(Some(finished)),
    }));
    let operation = tokio::spawn(accounts.sign(Some(author), event(author)));
    ready.await.unwrap();
    operation.abort();
    assert!(operation.await.unwrap_err().is_cancelled());
    drop(accounts);
    assert!(retained.upgrade().is_none());
    release.send(()).unwrap();
    done.await.unwrap();
}

#[test]
fn dropping_a_queued_signing_future_cancels_its_blocking_work() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let accounts = FavaAccounts::new();
    let signer = TestSigner::new(key(1), true);
    let author = accounts.add_signer(signer.clone());
    runtime.block_on(async {
        let (entered, ready) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let occupied = tokio::task::spawn_blocking(move || {
            entered.send(()).unwrap();
            blocked.recv().unwrap();
        });
        ready.await.unwrap();
        let mut operation = Box::pin(accounts.sign(Some(author), event(author)));
        pending(&mut operation).await;
        assert_eq!(signer.calls.load(Ordering::Relaxed), 0);
        drop(operation);
        release.send(()).unwrap();
        occupied.await.unwrap();
    });
    // Runtime destruction waits for its blocking pool, so no queued signer can run later.
    drop(runtime);
    assert_eq!(signer.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn signer_failure_returns_one_error() {
    let accounts = FavaAccounts::new();
    let author = key(1);
    let mut signer = TestSigner::new(author, true);
    Arc::get_mut(&mut signer).unwrap().answer = Err(SignerError::new("signer refused"));
    accounts.add_signer(signer.clone());
    assert!(matches!(
        accounts.sign(Some(author), event(author)).await,
        Err(SignError::Signer(_))
    ));
    assert_eq!(signer.calls.load(Ordering::Relaxed), 1);
}
