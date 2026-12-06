use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava_primitives::{Event, KIND_AUTH, PublicKey, RelayUrl, Tag, Tags, Timestamp, compute_id};
use fava_signer::Signer;

/// NIP-42 authentication challenge handed to an [`AuthenticationPolicy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthenticationChallenge {
    /// URL of the challenging relay.
    pub relay: RelayUrl,
    /// Challenge string sent by the relay in `["AUTH", "<challenge>"]`.
    pub challenge: String,
    /// Acting account of the refused or unanimous active work, or `None` if anonymous or mixed.
    pub account: Option<PublicKey>,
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
        let decision = policy.decide(challenge.clone()).await;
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
