//! Account selection and signer attachment ownership.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};

use fava_live::{Live, Notification, Value};
use nostr::prelude::{
    Event, EventBuilder, FinalizeUnsignedEvent, PublicKey, Signature, UnsignedEvent,
};

/// The availability an attached signer currently reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignerAvailability {
    /// The signer can sign an event right now.
    Available,
    /// The signer is attached but currently cannot sign (for example, locked or disconnected).
    Unavailable,
}

/// A signer implementation remains app-owned; fava-accounts owns its attachment.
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

/// A complete revisioned fava-accounts level.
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

/// Failure of an account change: the account is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountError {
    /// Returned by [`FavaAccounts::remove_account`], [`FavaAccounts::select_account`], and
    /// [`FavaAccounts::refresh_signer_availability`] when the given public key was never added via
    /// [`FavaAccounts::add_account`] or [`FavaAccounts::add_signer`] (or has since been removed).
    UnknownAccount(PublicKey),
}

impl fmt::Display for AccountError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownAccount(public_key) => write!(formatter, "unknown account {public_key}"),
        }
    }
}

impl std::error::Error for AccountError {}

/// Failure while selecting a signer or attaching its signature. Returned only by
/// [`FavaAccounts::sign`], the immediate signing call. [`FavaAccounts::wait_and_sign`] can only ever fail
/// with the `Signer` variant — a missing, unattached, or unavailable signer is not an error there;
/// it just keeps the request waiting. A [`SigningRequest`] that is still pending, or was released
/// before it finished, reads as `None`, not as one of these variants (see that method's docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignError {
    /// No account is selected, and `sign` was called with `account: None`.
    NoCurrentAccount,
    /// The requested (or currently selected) public key has no entry in `FavaAccounts` at all.
    UnknownAccount(PublicKey),
    /// The account is known, but it has no signer attached, or its attached signer's last
    /// reported [`SignerAvailability`] is `Unavailable`.
    SignerUnavailable(PublicKey),
    /// The signer's own `sign` call failed, or `FavaAccounts` could not parse the string it returned
    /// as a valid Nostr signature.
    Signer(SignerError),
}

impl fmt::Display for SignError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
    runtime: Weak<Runtime>,
}

impl Drop for Inner {
    /// The last `FavaAccounts` handle is gone (this `Arc<Inner>`'s strong count
    /// just reached zero). Wake the scheduler so it notices the next time it
    /// checks its own `Weak<Inner>` upgrade, instead of waiting for an
    /// unrelated mutation to wake it.
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.wake_workers();
        }
    }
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
/// event or the signing error. A request released before it finishes closes
/// with `None`.
#[derive(Clone)]
pub struct SigningRequest {
    view: Live<Option<Result<Event, SignError>>>,
    observation: Live<Option<Result<Event, SignError>>>,
}

impl SigningRequest {
    /// Reads the current state without waiting: `None` while the request is still pending, then
    /// the signed event or the signing error once it resolves. Does not consume wake
    /// notifications — call this as many times as you like without affecting `live()`'s cursor.
    pub fn snapshot(&self) -> Arc<Option<Result<Event, SignError>>> {
        self.view.snapshot()
    }

    /// Returns an independently cursor-ed [`Live`] view onto this request's result, for awaiting
    /// `changed()` without holding the `SigningRequest` itself. Every clone of a `SigningRequest`,
    /// and every `Live` obtained from it, carries its own clone of the same retained-work
    /// registration, so dropping this `SigningRequest` while keeping only the returned `Live` does
    /// not cancel the wait — see [`release`](Self::release) for what does end it, and the crate
    /// README's "Wait for a signer, keeping only its live view" example for this pattern in use.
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

struct Runtime {
    next_request_id: AtomicU64,
    controls: Mutex<BTreeMap<u64, Arc<SigningControl>>>,
    wake_generation: Mutex<u64>,
    wake: Condvar,
}

impl Runtime {
    fn wake_workers(&self) {
        let mut generation = self
            .wake_generation
            .lock()
            .expect("FavaAccounts worker wake poisoned");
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
pub struct FavaAccounts {
    owner: Arc<Owner>,
}

impl Default for FavaAccounts {
    fn default() -> Self {
        Self::new()
    }
}

impl FavaAccounts {
    /// Creates an empty account owner with no selected account.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_accounts::FavaAccounts;
    ///
    /// let accounts = FavaAccounts::new();
    /// assert!(accounts.current_account().is_none());
    /// ```
    pub fn new() -> Self {
        let state = State {
            revision: AccountsRevision::default(),
            current: None,
            accounts: BTreeMap::new(),
        };
        let value = Value::new(state.snapshot());
        let runtime = Arc::new(Runtime {
            next_request_id: AtomicU64::new(1),
            controls: Mutex::new(BTreeMap::new()),
            wake_generation: Mutex::new(0),
            wake: Condvar::new(),
        });
        let inner = Arc::new(Inner {
            state: Mutex::new(state),
            value,
            runtime: Arc::downgrade(&runtime),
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
    pub fn add_account(&self, public_key: PublicKey) {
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
    pub fn add_signer(&self, signer: Arc<dyn Signer>) -> PublicKey {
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
        });
        drop(retired);
        public_key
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
        });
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
        })
    }

