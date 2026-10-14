//! Account selection and signer attachment ownership.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::task::{Context, Poll, Waker};

use fava_live::{Live, Notification, Value};
use nostr::prelude::{
    Event, EventBuilder, FinalizeUnsignedEvent, PublicKey, Signature, UnsignedEvent,
};

/// The availability an attached signer currently reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignerAvailability {
    Available,
    Unavailable,
}

/// A signer implementation remains app-owned; Accounts owns its attachment.
pub trait Signer: Send + Sync + 'static {
    /// Returns the public key this signer is authorized to use.
    fn public_key(&self) -> PublicKey;

    /// Returns whether the signer can currently sign an event.
    fn availability(&self) -> SignerAvailability;

    /// Returns the signature for a finalized event prepared for this signer's public key.
    ///
    /// # Arguments
    ///
    /// * `event` - finalized event whose author is this signer's public key
    fn sign(&self, event: UnsignedEvent) -> Result<String, SignerError>;
}

/// Failure reported by an application-owned signer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerError {
    message: String,
}

impl SignerError {
    /// Wraps a signer-provided failure message.
    ///
    /// # Arguments
    ///
    /// * `message` - explanation supplied by the signer implementation
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for SignerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SignerError {}

/// One known public key and its currently attached signer state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    public_key: PublicKey,
    signer_availability: Option<SignerAvailability>,
}

impl Account {
    /// Returns this account's stable Nostr public key.
    pub fn public_key(&self) -> PublicKey {
        self.public_key
    }

    /// Returns the attached signer's last reported availability, if any.
    pub fn signer_availability(&self) -> Option<SignerAvailability> {
        self.signer_availability
    }

    /// Reports whether an attached signer is currently available.
    pub fn can_sign(&self) -> bool {
        self.signer_availability == Some(SignerAvailability::Available)
    }
}

/// A complete revisioned Accounts level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountsSnapshot {
    revision: AccountsRevision,
    current: Option<PublicKey>,
    accounts: Arc<[Account]>,
}

impl AccountsSnapshot {
    /// Returns the revision of this complete accounts level.
    pub fn revision(&self) -> AccountsRevision {
        self.revision
    }

    /// Returns the selected account, if an account is currently selected.
    pub fn current(&self) -> Option<PublicKey> {
        self.current
    }

    /// Returns all known accounts in public-key order.
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    /// Finds one known account by public key.
    ///
    /// # Arguments
    ///
    /// * `public_key` - account identity to look up
    pub fn account(&self, public_key: PublicKey) -> Option<&Account> {
        self.accounts
            .binary_search_by_key(&public_key, Account::public_key)
            .ok()
            .map(|index| &self.accounts[index])
    }
}

/// Monotonically increasing version of the complete accounts level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccountsRevision(u64);

impl AccountsRevision {
    /// Returns the revision as an integer suitable for change comparison.
    pub const fn get(self) -> u64 {
        self.0
    }

    fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// Failure of an account change: the account is unknown, or Accounts is shut down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountError {
    UnknownAccount(PublicKey),
    /// Accounts was shut down; no account changes are accepted.
    Closed,
}

impl fmt::Display for AccountError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownAccount(public_key) => write!(formatter, "unknown account {public_key}"),
            Self::Closed => formatter.write_str("accounts are shut down"),
        }
    }
}

impl std::error::Error for AccountError {}

/// Failure while selecting a signer or attaching its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignError {
    /// Accounts was shut down; no signing is accepted.
    Closed,
    NoCurrentAccount,
    UnknownAccount(PublicKey),
    SignerUnavailable(PublicKey),
    Signer(SignerError),
}

