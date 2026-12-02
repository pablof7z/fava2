use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava_primitives::{Event, KIND_AUTH, PublicKey, RelayUrl, Tag, Tags, Timestamp, compute_id};
use fava_signer::Signer;

/// Acting identity attached to a [`Relay::send`](crate::Relay::send) or
/// [`ReqOptions`](crate::ReqOptions) operation.
#[derive(Clone)]
pub struct AuthIdentity {
    /// Acting account public key.
    pub account: PublicKey,
    /// Optional signer for `account`.
    pub signer: Option<Arc<dyn Signer>>,
}

impl AuthIdentity {
    /// Identity with an account public key and no signer.
    pub fn read_only(account: PublicKey) -> Self {
        Self {
            account,
            signer: None,
        }
    }

    /// Identity carrying a signer; its account is `signer.public_key()`.
    pub fn with_signer(signer: Arc<dyn Signer>) -> Self {
        Self {
            account: signer.public_key(),
            signer: Some(signer),
        }
    }
}

impl fmt::Debug for AuthIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuthIdentity")
            .field("account", &self.account)
            .field("has_signer", &self.signer.is_some())
            .finish()
    }
}

/// NIP-42 authentication challenge handed to an [`AuthenticationPolicy`].
#[derive(Clone)]
pub struct AuthenticationChallenge {
    /// URL of the challenging relay.
    pub relay: RelayUrl,
    /// Challenge string sent by the relay in `["AUTH", "<challenge>"]`.
    pub challenge: String,
    /// Acting account of the refused or active work, or `None` if anonymous or mixed.
    pub account: Option<PublicKey>,
    /// Available signer for `account`, when one was supplied with the work.
    pub signer: Option<Arc<dyn Signer>>,
}

impl fmt::Debug for AuthenticationChallenge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuthenticationChallenge")
            .field("relay", &self.relay)
            .field("challenge", &self.challenge)
            .field("account", &self.account)
            .field("has_signer", &self.signer.is_some())
            .finish()
    }
}

/// Outcome returned by an [`AuthenticationPolicy`].
pub enum AuthenticationDecision {
    /// Authenticate this socket using `signer`.
    Authenticate {
        /// Signer used to sign the kind `22242` `AUTH` event.
        signer: Arc<dyn Signer>,
    },
    /// Decline authentication for this challenge.
    Decline,
}

impl fmt::Debug for AuthenticationDecision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Authenticate { signer } => formatter
                .debug_struct("Authenticate")
                .field("account", &signer.public_key())
                .finish(),
            Self::Decline => formatter.write_str("Decline"),
        }
    }
}

/// Asynchronous result of [`AuthenticationPolicy::decide`].
///
/// Returning `Some(decision)` stops policy chain evaluation; returning `None`
/// passes the challenge to the next policy in the chain.
pub type AuthenticationDecisionFuture =
    Pin<Box<dyn Future<Output = Option<AuthenticationDecision>> + Send + 'static>>;

/// Decides whether a [`Relay`](crate::Relay) socket authenticates to a NIP-42 challenge.
pub trait AuthenticationPolicy: Send + Sync + 'static {
    /// Evaluates `challenge`.
    ///
    /// Returning `Some(decision)` settles the chain; returning `None` falls through
    /// to the next policy (and declines if no later policy decides).
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture;
}

/// Policy that declines every NIP-42 authentication challenge.
#[derive(Debug, Clone, Copy, Default)]
pub struct Decline;

impl AuthenticationPolicy for Decline {
    fn decide(&self, _challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        Box::pin(async { Some(AuthenticationDecision::Decline) })
    }
}

/// Builds an unsigned NIP-42 kind `22242` authentication event.
pub(crate) fn build_auth_event(relay: &RelayUrl, challenge: &str, pubkey: PublicKey) -> Event {
    let created_at = Timestamp::now();
    let tags = Tags::from_list(vec![
        Tag::custom("relay", [relay.as_str()]),
        Tag::custom("challenge", [challenge]),
    ]);
    let content = String::new();
    let id = compute_id(&pubkey, &created_at, KIND_AUTH, &tags, &content);
    Event {
        id,
        pubkey,
        created_at,
        kind: KIND_AUTH,
        tags,
        content,
        sig: None,
    }
}

/// Evaluates `policies` sequentially; first `Some(decision)` wins, else `None`.
pub(crate) async fn evaluate_policies(
    policies: Arc<[Arc<dyn AuthenticationPolicy>]>,
    challenge: AuthenticationChallenge,
) -> Option<AuthenticationDecision> {
    for policy in policies.iter() {
        let decision = policy
            .decide(AuthenticationChallenge {
                relay: challenge.relay.clone(),
                challenge: challenge.challenge.clone(),
                account: challenge.account,
                signer: challenge.signer.clone(),
            })
            .await;
        if decision.is_some() {
            return decision;
        }
    }
    None
}

/// Whether a relay `CLOSED` or `OK false` message starts with the NIP-42 `auth-required:` prefix.
pub(crate) fn is_auth_required(message: &str) -> bool {
    message
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix == "auth-required")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_required_prefix_matches_exact_prefix_before_first_colon() {
        assert!(is_auth_required("auth-required: login first"));
        assert!(is_auth_required("auth-required:"));
        assert!(!is_auth_required("restricted: not a member"));
        assert!(!is_auth_required("auth-required"));
        assert!(!is_auth_required("ERROR: auth-required: something"));
        assert!(!is_auth_required(""));
    }
}
