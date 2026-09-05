//! Account selection and signer attachment ownership.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use nostr::prelude::{Event, EventBuilder, FinalizeUnsignedEvent, PublicKey, UnsignedEvent};
use tokio::sync::watch;

/// The availability an attached signer currently reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignerAvailability {
    Available,
    Unavailable,
}

/// A signer implementation remains app-owned; Accounts owns its attachment.
pub trait Signer: Send + Sync + 'static {
    fn public_key(&self) -> PublicKey;
    fn availability(&self) -> SignerAvailability;
    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignerError {
    message: String,
}

impl SignerError {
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
    pub fn public_key(&self) -> PublicKey {
        self.public_key
    }

    pub fn signer_availability(&self) -> Option<SignerAvailability> {
        self.signer_availability
    }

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
    pub fn revision(&self) -> AccountsRevision {
        self.revision
    }

    pub fn current(&self) -> Option<PublicKey> {
        self.current
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn account(&self, public_key: PublicKey) -> Option<&Account> {
        self.accounts
            .binary_search_by_key(&public_key, Account::public_key)
            .ok()
            .map(|index| &self.accounts[index])
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccountsRevision(u64);

impl AccountsRevision {
    pub const fn get(self) -> u64 {
        self.0
    }

    fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountError {
    UnknownAccount(PublicKey),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignError {
    NoCurrentAccount,
    UnknownAccount(PublicKey),
    SignerUnavailable(PublicKey),
    Signer(SignerError),
    WrongAuthor {
        expected: PublicKey,
        actual: PublicKey,
    },
    InvalidSignature,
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
            Self::WrongAuthor { expected, actual } => {
                write!(formatter, "signer returned {actual}, expected {expected}")
            }
            Self::InvalidSignature => formatter.write_str("signer returned an invalid event"),
        }
    }
}

impl std::error::Error for SignError {}

struct AttachedAccount {
    signer: Option<Arc<dyn Signer>>,
    availability: Option<SignerAvailability>,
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
    signal: watch::Sender<AccountsRevision>,
}

/// The sole owner of known accounts, current selection and signer attachments.
#[derive(Clone)]
pub struct Accounts {
    inner: Arc<Inner>,
}

impl Default for Accounts {
    fn default() -> Self {
        Self::new()
    }
}

impl Accounts {
    pub fn new() -> Self {
        let (signal, _) = watch::channel(AccountsRevision::default());
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    revision: AccountsRevision::default(),
                    current: None,
                    accounts: BTreeMap::new(),
                }),
                signal,
            }),
        }
    }

    pub fn current(&self) -> AccountsSnapshot {
        self.inner
            .state
            .lock()
            .expect("Accounts lock poisoned")
            .snapshot()
    }

    pub fn current_account(&self) -> Option<PublicKey> {
        self.current().current()
    }

    pub fn subscribe_changes(&self) -> watch::Receiver<AccountsRevision> {
        self.inner.signal.subscribe()
    }

    /// Introduce a recovered account without attaching a signer.
    pub fn add_account(&self, public_key: PublicKey) -> Result<(), AccountError> {
        self.mutate(|state| {
            if state.accounts.contains_key(&public_key) {
                return false;
            }
            state.accounts.insert(
                public_key,
                AttachedAccount {
                    signer: None,
                    availability: None,
                },
            );
            true
        });
        Ok(())
    }

    /// Attach or reattach a signer; its exact public key is the account identity.
    pub fn add_signer(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError> {
        let public_key = signer.public_key();
        let availability = signer.availability();
        self.mutate(|state| {
            let entry = state.accounts.entry(public_key).or_insert(AttachedAccount {
                signer: None,
                availability: None,
            });
            let changed = entry.availability != Some(availability) || entry.signer.is_none();
            entry.signer = Some(Arc::clone(&signer));
            entry.availability = Some(availability);
            changed
        });
        Ok(public_key)
    }

    pub fn replace_signer(&self, signer: Arc<dyn Signer>) -> Result<(), AccountError> {
        let public_key = signer.public_key();
        let availability = signer.availability();
        let mut state = self.inner.state.lock().expect("Accounts lock poisoned");
        let Some(account) = state.accounts.get_mut(&public_key) else {
            return Err(AccountError::UnknownAccount(public_key));
        };
        account.signer = Some(signer);
        account.availability = Some(availability);
        Self::commit(&self.inner, &mut state);
        Ok(())
    }

    pub fn remove_account(&self, public_key: PublicKey) -> Result<(), AccountError> {
        let mut state = self.inner.state.lock().expect("Accounts lock poisoned");
        if state.accounts.remove(&public_key).is_none() {
            return Err(AccountError::UnknownAccount(public_key));
        }
        if state.current == Some(public_key) {
            state.current = None;
        }
        Self::commit(&self.inner, &mut state);
        Ok(())
    }

    pub fn select_account(&self, public_key: PublicKey) -> Result<(), AccountError> {
        let mut state = self.inner.state.lock().expect("Accounts lock poisoned");
        if !state.accounts.contains_key(&public_key) {
            return Err(AccountError::UnknownAccount(public_key));
        }
        if state.current != Some(public_key) {
            state.current = Some(public_key);
            Self::commit(&self.inner, &mut state);
        }
        Ok(())
    }

    pub fn clear_current_account(&self) {
        self.mutate(|state| {
            if state.current.is_none() {
                return false;
            }
            state.current = None;
            true
        });
    }

    /// Reread attachment availability after a signer-provided availability input.
    pub fn refresh_signer_availability(&self, public_key: PublicKey) -> Result<(), AccountError> {
        let mut state = self.inner.state.lock().expect("Accounts lock poisoned");
        let Some(account) = state.accounts.get_mut(&public_key) else {
            return Err(AccountError::UnknownAccount(public_key));
        };
        let availability = account.signer.as_ref().map(|signer| signer.availability());
        if account.availability != availability {
            account.availability = availability;
            Self::commit(&self.inner, &mut state);
        }
        Ok(())
    }

    pub fn can_sign_as(&self, public_key: PublicKey) -> bool {
        self.current()
            .account(public_key)
            .is_some_and(Account::can_sign)
    }

    /// The one signing operation. It mutates no other Fava owner.
    pub fn sign(
        &self,
        builder: EventBuilder,
        account: Option<PublicKey>,
    ) -> Result<Event, SignError> {
        let (public_key, signer) = {
            let state = self.inner.state.lock().expect("Accounts lock poisoned");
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
        let event = signer
            .sign(builder.finalize_unsigned(public_key))
            .map_err(SignError::Signer)?;
        if event.pubkey != public_key {
            return Err(SignError::WrongAuthor {
                expected: public_key,
                actual: event.pubkey,
            });
        }
        if !event.verify_id() || !event.verify_signature() {
            return Err(SignError::InvalidSignature);
        }
        Ok(event)
    }

    fn mutate(&self, mutate: impl FnOnce(&mut State) -> bool) {
        let mut state = self.inner.state.lock().expect("Accounts lock poisoned");
        if mutate(&mut state) {
            Self::commit(&self.inner, &mut state);
        }
    }

    fn commit(inner: &Inner, state: &mut State) {
        state.revision = state.revision.next();
        inner.signal.send_replace(state.revision);
    }
}
