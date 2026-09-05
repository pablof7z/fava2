use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::mpsc;

use crate::types::{Event, EventBuilder, PublicKey, PublicationId};

/// The signing primitive. Accounts owns one signer per attached account.
pub trait Signer: Send + Sync {
    /// Sign the builder. Returns `Ok(event)` or `Err(reason)` to refuse.
    fn sign(&self, builder: &EventBuilder) -> Result<Event, String>;
}

/// Returned when no signer is attached for the requested account.
#[derive(Debug)]
pub struct NoSigner(pub PublicKey);

impl std::fmt::Display for NoSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no signer attached for {}", self.0)
    }
}

/// A signing completion message from a signer back to Publications.
#[derive(Debug)]
pub struct SigningCompletion {
    pub pub_id: PublicationId,
    pub generation: u64,
    pub result: SigningResult,
}

#[derive(Debug)]
pub enum SigningResult {
    Signed(Event),
    Refused(String),
}

struct Inner {
    signers: HashMap<PublicKey, Arc<dyn Signer>>,
}

/// Owns signer attachment per account and the `sign()` primitive.
/// Publications reads from Accounts; Accounts does not own Publications state.
pub struct Accounts {
    inner: Mutex<Inner>,
    attach_tx: mpsc::UnboundedSender<(PublicKey, Arc<dyn Signer>)>,
}

impl Accounts {
    /// Create Accounts and the channel through which newly attached signers are
    /// reported to Publications (so it can retry publications awaiting a signer).
    pub fn new() -> (Arc<Self>, mpsc::UnboundedReceiver<(PublicKey, Arc<dyn Signer>)>) {
        let (attach_tx, attach_rx) = mpsc::unbounded_channel();
        let accounts = Arc::new(Self {
            inner: Mutex::new(Inner {
                signers: HashMap::new(),
            }),
            attach_tx,
        });
        (accounts, attach_rx)
    }

    /// Attach a signer for `pubkey`. Notifies Publications of the new signer.
    pub fn attach(&self, pubkey: PublicKey, signer: Arc<dyn Signer>) {
        {
            let mut inner = self.inner.lock().unwrap();
            inner.signers.insert(pubkey, signer.clone());
        }
        // Notify Publications; if receiver is gone we don't care.
        let _ = self.attach_tx.send((pubkey, signer));
    }

    /// Whether a signer is currently attached for `pubkey`.
    pub fn is_available_for(&self, pubkey: &PublicKey) -> bool {
        self.inner.lock().unwrap().signers.contains_key(pubkey)
    }

    /// Invoke the signer for `author` asynchronously (via a detached task).
    /// The signer calls are non-blocking from the Publications perspective:
    /// the completion is delivered back via `result_tx`.
    ///
    /// Returns `Err(NoSigner)` synchronously if no signer is attached.
    pub fn sign(
        &self,
        pub_id: PublicationId,
        generation: u64,
        builder: EventBuilder,
        author: PublicKey,
        result_tx: mpsc::UnboundedSender<SigningCompletion>,
    ) -> Result<(), NoSigner> {
        let signer = {
            let inner = self.inner.lock().unwrap();
            inner.signers.get(&author).cloned().ok_or(NoSigner(author))?
        };
        tokio::spawn(async move {
            let result = match signer.sign(&builder) {
                Ok(event) => SigningResult::Signed(event),
                Err(reason) => SigningResult::Refused(reason),
            };
            let _ = result_tx.send(SigningCompletion {
                pub_id,
                generation,
                result,
            });
        });
        Ok(())
    }
}
