use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

use crate::accounts::{SigningCompletion, SigningResult, Signer};
use crate::types::{Event, EventBuilder, PublicationId};

/// Intercepts sign calls so tests can inspect or control the signing step.
pub struct FakeSigner {
    #[allow(dead_code)]
    requests: Arc<Mutex<Vec<PendingSign>>>,
}

pub struct PendingSign {
    pub pub_id: PublicationId,
    pub generation: u64,
    pub builder: EventBuilder,
    pub result_tx: mpsc::UnboundedSender<SigningCompletion>,
}

impl FakeSigner {
    pub fn new() -> (Arc<Self>, Arc<Mutex<Vec<PendingSign>>>) {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let signer = Arc::new(Self {
            requests: requests.clone(),
        });
        (signer, requests)
    }
}

impl Signer for FakeSigner {
    fn sign(&self, builder: &EventBuilder) -> Result<Event, String> {
        Ok(Event::from_builder(builder))
    }
}

/// A signer that automatically produces a valid event immediately.
pub struct AutoSigner;

impl Signer for AutoSigner {
    fn sign(&self, builder: &EventBuilder) -> Result<Event, String> {
        Ok(Event::from_builder(builder))
    }
}

/// A signer that refuses every signing request with a fixed reason.
pub struct RefusingSigner(pub String);

impl Signer for RefusingSigner {
    fn sign(&self, _builder: &EventBuilder) -> Result<Event, String> {
        Err(self.0.clone())
    }
}

/// Outcome the controlled signer will produce.
#[derive(Debug, Clone)]
pub enum SignOutcome {
    Sign,
    Refuse(String),
}

/// A signer controlled by the test: collects raw sign requests and lets
/// the test resolve them synchronously via `resolve_next`.
pub struct ControlledSigner {
    outcome: Mutex<SignOutcome>,
}

impl ControlledSigner {
    pub fn new(outcome: SignOutcome) -> Arc<Self> {
        Arc::new(Self {
            outcome: Mutex::new(outcome),
        })
    }

    pub fn set_outcome(&self, outcome: SignOutcome) {
        *self.outcome.lock().unwrap() = outcome;
    }
}

impl Signer for ControlledSigner {
    fn sign(&self, builder: &EventBuilder) -> Result<Event, String> {
        let outcome = self.outcome.lock().unwrap().clone();
        match outcome {
            SignOutcome::Sign => Ok(Event::from_builder(builder)),
            SignOutcome::Refuse(reason) => Err(reason),
        }
    }
}

/// An Accounts-level interceptor: replaces `Accounts::sign` with a hook
/// so tests can inject `Refused` completions directly.
///
/// Rather than subclassing Accounts, tests use `ControlledAccounts` which
/// wraps the completion channel and intercepts before calling the signer.
pub struct PendingSignRequest {
    pub pub_id: PublicationId,
    pub generation: u64,
    pub builder: EventBuilder,
    pub result_tx: mpsc::UnboundedSender<SigningCompletion>,
}

impl PendingSignRequest {
    pub fn approve(self) {
        let event = Event::from_builder(&self.builder);
        let _ = self.result_tx.send(SigningCompletion {
            pub_id: self.pub_id,
            generation: self.generation,
            result: SigningResult::Signed(event),
        });
    }

    pub fn refuse(self, reason: impl Into<String>) {
        let _ = self.result_tx.send(SigningCompletion {
            pub_id: self.pub_id,
            generation: self.generation,
            result: SigningResult::Refused(reason.into()),
        });
    }
}