impl fmt::Display for SignError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => formatter.write_str("accounts are shut down"),
            Self::NoCurrentAccount => formatter.write_str("no current account"),
            Self::UnknownAccount(public_key) => write!(formatter, "unknown account {public_key}"),
            Self::SignerUnavailable(public_key) => {
                write!(formatter, "signer unavailable for {public_key}")
            }
            Self::Signer(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for SignError {}

struct AttachedAccount {
    signer: Option<Arc<dyn Signer>>,
    availability: Option<SignerAvailability>,
    availability_observation: u64,
}

struct State {
    revision: AccountsRevision,
    current: Option<PublicKey>,
    accounts: BTreeMap<PublicKey, AttachedAccount>,
}

impl State {
    fn snapshot(&self) -> AccountsSnapshot {
        AccountsSnapshot {
            revision: self.revision,
            current: self.current,
            accounts: self
                .accounts
                .iter()
                .map(|(public_key, account)| Account {
                    public_key: *public_key,
                    signer_availability: account.availability,
                })
                .collect(),
        }
    }
}

struct Inner {
    state: Mutex<State>,
    value: Value<AccountsSnapshot>,
}

struct SigningControl {
    id: u64,
    author: PublicKey,
    unsigned: UnsignedEvent,
    value: Value<Option<Result<Event, SignError>>>,
    cancelled: AtomicBool,
    started: AtomicBool,
    runtime: Weak<Runtime>,
}

impl SigningControl {
    fn stop(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.wake_workers();
        }
    }
}

struct Cancellation(Weak<SigningControl>);

impl Drop for Cancellation {
    fn drop(&mut self) {
        if let Some(control) = self.0.upgrade() {
            control.stop();
        }
    }
}

/// A retained request to sign one exact unsigned event as one author.
///
/// It gives `None` while it waits for the signer or signs, then the signed
/// event or the signing error. A request released or shut down before it
/// finishes closes with `None`.
#[derive(Clone)]
pub struct SigningRequest {
    view: Live<Option<Result<Event, SignError>>>,
    observation: Live<Option<Result<Event, SignError>>>,
}

impl SigningRequest {
    pub fn snapshot(&self) -> Arc<Option<Result<Event, SignError>>> {
        self.view.snapshot()
    }

    pub fn live(&self) -> Live<Option<Result<Event, SignError>>> {
        self.view.clone()
    }

    /// Stops retaining unfinished work and returns a non-retaining final view.
    pub fn release(self) -> Live<Option<Result<Event, SignError>>> {
        let Self { view, observation } = self;
        drop(view);
        observation
    }
}

#[derive(Default)]
struct WorkState {
    active: usize,
    closed: bool,
    waiters: Vec<Waker>,
}

#[derive(Default)]
struct WorkTracker {
    state: Mutex<WorkState>,
    completed: Condvar,
}

impl WorkTracker {
    fn begin(self: &Arc<Self>) -> Option<WorkGuard> {
        let mut state = self.state.lock().expect("Accounts work tracker poisoned");
        if state.closed {
            return None;
        }
        state.active += 1;
        Some(WorkGuard(Arc::clone(self)))
    }

    fn close(&self) {
        let waiters = {
            let mut state = self.state.lock().expect("Accounts work tracker poisoned");
            state.closed = true;
            (state.active == 0).then(|| std::mem::take(&mut state.waiters))
        };
        if let Some(waiters) = waiters {
            for waiter in waiters {
                waiter.wake();
            }
            self.completed.notify_all();
        }
    }

    fn wait(self: Arc<Self>) -> WorkCompletion {
        WorkCompletion { tracker: self }
    }

    fn wait_blocking(&self) {
        let mut state = self.state.lock().expect("Accounts work tracker poisoned");
        while !state.closed || state.active != 0 {
            state = self
                .completed
                .wait(state)
                .expect("Accounts work tracker poisoned");
        }
    }
}

struct WorkGuard(Arc<WorkTracker>);

impl Drop for WorkGuard {
    fn drop(&mut self) {
        let waiters = {
            let mut state = self.0.state.lock().expect("Accounts work tracker poisoned");
            state.active -= 1;
            (state.closed && state.active == 0).then(|| std::mem::take(&mut state.waiters))
        };
        if let Some(waiters) = waiters {
            for waiter in waiters {
                waiter.wake();
            }
            self.0.completed.notify_all();
        }
    }
}

struct WorkCompletion {
    tracker: Arc<WorkTracker>,
}

impl Future for WorkCompletion {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self
            .tracker
            .state
            .lock()
            .expect("Accounts work tracker poisoned");
        if state.closed && state.active == 0 {
            return Poll::Ready(());
        }
        if !state
            .waiters
            .iter()
            .any(|waiter| waiter.will_wake(context.waker()))
        {
            state.waiters.push(context.waker().clone());
        }
        Poll::Pending
    }
}

struct Runtime {
    shutdown: AtomicBool,
    next_request_id: AtomicU64,
    admission: Mutex<()>,
    controls: Mutex<BTreeMap<u64, Arc<SigningControl>>>,
    wake_generation: Mutex<u64>,
    wake: Condvar,
    work: Arc<WorkTracker>,
}

