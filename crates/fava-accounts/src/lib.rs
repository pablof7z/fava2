//! Account selection and signer attachment ownership.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use fava_live::{Live, Notification, Value};
use nostr::prelude::{Event, EventBuilder, FinalizeUnsignedEvent, PublicKey, UnsignedEvent};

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

    /// Signs an event prepared for this signer's public key.
    ///
    /// # Arguments
    ///
    /// * `event` - unsigned event whose author is this signer's public key
    fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError>;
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

/// Failure caused by addressing an account that is not known to Accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountError {
    UnknownAccount(PublicKey),
}

/// Failure while selecting a signer or validating its signed event.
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
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(state),
                value,
            }),
        }
    }

    /// Returns the shared complete current account snapshot.
    pub fn snapshot(&self) -> Arc<AccountsSnapshot> {
        self.inner.value.snapshot()
    }

    /// Returns the selected account's public key, if one is selected.
    pub fn current_account(&self) -> Option<PublicKey> {
        self.snapshot().current()
    }

    /// Attaches an independently cursor-ed view of the current account state.
    pub fn live(&self) -> Live<AccountsSnapshot> {
        self.inner.value.live()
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
        });
        Ok(())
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
        });
        drop(retired);
        Ok(public_key)
    }

    /// Replaces the signer attached to an already known account.
    ///
    /// # Arguments
    ///
    /// * `signer` - replacement signer, whose public key must already be known
    pub fn replace_signer(&self, signer: Arc<dyn Signer>) -> Result<(), AccountError> {
        let public_key = signer.public_key();
        let availability = signer.availability();
        let (result, retired) = self.mutate(|state| {
            let Some(account) = state.accounts.get_mut(&public_key) else {
                return (
                    false,
                    (Err(AccountError::UnknownAccount(public_key)), Some(signer)),
                );
            };
            let public_changed = account.availability != Some(availability);
            account.availability_observation += 1;
            let retired = account.signer.replace(signer);
            account.availability = Some(availability);
            (public_changed, (Ok(()), retired))
        });
        drop(retired);
        result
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
        });
    }

    /// Reread attachment availability after a signer-provided availability input.
    pub fn refresh_signer_availability(&self, public_key: PublicKey) -> Result<(), AccountError> {
        let (signer, observation) = {
            let mut state = self.inner.state.lock().expect("Accounts lock poisoned");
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

    /// Reports whether a known account has an available attached signer.
    ///
    /// # Arguments
    ///
    /// * `public_key` - account whose signing capability is queried
    pub fn can_sign_as(&self, public_key: PublicKey) -> bool {
        self.snapshot()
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

    fn mutate<R>(&self, mutate: impl FnOnce(&mut State) -> (bool, R)) -> R {
        let (notification, result) = {
            let mut state = self.inner.state.lock().expect("Accounts lock poisoned");
            let (changed, result) = mutate(&mut state);
            let notification = changed.then(|| Self::commit(&self.inner, &mut state));
            (notification, result)
        };
        if let Some(notification) = notification {
            notification.notify();
        }
        result
    }

    fn commit(inner: &Inner, state: &mut State) -> Notification<AccountsSnapshot> {
        state.revision = state.revision.next();
        inner
            .value
            .replace(state.snapshot())
            .expect("Accounts live value remains open while its owner exists")
    }
}
