use std::sync::Arc;

use fava::Session;
use fava_primitives::{Event, Timestamp};
use fava_signer::{SignError, Signer};
use fava_signer_local::LocalSigner;
use fava_test_support::TestAccount;

use super::test_fava;
use crate::{AuthAction, BlobHash, BlossomError, KIND_AUTH, auth_event};

fn tag_value<'a>(event: &'a Event, name: &str) -> Option<&'a str> {
    event
        .tags
        .iter()
        .find(|tag| tag.kind() == name)
        .and_then(|tag| tag.content())
}

#[test]
fn auth_event_builds_bud_tags_for_all_actions() {
    let author = TestAccount::new("author").public_key();
    let hash = BlobHash::sha256(b"blob");
    let exp = Timestamp::from_secs(1_900_000_000);

    for (action, expected_verb, expect_x) in [
        (AuthAction::Upload(hash), "upload", true),
        (AuthAction::Get(hash), "get", true),
        (AuthAction::List, "list", false),
        (AuthAction::Delete(hash), "delete", true),
    ] {
        let event = auth_event(action, exp).finalize(author).unwrap();
        assert_eq!(event.kind, KIND_AUTH);
        assert!(!event.content.is_empty());
        assert_eq!(tag_value(&event, "t"), Some(expected_verb));
        assert_eq!(tag_value(&event, "expiration"), Some("1900000000"));
        if expect_x {
            assert_eq!(tag_value(&event, "x"), Some(hash.to_hex().as_str()));
        } else {
            assert_eq!(tag_value(&event, "x"), None);
        }
    }
}

#[tokio::test]
async fn sign_auth_header_uses_logged_in_or_explicit_signer_and_fails_when_logged_out() {
    let fava = test_fava();
    let hash = BlobHash::sha256(b"auth test");

    // Logged out -> NoSigner
    let err = crate::auth::sign_auth_header(&fava, None, AuthAction::Upload(hash), None)
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Sign(SignError::NoSigner));

    // Read-only session -> NoSigner
    let ro = TestAccount::new("ro");
    fava.log_in(Session::ReadOnly(ro.public_key()));
    let err = crate::auth::sign_auth_header(&fava, None, AuthAction::Delete(hash), None)
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Sign(SignError::NoSigner));

    // Logged-in LocalSigner
    let local: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    let expected_pubkey = local.public_key();
    fava.log_in(Arc::clone(&local));

    let header = crate::auth::sign_auth_header(&fava, None, AuthAction::Upload(hash), None)
        .await
        .unwrap();
    let encoded = header.strip_prefix("Nostr ").unwrap();
    let decoded_bytes =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded).unwrap();
    let event: Event = serde_json::from_slice(&decoded_bytes).unwrap();
    event.verify().unwrap();
    assert_eq!(event.pubkey, expected_pubkey);
    assert_eq!(event.kind, KIND_AUTH);
    assert_eq!(tag_value(&event, "t"), Some("upload"));
    assert_eq!(tag_value(&event, "x"), Some(hash.to_hex().as_str()));

    // Explicit signer session overrides logged-in signer
    let other: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    let other_session = fava::Session::from(Arc::clone(&other));
    let header_other =
        crate::auth::sign_auth_header(&fava, Some(&other_session), AuthAction::List, None)
            .await
            .unwrap();
    let encoded = header_other.strip_prefix("Nostr ").unwrap();
    let decoded_bytes =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded).unwrap();
    let other_event: Event = serde_json::from_slice(&decoded_bytes).unwrap();
    other_event.verify().unwrap();
    assert_eq!(other_event.pubkey, other.public_key());
    assert_eq!(tag_value(&other_event, "t"), Some("list"));

    // Explicit read-only session overrides logged-in signer and fails with NoSigner
    let read_only = fava::Session::ReadOnly(other.public_key());
    let err = crate::auth::sign_auth_header(&fava, Some(&read_only), AuthAction::List, None)
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Sign(SignError::NoSigner));
}