impl Runtime {
    fn wake_workers(&self) {
        let mut generation = self
            .wake_generation
            .lock()
            .expect("Accounts worker wake poisoned");
        *generation = generation.wrapping_add(1);
        self.wake.notify_all();
    }
}

struct Owner {
    inner: Arc<Inner>,
    runtime: Arc<Runtime>,
}

/// The sole owner of known accounts, current selection and signer attachments.
#[derive(Clone)]
pub struct Accounts {
    owner: Arc<Owner>,
}

impl Default for Accounts {
    fn default() -> Self {
        Self::new()
    }
}

impl Accounts {
    /// Creates an empty account owner with no selected account.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_accounts::Accounts;
    ///
    /// let accounts = Accounts::new();
    /// assert!(accounts.current_account().is_none());
    /// ```
    pub fn new() -> Self {
        let state = State {
            revision: AccountsRevision::default(),
            current: None,
            accounts: BTreeMap::new(),
        };
        let value = Value::new(state.snapshot());
        let inner = Arc::new(Inner {
            state: Mutex::new(state),
            value,
        });
        let runtime = Arc::new(Runtime {
            shutdown: AtomicBool::new(false),
            next_request_id: AtomicU64::new(1),
            admission: Mutex::new(()),
            controls: Mutex::new(BTreeMap::new()),
            wake_generation: Mutex::new(0),
            wake: Condvar::new(),
            work: Arc::new(WorkTracker::default()),
        });
        Self::start_scheduler(Arc::downgrade(&inner), Arc::clone(&runtime));
        Self {
            owner: Arc::new(Owner { inner, runtime }),
        }
    }

    /// Returns the shared complete current account snapshot.
    pub fn snapshot(&self) -> Arc<AccountsSnapshot> {
        self.owner.inner.value.snapshot()
    }

    /// Returns the selected account's public key, if one is selected.
    pub fn current_account(&self) -> Option<PublicKey> {
        self.snapshot().current()
    }

    /// Attaches an independently cursor-ed view of the current account state.
    pub fn live(&self) -> Live<AccountsSnapshot> {
        self.owner.inner.value.live()
    }

    /// Introduce a recovered account without attaching a signer.
    pub fn add_account(&self, public_key: PublicKey) -> Result<(), AccountError> {
        self.mutate(|state| {
            if state.accounts.contains_key(&public_key) {
                return (false, ());
            }
            state.accounts.insert(
                public_key,
                AttachedAccount {
                    signer: None,
                    availability: None,
                    availability_observation: 0,
                },
            );
            (true, ())
        })
    }

