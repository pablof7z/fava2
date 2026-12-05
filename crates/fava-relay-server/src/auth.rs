//! Server-side NIP-42 `AUTH` configuration, challenge generation, and kind `22242` verification.

use std::time::Duration;

use fava_event_model::rules::{VerifyTrust, verify_event};
use fava_primitives::{Event, KIND_AUTH, RelayUrl, Timestamp};

/// Default allowed clock skew around current time for NIP-42 authentication events (±10 minutes).
pub const DEFAULT_AUTH_FRESHNESS_WINDOW: Duration = Duration::from_secs(600);

/// Server-side NIP-42 authentication settings.
#[derive(Debug, Clone)]
pub struct AuthConfig {
    /// Canonical relay URL validated against the kind `22242` `relay` tag.
    /// When `None`, defaults to `ws://<bound_local_addr>`.
    pub relay_url: Option<RelayUrl>,
    /// Allowed clock skew around current time (default: 600s / ±10 min).
    pub freshness_window: Duration,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            relay_url: None,
            freshness_window: DEFAULT_AUTH_FRESHNESS_WINDOW,
        }
    }
}

/// Generates a 32-byte cryptographically random lowercase hex challenge string.
pub(crate) fn generate_challenge() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("OS CSPRNG unavailable for NIP-42 challenge");
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Validates a client's NIP-42 `AUTH` event against the connection's issued challenge, expected
/// canonical relay URL, and freshness window.
pub(crate) fn verify_auth_event(
    event: &Event,
    expected_challenge: &str,
    expected_relay: &RelayUrl,
    freshness_window: Duration,
    now: Timestamp,
) -> Result<(), String> {
    if let Err(err) = verify_event(event, VerifyTrust::Untrusted) {
        return Err(format!("invalid: {err}"));
    }
    if event.kind != KIND_AUTH {
        return Err("invalid: AUTH event must be kind 22242".to_owned());
    }

    let challenge_matches = event
        .tags
        .iter()
        .any(|tag| tag.kind() == "challenge" && tag.content() == Some(expected_challenge));
    if !challenge_matches {
        return Err("invalid: AUTH challenge tag does not match connection challenge".to_owned());
    }

    let relay_matches = event.tags.iter().any(|tag| {
        tag.kind() == "relay"
            && tag
                .content()
                .and_then(|value| RelayUrl::parse(value).ok())
                .is_some_and(|url| &url == expected_relay)
    });
    if !relay_matches {
        return Err("invalid: AUTH relay tag does not match relay URL".to_owned());
    }

    let skew = event.created_at.as_secs().abs_diff(now.as_secs());
    if skew > freshness_window.as_secs() {
        return Err("invalid: AUTH event timestamp is outside freshness window".to_owned());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_primitives::{KIND_TEXT_NOTE, Signature, Tag};
    use fava_test_support::TestAccount;

    async fn sign_auth(
        account: &TestAccount,
        kind: u16,
        created_at: u64,
        tags: Vec<Tag>,
    ) -> Event {
        account
            .sign(
                EventBuilder::new()
                    .kind(kind)
                    .add_tags(tags)
                    .created_at(Timestamp::from_secs(created_at))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await
    }

    #[test]
    fn generates_distinct_64_char_hex_challenges() {
        let a = generate_challenge();
        let b = generate_challenge();
        assert_eq!(a.len(), 64);
        assert_eq!(b.len(), 64);
        assert!(a.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
        assert_ne!(a, b);
    }

    #[tokio::test]
    async fn verifies_valid_and_rejects_invalid_auth_events() {
        let alice = TestAccount::new("auth-alice");
        let now = Timestamp::from_secs(1_700_000_000);
        let window = DEFAULT_AUTH_FRESHNESS_WINDOW;
        let expected_relay = RelayUrl::parse("ws://127.0.0.1:8080").unwrap();
        let challenge = "challenge-hex-123";

        // Valid with trailing slash normalization on relay URL.
        let valid = sign_auth(
            &alice,
            KIND_AUTH,
            now.as_secs(),
            vec![
                Tag::custom("challenge", [challenge]),
                Tag::custom("relay", ["ws://127.0.0.1:8080/"]),
            ],
        )
        .await;
        assert_eq!(
            verify_auth_event(&valid, challenge, &expected_relay, window, now),
            Ok(())
        );

        // Wrong kind.
        let wrong_kind = sign_auth(
            &alice,
            KIND_TEXT_NOTE,
            now.as_secs(),
            vec![
                Tag::custom("challenge", [challenge]),
                Tag::custom("relay", [expected_relay.as_str()]),
            ],
        )
        .await;
        assert!(verify_auth_event(&wrong_kind, challenge, &expected_relay, window, now).is_err());

        // Wrong challenge.
        let wrong_challenge = sign_auth(
            &alice,
            KIND_AUTH,
            now.as_secs(),
            vec![
                Tag::custom("challenge", ["other"]),
                Tag::custom("relay", [expected_relay.as_str()]),
            ],
        )
        .await;
        assert!(
            verify_auth_event(&wrong_challenge, challenge, &expected_relay, window, now).is_err()
        );

        // Wrong relay URL.
        let wrong_relay = sign_auth(
            &alice,
            KIND_AUTH,
            now.as_secs(),
            vec![
                Tag::custom("challenge", [challenge]),
                Tag::custom("relay", ["ws://127.0.0.1:9999"]),
            ],
        )
        .await;
        assert!(verify_auth_event(&wrong_relay, challenge, &expected_relay, window, now).is_err());

        // Stale timestamp (past window) and far-future timestamp.
        let stale = sign_auth(
            &alice,
            KIND_AUTH,
            now.as_secs() - window.as_secs() - 1,
            vec![
                Tag::custom("challenge", [challenge]),
                Tag::custom("relay", [expected_relay.as_str()]),
            ],
        )
        .await;
        assert!(verify_auth_event(&stale, challenge, &expected_relay, window, now).is_err());

        let future = sign_auth(
            &alice,
            KIND_AUTH,
            now.as_secs() + window.as_secs() + 1,
            vec![
                Tag::custom("challenge", [challenge]),
                Tag::custom("relay", [expected_relay.as_str()]),
            ],
        )
        .await;
        assert!(verify_auth_event(&future, challenge, &expected_relay, window, now).is_err());

        // Bad signature.
        let mut bad_sig = valid;
        bad_sig.sig = Some(Signature::from_byte_array([0x55; 64]));
        assert!(verify_auth_event(&bad_sig, challenge, &expected_relay, window, now).is_err());
    }
}