    /// Clears the default account without removing any account or signer.
    pub fn clear_current_account(&self) {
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
                .expect("FavaAccounts lock poisoned");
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
        });
        Ok(())
    }

    /// Signs immediately, with `account` or — if `None` — the current selection, failing at once
    /// with [`SignError::SignerUnavailable`] if no signer is attached and available (or
    /// [`SignError::NoCurrentAccount`]/[`SignError::UnknownAccount`] for an unset or unknown
    /// account). Finalizes the builder for the chosen public key, then runs the signer's `sign`
    /// call on the caller's own thread: a slow signer blocks only this call, never another `sign`
    /// or `wait_and_sign` caller. This is the only signing path with no wait — use
    /// [`wait_and_sign`](Self::wait_and_sign) to wait for a signer instead of failing. Reachable
    /// from an app as `Fava`'s `Scoped::sign`, which resolves the scope's account and calls this.
    pub fn sign(
        &self,
        builder: EventBuilder,
        account: Option<PublicKey>,
    ) -> Result<Event, SignError> {
        let (public_key, signer) = {
            let state = self
                .owner
                .inner
                .state
                .lock()
                .expect("FavaAccounts lock poisoned");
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
        let mut unsigned = builder.finalize_unsigned(public_key);
        unsigned.ensure_id();
        Self::sign_with(signer, unsigned)
    }

    /// Starts an observable request to sign for exactly `author`, waiting — with no timeout — for
    /// a signer to attach and become available, however long that takes.
    ///
    /// The builder is finalized before this method returns, so later account selection and signer
    /// availability changes cannot change its identity. Unlike [`sign`](Self::sign), a missing,
    /// unattached, or currently-unavailable signer is *not* an error here: the background
    /// scheduler simply leaves the request waiting and re-checks it on every later account-state
    /// change, for as long as it's retained. Once a signer is available, the actual `sign` call
    /// runs on its own background worker thread, so one waiting request never blocks another, or
    /// `sign`. `fava-publications` is the one real caller of this method today — see the crate
    /// README's "Wait for a signer, keeping only its live view" section for the pattern it uses.
    pub fn wait_and_sign(&self, builder: EventBuilder, author: PublicKey) -> SigningRequest {
        let mut unsigned = builder.finalize_unsigned(author);
        unsigned.ensure_id();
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
            .expect("FavaAccounts controls poisoned")
            .insert(id, Arc::clone(&control));
        let observation = control.value.live();
        let view = control
            .value
            .live()
            .keep_alive(Arc::new(Cancellation(Arc::downgrade(&control))));
        self.owner.runtime.wake_workers();
        SigningRequest { view, observation }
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
                .expect("FavaAccounts only sends finalized events to signers"),
            unsigned.pubkey,
            unsigned.created_at,
            unsigned.kind,
            unsigned.tags,
            unsigned.content,
            signature,
        ))
    }

    /// Runs for as long as the owning `FavaAccounts`'s `Inner` is alive. Holds
    /// only a `Weak<Inner>`, so once the last `FavaAccounts` handle drops
    /// (`Inner`'s strong count reaches zero), the next wake finds the
    /// upgrade failing and the thread returns — ordinary last-handle
    /// cleanup, mirroring `fava-relay`'s `run()`.
    fn start_scheduler(inner: Weak<Inner>, runtime: Arc<Runtime>) {
        let scheduler_runtime = Arc::clone(&runtime);
        std::thread::Builder::new()
            .name("fava-accounts-signing".into())
            .spawn(move || {
                let mut observed_generation = 0;
                loop {
                    let mut generation = scheduler_runtime
                        .wake_generation
                        .lock()
                        .expect("FavaAccounts worker wake poisoned");
                    // `inner.upgrade()` would do here too, but it creates a
                    // strong `Arc<Inner>`: if that upgrade is itself what
                    // takes the strong count to zero on drop, `Drop for
                    // Inner` runs on this same thread while `generation` is
                    // still held, and it calls `wake_workers`, which locks
                    // `wake_generation` itself — a self-deadlock on a
                    // non-reentrant mutex. `strong_count` only reads the
                    // count; it can't trigger a drop.
                    while *generation == observed_generation && inner.strong_count() != 0 {
                        generation = scheduler_runtime
                            .wake
                            .wait(generation)
                            .expect("FavaAccounts worker wake poisoned");
                    }
                    observed_generation = *generation;
                    drop(generation);

                    let Some(strong_inner) = inner.upgrade() else {
                        return;
                    };

                    let controls: Vec<_> = scheduler_runtime
                        .controls
                        .lock()
                        .expect("FavaAccounts controls poisoned")
                        .values()
                        .cloned()
                        .collect();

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
                        let signer = {
                            let state = strong_inner
                                .state
                                .lock()
                                .expect("FavaAccounts lock poisoned");
                            state.accounts.get(&control.author).and_then(|account| {
                                (account.availability == Some(SignerAvailability::Available))
                                    .then(|| account.signer.as_ref().map(Arc::clone))
                                    .flatten()
                            })
                        };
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
                        let signing_runtime = Arc::clone(&scheduler_runtime);
                        std::thread::Builder::new()
                            .name(format!("fava-sign-{}", control.id))
                            .spawn(move || {
                                Self::run_signing_request(signing_runtime, control, signer);
                            })
                            .expect("failed to start FavaAccounts signing worker");
                    }
                }
            })
            .expect("failed to start FavaAccounts signing scheduler");
    }

    fn run_signing_request(
        runtime: Arc<Runtime>,
        control: Arc<SigningControl>,
        signer: Arc<dyn Signer>,
    ) {
        let result = Self::sign_with(signer, control.unsigned.clone());
        // A request released while signing ignores the late result.
        let result = (!control.cancelled.load(Ordering::Acquire)).then_some(result);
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
            .expect("FavaAccounts controls poisoned")
            .remove(&control.id);
        if let Some(result) = result
            && let Ok(notification) = control.value.set_notify_later(Some(result))
        {
            notification.notify();
        }
        control.value.close();
    }

    fn mutate<R>(&self, mutate: impl FnOnce(&mut State) -> (bool, R)) -> R {
        let (notification, result) = {
            let mut state = self
                .owner
                .inner
                .state
                .lock()
                .expect("FavaAccounts lock poisoned");
            let (changed, result) = mutate(&mut state);
            let notification = changed.then(|| Self::commit(&self.owner.inner, &mut state));
            (notification, result)
        };
        if let Some(notification) = notification {
            notification.notify();
        }
        self.owner.runtime.wake_workers();
        result
    }

    fn commit(inner: &Inner, state: &mut State) -> Notification<AccountsSnapshot> {
        state.revision = state.revision.next();
        inner
            .value
            .set_notify_later(state.snapshot())
            .expect("FavaAccounts live value remains open while its owner exists")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::{Keys, Kind};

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

    #[test]
    fn attaches_a_returned_signature_without_verifying_it() {
        let account_key = Keys::generate();
        let accounts = FavaAccounts::new();
        let account = account_key.public_key();
        let signature = "00".repeat(64);
        accounts.add_signer(Arc::new(SignatureOnlySigner {
            public_key: account,
            signature: signature.clone(),
        }));
        accounts.select_account(account).unwrap();

        let event = accounts
            .sign(EventBuilder::new(Kind::TextNote, "signature only"), None)
            .unwrap();

        assert_eq!(event.pubkey, account);
        assert_eq!(event.content, "signature only");
        assert_eq!(event.sig.to_string(), signature);
    }

    #[tokio::test]
    async fn unstarted_signing_request_closes_after_the_last_accounts_handle_drops() {
        let accounts = FavaAccounts::new();
        // No account is known for this author, so the scheduler never finds
        // a signer for it and the request stays unstarted.
        let request = accounts.wait_and_sign(
            EventBuilder::new(Kind::TextNote, "pending"),
            Keys::generate().public_key(),
        );
        let live = request.live();
        assert!(!live.is_closed());
        let mut changes = live.changes();

        drop(accounts);

        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while changes.changed().await.is_ok() {}
        })
        .await
        .expect(
            "unstarted signing request did not close after the last FavaAccounts handle dropped",
        );
        assert!(live.is_closed());
    }
}