    /// Attach or reattach a signer; its exact public key is the account identity.
    pub fn add_signer(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError> {
        let public_key = signer.public_key();
        let availability = signer.availability();
        let retired = self.mutate(|state| {
            let entry = state.accounts.entry(public_key).or_insert(AttachedAccount {
                signer: None,
                availability: None,
                availability_observation: 0,
            });
            let changed = entry.availability != Some(availability) || entry.signer.is_none();
            entry.availability_observation += 1;
            let retired = entry.signer.replace(signer);
            entry.availability = Some(availability);
            (changed, retired)
        })?;
        drop(retired);
        Ok(public_key)
    }

    /// Removes an account and its signer attachment.
    ///
    /// The current selection is cleared when it names the removed account.
    ///
    /// # Arguments
    ///
    /// * `public_key` - known account to remove
    pub fn remove_account(&self, public_key: PublicKey) -> Result<(), AccountError> {
        let (result, retired) = self.mutate(|state| {
            let Some(retired) = state.accounts.remove(&public_key) else {
                return (false, (Err(AccountError::UnknownAccount(public_key)), None));
            };
            if state.current == Some(public_key) {
                state.current = None;
            }
            (true, (Ok(()), Some(retired)))
        })?;
        drop(retired);
        result
    }

    /// Makes a known account the default for later signing operations.
    ///
    /// # Arguments
    ///
    /// * `public_key` - known account to select
    pub fn select_account(&self, public_key: PublicKey) -> Result<(), AccountError> {
        self.mutate(|state| {
            if !state.accounts.contains_key(&public_key) {
                return (false, Err(AccountError::UnknownAccount(public_key)));
            }
            if state.current == Some(public_key) {
                return (false, Ok(()));
            }
            state.current = Some(public_key);
            (true, Ok(()))
        })?
    }

    /// Clears the default account without removing any account or signer.
    pub fn clear_current_account(&self) -> Result<(), AccountError> {
        self.mutate(|state| {
            if state.current.is_none() {
                return (false, ());
            }
            state.current = None;
            (true, ())
        })
    }

    /// Reread attachment availability after a signer-provided availability input.
    pub fn refresh_signer_availability(&self, public_key: PublicKey) -> Result<(), AccountError> {
        let (signer, observation) = {
            let mut state = self
                .owner
                .inner
                .state
                .lock()
                .expect("Accounts lock poisoned");
            if self.is_shutdown() {
                return Err(AccountError::Closed);
            }
            let Some(account) = state.accounts.get_mut(&public_key) else {
                return Err(AccountError::UnknownAccount(public_key));
            };
            account.availability_observation += 1;
            (
                account.signer.as_ref().map(Arc::clone),
                account.availability_observation,
            )
        };
        let availability = signer.as_ref().map(|signer| signer.availability());
        self.mutate(|state| {
            let Some(account) = state.accounts.get_mut(&public_key) else {
                return (false, ());
            };
            let attachment_is_current = match (&account.signer, &signer) {
                (Some(current), Some(observed)) => Arc::ptr_eq(current, observed),
                (None, None) => true,
                _ => false,
            };
            if !attachment_is_current || account.availability_observation != observation {
                return (false, ());
            }
            if account.availability == availability {
                return (false, ());
            }
            account.availability = availability;
            (true, ())
        })
    }

    /// The one signing operation. It mutates no other Fava owner.
    pub fn sign(
        &self,
        builder: EventBuilder,
        account: Option<PublicKey>,
    ) -> Result<Event, SignError> {
        let admission = self
            .owner
            .runtime
            .admission
            .lock()
            .expect("Accounts admission poisoned");
        let work = self.owner.runtime.work.begin().ok_or(SignError::Closed)?;
        let (public_key, signer) = {
            let state = self
                .owner
                .inner
                .state
                .lock()
                .expect("Accounts lock poisoned");
            let public_key = account
                .or(state.current)
                .ok_or(SignError::NoCurrentAccount)?;
            let attached = state
                .accounts
                .get(&public_key)
                .ok_or(SignError::UnknownAccount(public_key))?;
            if attached.availability != Some(SignerAvailability::Available) {
                return Err(SignError::SignerUnavailable(public_key));
            }
            (
                public_key,
                Arc::clone(
                    attached
                        .signer
                        .as_ref()
                        .expect("available signer is attached"),
                ),
            )
        };
        drop(admission);
        let mut unsigned = builder.finalize_unsigned(public_key);
        unsigned.ensure_id();
        let signed = Self::sign_with(signer, unsigned);
        drop(work);
        signed
    }

    /// Starts an observable request for one exact builder and author.
    ///
    /// The builder is finalized before this method returns, so later account
    /// selection and signer availability changes cannot change its identity.
    pub fn wait_and_sign(&self, builder: EventBuilder, author: PublicKey) -> SigningRequest {
        let mut unsigned = builder.finalize_unsigned(author);
        unsigned.ensure_id();
        let admission = self
            .owner
            .runtime
            .admission
            .lock()
            .expect("Accounts admission poisoned");
        let id = self
            .owner
            .runtime
            .next_request_id
            .fetch_add(1, Ordering::Relaxed);
        let control = Arc::new(SigningControl {
            id,
            author,
            unsigned,
            value: Value::new(None),
            cancelled: AtomicBool::new(false),
            started: AtomicBool::new(false),
            runtime: Arc::downgrade(&self.owner.runtime),
        });
        self.owner
            .runtime
            .controls
            .lock()
            .expect("Accounts controls poisoned")
            .insert(id, Arc::clone(&control));
        let observation = control.value.live();
        let view = control
            .value
            .live()
            .retain_registration(Arc::new(Cancellation(Arc::downgrade(&control))));

        if self.is_shutdown() {
            self.owner
                .runtime
                .controls
                .lock()
                .expect("Accounts controls poisoned")
                .remove(&id);
            control.value.close();
        } else {
            self.owner.runtime.wake_workers();
        }
        drop(admission);
        SigningRequest { view, observation }
    }

    /// Stops accepting signing requests and waits for executing signer calls.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.owner.shutdown();
        Arc::clone(&self.owner.runtime.work).wait()
    }

