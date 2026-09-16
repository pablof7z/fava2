//! Authentication and NIP-11 value types used by one relay.

use std::sync::Arc;

use fava_live::Value;
use nostr::prelude::{Event, PublicKey, RelayUrl};
use serde_json::Value as JsonValue;

use crate::transport::BoxFuture;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub text: String,
    pub attempt: u64,
    pub required_account: Option<PublicKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthenticationDecision {
    Decline,
    Authenticate { account: PublicKey },
}

pub type AuthenticationDecisionFuture = BoxFuture<AuthenticationDecision>;

pub trait AuthenticationPolicy: Send + Sync + 'static {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Decline;

impl AuthenticationPolicy for Decline {
    fn decide(&self, _: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        Box::pin(async { AuthenticationDecision::Decline })
    }
}

pub trait AuthenticationSigner: Send + Sync + 'static {
    /// Signs a NIP-42 AUTH event for `account`.
    fn sign(
        &self,
        account: PublicKey,
        relay: RelayUrl,
        challenge: String,
    ) -> BoxFuture<Result<Event, String>>;
}

pub(crate) struct NoSigner;

impl AuthenticationSigner for NoSigner {
    fn sign(&self, _: PublicKey, _: RelayUrl, _: String) -> BoxFuture<Result<Event, String>> {
        Box::pin(async { Err("no authentication signer is installed".into()) })
    }
}

pub(crate) struct Authentication {
    pub(crate) policy: Arc<dyn AuthenticationPolicy>,
    pub(crate) signer: Arc<dyn AuthenticationSigner>,
}

/// A relay's NIP-11 document.
#[derive(Debug, Clone, PartialEq)]
pub struct RelayDocument {
    pub fields: JsonValue,
    pub self_key: Option<PublicKey>,
}

pub(crate) type DocumentState = Option<Result<RelayDocument, String>>;

pub(crate) struct DocumentSlot {
    pub(crate) value: Value<DocumentState>,
    pub(crate) requested: std::sync::atomic::AtomicBool,
    pub(crate) connections: std::sync::atomic::AtomicU64,
}
