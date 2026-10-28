use fava_event_builder::EventBuilder;
use fava_primitives::{Kind, Timestamp};

use super::*;

/// BIP-340 test vector 0: private key 3 has this x-only public key.
#[test]
fn private_key_three_has_the_bip340_vector_public_key() {
    let mut private_key = [0u8; 32];
    private_key[31] = 3;
    let signer = LocalSigner::from_private_key_bytes(private_key).unwrap();

    assert_eq!(
        signer.public_key().to_hex(),
        "f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9"
    );
    assert_eq!(signer.private_key_bytes(), private_key);
}

#[test]
fn an_invalid_private_key_is_refused() {
    assert!(LocalSigner::from_private_key_bytes([0; 32]).is_none());
    assert!(LocalSigner::from_private_key_bytes([0xff; 32]).is_none());
}

#[tokio::test]
async fn a_signed_event_verifies() {
    let signer = LocalSigner::generate();
    let mut event = EventBuilder::new()
        .kind(Kind::TEXT_NOTE)
        .content("hello")
        .created_at(Timestamp::from_secs(1))
        .finalize(signer.public_key())
        .unwrap();

    event.sig = Some(signer.sign(&event).await.unwrap());

    assert_eq!(event.verify(), Ok(()));
}

#[tokio::test]
async fn an_event_authored_by_another_key_is_refused_with_a_pubkey_mismatch() {
    let signer = LocalSigner::generate();
    let other = LocalSigner::generate();
    let event = EventBuilder::new()
        .kind(Kind::TEXT_NOTE)
        .content("hello")
        .created_at(Timestamp::from_secs(1))
        .finalize(other.public_key())
        .unwrap();

    let error = signer.sign(&event).await.unwrap_err();

    assert!(error.to_string().contains("pubkey mismatch"), "{error}");
}