    pub fn is_shutdown(&self) -> bool {
        self.owner.runtime.shutdown.load(Ordering::Acquire)
    }

    fn sign_with(signer: Arc<dyn Signer>, unsigned: UnsignedEvent) -> Result<Event, SignError> {
        let signature = signer
            .sign(unsigned.clone())
            .map_err(SignError::Signer)
            .and_then(|signature| {
                Signature::from_hex(&signature)
                    .map_err(|error| SignError::Signer(SignerError::new(error.to_string())))
            })?;
        Ok(Event::new(
            unsigned
                .id
                .expect("Accounts only sends finalized events to signers"),
            unsigned.pubkey,
            unsigned.created_at,
            unsigned.kind,
            unsigned.tags,
            unsigned.content,
            signature,
        ))
    }

    fn start_scheduler(inner: Weak<Inner>, runtime: Arc<Runtime>) {
        let work = runtime
            .work
            .begin()
            .expect("Accounts scheduler starts before shutdown");
        let scheduler_runtime = Arc::clone(&runtime);
        std::thread::Builder::new()
            .name("fava-accounts-signing".into())
            .spawn(move || {
                let mut observed_generation = 0;
                loop {
                    let mut generation = scheduler_runtime
                        .wake_generation
                        .lock()
                        .expect("Accounts worker wake poisoned");
                    while *generation == observed_generation
                        && !scheduler_runtime.shutdown.load(Ordering::Acquire)
                    {
                        generation = scheduler_runtime
                            .wake
                            .wait(generation)
                            .expect("Accounts worker wake poisoned");
                    }
                    observed_generation = *generation;
                    drop(generation);

                    let controls: Vec<_> = scheduler_runtime
                        .controls
                        .lock()
                        .expect("Accounts controls poisoned")
                        .values()
                        .cloned()
                        .collect();
                    if scheduler_runtime.shutdown.load(Ordering::Acquire) {
                        for control in controls {
                            if !control.started.load(Ordering::Acquire) {
                                Self::complete_request(&scheduler_runtime, &control, None);
                            }
                        }
                        break;
                    }

                    for control in controls {
                        if control.cancelled.load(Ordering::Acquire) {
                            if !control.started.load(Ordering::Acquire) {
                                Self::complete_request(&scheduler_runtime, &control, None);
                            }
                            continue;
                        }
                        if control.started.load(Ordering::Acquire) {
                            continue;
                        }
                        let signer = inner.upgrade().and_then(|inner| {
                            let state = inner.state.lock().expect("Accounts lock poisoned");
                            state.accounts.get(&control.author).and_then(|account| {
                                (account.availability == Some(SignerAvailability::Available))
                                    .then(|| account.signer.as_ref().map(Arc::clone))
                                    .flatten()
                            })
                        });
                        let Some(signer) = signer else {
                            continue;
                        };
                        if control
                            .started
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_err()
                        {
                            continue;
                        }
                        let Some(signing_work) = scheduler_runtime.work.begin() else {
                            Self::complete_request(&scheduler_runtime, &control, None);
                            continue;
                        };
                        let signing_runtime = Arc::clone(&scheduler_runtime);
                        std::thread::Builder::new()
                            .name(format!("fava-sign-{}", control.id))
                            .spawn(move || {
                                Self::run_signing_request(signing_runtime, control, signer);
                                drop(signing_work);
                            })
                            .expect("failed to start Accounts signing worker");
                    }
                }
                drop(work);
            })
            .expect("failed to start Accounts signing scheduler");
    }

    fn run_signing_request(
        runtime: Arc<Runtime>,
        control: Arc<SigningControl>,
        signer: Arc<dyn Signer>,
    ) {
        let result = Self::sign_with(signer, control.unsigned.clone());
        // A request released or shut down while signing ignores the late result.
        let result = (!runtime.shutdown.load(Ordering::Acquire)
            && !control.cancelled.load(Ordering::Acquire))
        .then_some(result);
        Self::complete_request(&runtime, &control, result);
    }

    fn complete_request(
        runtime: &Runtime,
        control: &SigningControl,
        result: Option<Result<Event, SignError>>,
    ) {
        runtime
            .controls
            .lock()
            .expect("Accounts controls poisoned")
            .remove(&control.id);
        if let Some(result) = result
            && let Ok(notification) = control.value.replace(Some(result))
        {
            notification.notify();
        }
        control.value.close();
    }

