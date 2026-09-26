//! Authentication and NIP-11 value types used by one relay.

use std::sync::Arc;

use fava_live::Value;
use nostr::prelude::{Event, EventBuilder, Kind, PublicKey, RelayUrl, Tag};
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
    /// Signs `builder`, the relay's NIP-42 AUTH event, as `account`.
    fn sign(&self, account: PublicKey, builder: EventBuilder) -> BoxFuture<Result<Event, String>>;
}

/// The NIP-42 AUTH event answering `challenge` from `relay`.
pub(crate) fn auth_builder(relay: &RelayUrl, challenge: &str) -> Result<EventBuilder, String> {
    Ok(EventBuilder::new(Kind::from(22242), "")
        .tag(Tag::parse(["relay", relay.as_str()]).map_err(|error| error.to_string())?)
        .tag(Tag::parse(["challenge", challenge]).map_err(|error| error.to_string())?))
}

pub(crate) struct NoSigner;

impl AuthenticationSigner for NoSigner {
    fn sign(&self, _: PublicKey, _: EventBuilder) -> BoxFuture<Result<Event, String>> {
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
