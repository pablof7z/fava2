use fava_event_builder::EventBuilder;
use fava_nip19::Nip19;
use fava_primitives::{Kind, Timestamp};

use super::*;

/// BIP-340 test vector 0: private key 3 has this x-only public key.
#[test]
fn private_key_three_has_the_bip340_vector_public_key() {
    let mut private_key = [0u8; 32];
    private_key[31] = 3;
    let signer = LocalSigner::try_from(private_key).unwrap();

    assert_eq!(
        signer.public_key().to_hex(),
        "f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9"
    );
    assert_eq!(signer.private_key_bytes(), private_key);
}

#[test]
fn an_invalid_private_key_is_refused() {
    assert!(LocalSigner::try_from([0u8; 32]).is_err());
    assert!(LocalSigner::try_from([0xffu8; 32]).is_err());
}

#[test]
fn a_decoded_nsec_becomes_a_signer_and_other_entities_are_refused() {
    let original = LocalSigner::generate();
    let nsec = fava_nip19::encode(&Nip19::Nsec(original.private_key_bytes())).unwrap();

    let imported = LocalSigner::try_from(fava_nip19::decode(&nsec).unwrap()).unwrap();
    let npub = fava_nip19::encode(&Nip19::Npub(original.public_key())).unwrap();

    assert_eq!(imported.public_key(), original.public_key());
    assert!(LocalSigner::try_from(fava_nip19::decode(&npub).unwrap()).is_err());
    assert!(LocalSigner::try_from(Nip19::Nsec([0; 32])).is_err());
}

#[tokio::test]
async fn a_signature_over_a_finalized_event_verifies() {
    let signer = LocalSigner::generate();
    let mut event = EventBuilder::new()
        .kind(Kind::TEXT_NOTE)
        .content("hello")
        .created_at(Timestamp::from_secs(1))
        .finalize(signer.public_key())
        .unwrap();

    event.sig = Some(signer.signature(&event).await.unwrap());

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

    let error = signer.signature(&event).await.unwrap_err();

    assert!(error.to_string().contains("pubkey mismatch"), "{error}");
}

#[tokio::test]
async fn signing_a_builder_returns_a_verifying_event_by_the_signer() {
    let signer = LocalSigner::generate();

    let event = signer
        .sign(EventBuilder::new().kind(1).content("hello"))
        .await
        .unwrap();

    assert_eq!(event.pubkey, signer.public_key());
    assert_eq!(event.content, "hello");
    assert_eq!(event.verify(), Ok(()));
}

#[tokio::test]
async fn an_event_signed_by_another_key_is_re_signed_as_this_one_and_verifies() {
    let signer = LocalSigner::generate();
    let other = LocalSigner::generate();
    let original = other
        .sign(EventBuilder::new().kind(7).content("+"))
        .await
        .unwrap();

    let derived = signer.sign(&original).await.unwrap();

    assert_eq!(derived.pubkey, signer.public_key());
    assert_eq!(derived.content, original.content);
    assert_eq!(derived.verify(), Ok(()));
}

/// The local signer's future is ready at once, so no runtime is needed to drive it.
#[test]
fn signing_completes_with_one_poll_and_no_runtime() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    let signer = LocalSigner::generate();
    let mut signing = Box::pin(signer.sign(EventBuilder::new().kind(1).content("hello")));

    let Poll::Ready(result) = signing
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    else {
        panic!("a local signer answers on the first poll");
    };

    let event = result.unwrap();
    assert_eq!(event.pubkey, signer.public_key());
    assert_eq!(event.verify(), Ok(()));
}