    fn mutate<R>(&self, mutate: impl FnOnce(&mut State) -> (bool, R)) -> Result<R, AccountError> {
        let (notification, result) = {
            let mut state = self
                .owner
                .inner
                .state
                .lock()
                .expect("Accounts lock poisoned");
            // Shutdown closes the value under this lock, so a change that passes
            // this check commits to an open value.
            if self.is_shutdown() {
                return Err(AccountError::Closed);
            }
            let (changed, result) = mutate(&mut state);
            let notification = changed.then(|| Self::commit(&self.owner.inner, &mut state));
            (notification, result)
        };
        if let Some(notification) = notification {
            notification.notify();
        }
        self.owner.runtime.wake_workers();
        Ok(result)
    }

    fn commit(inner: &Inner, state: &mut State) -> Notification<AccountsSnapshot> {
        state.revision = state.revision.next();
        inner
            .value
            .replace(state.snapshot())
            .expect("Accounts live value remains open while its owner exists")
    }
}

impl Owner {
    fn shutdown(&self) {
        let admission = self
            .runtime
            .admission
            .lock()
            .expect("Accounts admission poisoned");
        if self.runtime.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        let controls: Vec<_> = self
            .runtime
            .controls
            .lock()
            .expect("Accounts controls poisoned")
            .values()
            .cloned()
            .collect();
        self.runtime.work.close();
        drop(admission);
        for control in controls {
            control.stop();
        }
        self.runtime.wake_workers();
        let _state = self.inner.state.lock().expect("Accounts lock poisoned");
        self.inner.value.close();
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.shutdown();
        self.runtime.work.wait_blocking();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::{Keys, Kind};
    use std::sync::mpsc;
    use std::time::Duration;

    struct SignatureOnlySigner {
        public_key: PublicKey,
        signature: String,
    }

    impl Signer for SignatureOnlySigner {
        fn public_key(&self) -> PublicKey {
            self.public_key
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }

        fn sign(&self, _event: UnsignedEvent) -> Result<String, SignerError> {
            Ok(self.signature.clone())
        }
    }

    struct BlockingSigner {
        public_key: PublicKey,
        started: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }

    impl Signer for BlockingSigner {
        fn public_key(&self) -> PublicKey {
            self.public_key
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }

        fn sign(&self, _event: UnsignedEvent) -> Result<String, SignerError> {
            self.started.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            Ok("00".repeat(64))
        }
    }

    #[test]
    fn attaches_a_returned_signature_without_verifying_it() {
        let account_key = Keys::generate();
        let accounts = Accounts::new();
        let account = account_key.public_key();
        let signature = "00".repeat(64);
        accounts
            .add_signer(Arc::new(SignatureOnlySigner {
                public_key: account,
                signature: signature.clone(),
            }))
            .unwrap();
        accounts.select_account(account).unwrap();

        let event = accounts
            .sign(EventBuilder::new(Kind::TextNote, "signature only"), None)
            .unwrap();

        assert_eq!(event.pubkey, account);
        assert_eq!(event.content, "signature only");
        assert_eq!(event.sig.to_string(), signature);
    }

    #[tokio::test]
    async fn shutdown_waits_for_an_accepted_direct_sign_and_refuses_later_signs() {
        let accounts = Accounts::new();
        let account = Keys::generate().public_key();
        let (started, accepted) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        accounts
            .add_signer(Arc::new(BlockingSigner {
                public_key: account,
                started,
                release: Mutex::new(blocked),
            }))
            .unwrap();
        accounts.select_account(account).unwrap();

        let signing_accounts = accounts.clone();
        let signing = std::thread::spawn(move || {
            signing_accounts.sign(EventBuilder::new(Kind::TextNote, "accepted"), None)
        });
        accepted.recv_timeout(Duration::from_secs(1)).unwrap();

        let shutdown = accounts.shutdown();
        tokio::pin!(shutdown);
        assert!(matches!(
            accounts.sign(EventBuilder::new(Kind::TextNote, "late"), None),
            Err(SignError::Closed)
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut shutdown)
                .await
                .is_err()
        );

        release.send(()).unwrap();
        signing.join().unwrap().unwrap();
        shutdown.await;
    }
}
