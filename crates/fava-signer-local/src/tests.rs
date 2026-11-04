use fava_event_builder::{Draft, EventBuilder};
use fava_nip19::Nip19;
use fava_primitives::{KIND_TEXT_NOTE, Timestamp};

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
        .kind(KIND_TEXT_NOTE)
        .set_content("hello")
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
        .kind(KIND_TEXT_NOTE)
        .set_content("hello")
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
        .sign(EventBuilder::new().kind(1).set_content("hello"))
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
        .sign(EventBuilder::new().kind(7).set_content("+"))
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
    let mut signing = Box::pin(signer.sign(EventBuilder::new().kind(1).set_content("hello")));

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

fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|index| u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).unwrap())
        .collect()
}

fn array<const N: usize>(text: &str) -> [u8; N] {
    hex(text).try_into().unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn vectors() -> serde_json::Value {
    let all: serde_json::Value =
        serde_json::from_str(include_str!("vectors/nip44.vectors.json")).unwrap();
    all["v2"].clone()
}

fn signer_from(secret_hex: &str) -> LocalSigner {
    LocalSigner::try_from(array::<32>(secret_hex)).unwrap()
}

fn peer(hex_key: &str) -> PublicKey {
    PublicKey::from_byte_array(array(hex_key))
}

fn nip44_conversation_key(secret_hex: &str, peer_hex: &str) -> Result<[u8; 32], SignerError> {
    let signer = signer_from(secret_hex);
    shared_x(&signer.keypair, peer(peer_hex)).map(|x| nip44::conversation_key(&x))
}

/// NIP-44 official vectors: conversation keys.
#[test]
fn nip44_conversation_keys_match_the_official_vectors() {
    let vectors = vectors();
    for case in vectors["valid"]["get_conversation_key"].as_array().unwrap() {
        let key = nip44_conversation_key(
            case["sec1"].as_str().unwrap(),
            case["pub2"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(key, array::<32>(case["conversation_key"].as_str().unwrap()));
    }
    for case in vectors["invalid"]["get_conversation_key"]
        .as_array()
        .unwrap()
    {
        let sec1 = case["sec1"].as_str().unwrap();
        let rejected = match LocalSigner::try_from(array::<32>(sec1)) {
            Err(_) => true,
            Ok(_) => nip44_conversation_key(sec1, case["pub2"].as_str().unwrap()).is_err(),
        };
        assert!(rejected, "{}", case["note"]);
    }
}

/// NIP-44 official vectors: message keys and padded lengths.
#[test]
fn nip44_message_keys_and_padding_match_the_official_vectors() {
    let vectors = vectors();
    let keys = &vectors["valid"]["get_message_keys"];
    let conversation_key = array::<32>(keys["conversation_key"].as_str().unwrap());
    for case in keys["keys"].as_array().unwrap() {
        let derived =
            nip44::message_keys(&conversation_key, &array(case["nonce"].as_str().unwrap()));
        assert_eq!(
            derived.chacha_key,
            array::<32>(case["chacha_key"].as_str().unwrap())
        );
        assert_eq!(
            derived.chacha_nonce,
            array::<12>(case["chacha_nonce"].as_str().unwrap())
        );
        assert_eq!(
            derived.hmac_key,
            array::<32>(case["hmac_key"].as_str().unwrap())
        );
    }
    for case in vectors["valid"]["calc_padded_len"].as_array().unwrap() {
        let [length, padded] = [0, 1].map(|index| case[index].as_u64().unwrap() as usize);
        assert_eq!(nip44::padded_len(length), padded);
    }
}

/// NIP-44 official vectors: payloads encrypt to the vector and decrypt from both sides.
#[tokio::test]
async fn nip44_payloads_match_the_official_vectors() {
    let vectors = vectors();
    for case in vectors["valid"]["encrypt_decrypt"].as_array().unwrap() {
        let [sec1, sec2] = ["sec1", "sec2"].map(|name| case[name].as_str().unwrap());
        let (one, two) = (signer_from(sec1), signer_from(sec2));
        let plaintext = case["plaintext"].as_str().unwrap();
        let payload = case["payload"].as_str().unwrap();
        let conversation_key = nip44_conversation_key(sec1, &two.public_key().to_hex()).unwrap();

        assert_eq!(
            nip44::encrypt(
                &conversation_key,
                array(case["nonce"].as_str().unwrap()),
                plaintext
            )
            .unwrap(),
            payload
        );
        let from_two = two
            .nip44()
            .unwrap()
            .decrypt(one.public_key(), payload)
            .await;
        let from_one = one
            .nip44()
            .unwrap()
            .decrypt(two.public_key(), payload)
            .await;
        assert_eq!(from_two.unwrap(), plaintext);
        assert_eq!(from_one.unwrap(), plaintext);
    }
    for case in vectors["valid"]["encrypt_decrypt_long_msg"]
        .as_array()
        .unwrap()
    {
        let conversation_key = array::<32>(case["conversation_key"].as_str().unwrap());
        let plaintext = case["pattern"]
            .as_str()
            .unwrap()
            .repeat(case["repeat"].as_u64().unwrap() as usize);
        let payload = nip44::encrypt(
            &conversation_key,
            array(case["nonce"].as_str().unwrap()),
            &plaintext,
        )
        .unwrap();

        assert_eq!(
            sha256_hex(plaintext.as_bytes()),
            case["plaintext_sha256"].as_str().unwrap()
        );
        assert_eq!(
            sha256_hex(payload.as_bytes()),
            case["payload_sha256"].as_str().unwrap()
        );
        assert_eq!(
            nip44::decrypt(&conversation_key, &payload).unwrap(),
            plaintext
        );
    }
}

/// NIP-44 official vectors: refused plaintext lengths and refused payloads.
#[test]
fn nip44_invalid_lengths_and_payloads_are_refused() {
    let vectors = vectors();
    let key = [7u8; 32];
    for length in vectors["invalid"]["encrypt_msg_lengths"]
        .as_array()
        .unwrap()
    {
        let plaintext = "a".repeat(length.as_u64().unwrap() as usize);
        assert!(nip44::encrypt(&key, [0; 32], &plaintext).is_err());
    }
    for case in vectors["invalid"]["decrypt"].as_array().unwrap() {
        let conversation_key = array::<32>(case["conversation_key"].as_str().unwrap());
        let payload = case["payload"].as_str().unwrap();
        assert!(
            nip44::decrypt(&conversation_key, payload).is_err(),
            "{}",
            case["note"]
        );
    }
}

#[tokio::test]
async fn nip44_round_trips_between_two_signers_and_to_oneself() {
    let alice = LocalSigner::generate();
    let bob = LocalSigner::generate();
    let (to_bob, from_alice) = (alice.nip44().unwrap(), bob.nip44().unwrap());

    let sealed = to_bob.encrypt(bob.public_key(), "héllo 🌍").await.unwrap();
    assert_eq!(
        from_alice
            .decrypt(alice.public_key(), &sealed)
            .await
            .unwrap(),
        "héllo 🌍"
    );
    assert!(to_bob.decrypt(alice.public_key(), &sealed).await.is_err());

    let own = to_bob.encrypt(alice.public_key(), "private").await.unwrap();
    assert_eq!(
        to_bob.decrypt(alice.public_key(), &own).await.unwrap(),
        "private"
    );
}

#[tokio::test]
async fn a_peer_that_is_not_a_curve_point_is_refused() {
    let signer = LocalSigner::generate();
    let off_curve = PublicKey::from_byte_array([0xff; 32]);

    assert!(
        signer
            .nip44()
            .unwrap()
            .encrypt(off_curve, "x")
            .await
            .is_err()
    );
    assert!(
        signer
            .nip04()
            .unwrap()
            .encrypt(off_curve, "x")
            .await
            .is_err()
    );
}

/// Ciphertext made independently with `openssl enc -aes-256-cbc` under the x coordinate of 2G
/// (private keys 1 and 2), IV 00..0f.
#[tokio::test]
async fn nip04_matches_the_standard_aes_256_cbc_scheme() {
    let one = signer_from(&format!("{:0>64}", "1"));
    let two = signer_from(&format!("{:0>64}", "2"));
    let shared = shared_x(&one.keypair, two.public_key()).unwrap();
    let text = "0CUe+wSt9RiprtqKS6j3eg==?iv=AAECAwQFBgcICQoLDA0ODw==";

    assert_eq!(
        nip04::encrypt(
            &shared,
            array("000102030405060708090a0b0c0d0e0f"),
            "hello nostr"
        ),
        text
    );
    let from_one = one.nip04().unwrap().decrypt(two.public_key(), text).await;
    let from_two = two.nip04().unwrap().decrypt(one.public_key(), text).await;
    assert_eq!(from_one.unwrap(), "hello nostr");
    assert_eq!(from_two.unwrap(), "hello nostr");
}

#[tokio::test]
async fn nip04_round_trips_and_refuses_malformed_text() {
    let alice = LocalSigner::generate();
    let bob = LocalSigner::generate();
    let nip04 = alice.nip04().unwrap();

    let sealed = nip04.encrypt(bob.public_key(), "hello").await.unwrap();
    assert!(sealed.contains("?iv="));
    let opened = bob
        .nip04()
        .unwrap()
        .decrypt(alice.public_key(), &sealed)
        .await;
    assert_eq!(opened.unwrap(), "hello");
    for bad in ["", "no-iv", "!!!?iv=AAAA", "AAAA?iv=AAAA"] {
        assert!(nip04.decrypt(bob.public_key(), bad).await.is_err(), "{bad}");
    }
}
