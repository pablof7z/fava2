use fava_primitives::{EventBuilder, Kind, Timestamp, VerifyError};

use super::*;

/// BIP-340 test vector 0: secret key 3 has this x-only public key.
#[test]
fn secret_key_three_has_the_bip340_vector_public_key() {
    let mut secret = [0u8; 32];
    secret[31] = 3;
    let signer = LocalSigner::from_secret_bytes(secret).unwrap();

    assert_eq!(
        signer.public_key().to_hex(),
        "f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9"
    );
    assert_eq!(signer.secret_bytes(), secret);
}

#[test]
fn an_invalid_secret_key_is_refused() {
    assert!(LocalSigner::from_secret_bytes([0; 32]).is_none());
    assert!(LocalSigner::from_secret_bytes([0xff; 32]).is_none());
}

#[test]
fn a_signed_event_verifies() {
    let signer = LocalSigner::generate();
    let mut event = EventBuilder::new(Kind::TEXT_NOTE, "hello")
        .created_at(Timestamp::from_secs(1))
        .finalize(signer.public_key());

    event.sig = Some(signer.sign(&event).unwrap());

    assert_eq!(event.verify(), Ok(()));
}

#[test]
fn a_signature_by_another_key_does_not_verify() {
    let signer = LocalSigner::generate();
    let other = LocalSigner::generate();
    let mut event = EventBuilder::new(Kind::TEXT_NOTE, "hello").finalize(signer.public_key());

    event.sig = Some(other.sign(&event).unwrap());

    assert_eq!(event.verify(), Err(VerifyError::Signature));
}
