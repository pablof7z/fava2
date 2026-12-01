use std::collections::HashMap;

use cucumber::{World, given, then, when};
use fava_event_builder::{Draft, EventBuilder};
use fava_nip19::Nip19;
use fava_primitives::{Event, Signature, Timestamp};
use fava_signer::{SignError, Signer, SignerError};
use fava_signer_local::{Error as LocalSignerError, LocalSigner};

/// Scenario state for `fava-signer-local` BDD tests.
#[derive(Debug, Default, World)]
struct W {
    generated: Option<LocalSigner>,
    raw_bytes: Option<[u8; 32]>,
    decoded_nip19: Option<Nip19>,
    constructed: Option<Result<LocalSigner, LocalSignerError>>,
    signers: HashMap<String, LocalSigner>,
    original_event: Option<Event>,
    finalized_event: Option<Event>,
    signed_result: Option<Result<Event, SignError>>,
    signature_result: Option<Result<Signature, SignerError>>,
    ciphertext: Option<String>,
}

fn hex_to_bytes32(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64, "expected 64 hex chars");
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("valid hex byte");
    }
    out
}

fn bytes32_to_hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn named_signer<'a>(w: &'a W, name: &str) -> &'a LocalSigner {
    w.signers
        .get(name)
        .unwrap_or_else(|| panic!("no signer named {name}"))
}

fn imported_signer(w: &W) -> &LocalSigner {
    w.constructed
        .as_ref()
        .expect("construct a signer first")
        .as_ref()
        .expect("signer construction should have succeeded")
}

fn signed_event(w: &W) -> &Event {
    w.signed_result
        .as_ref()
        .expect("sign a draft or event first")
        .as_ref()
        .expect("signing should have succeeded")
}

#[given("a generated local signer")]
fn given_generated_signer(w: &mut W) {
    w.generated = Some(LocalSigner::generate());
}

#[given(expr = "a generated local signer named {word}")]
fn given_named_signer(w: &mut W, name: String) {
    w.signers.insert(name, LocalSigner::generate());
}

#[given(expr = "private key hex {string}")]
fn given_private_key_hex(w: &mut W, hex: String) {
    w.raw_bytes = Some(hex_to_bytes32(&hex));
}

#[given(
    expr = "{word} has signed a draft of kind {int} with content {string} at creation time {int}"
)]
async fn given_signed_draft(w: &mut W, name: String, kind: u16, content: String, seconds: u64) {
    let signer = named_signer(w, &name).clone();
    let draft = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .created_at(Timestamp::from_secs(seconds));
    let event = signer.sign(draft).await.expect("fixture signing succeeds");
    w.original_event = Some(event);
}

#[given(
    expr = "a finalized unsigned event of kind {int} by {word} with content {string} at creation time {int}"
)]
fn given_finalized_event(w: &mut W, kind: u16, author: String, content: String, seconds: u64) {
    let pubkey = named_signer(w, &author).public_key();
    let event = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .created_at(Timestamp::from_secs(seconds))
        .finalize(pubkey)
        .expect("finalizing fixture succeeds");
    w.finalized_event = Some(event);
}

#[when("its private key bytes are exported and imported into a new local signer")]
fn when_export_and_import(w: &mut W) {
    let bytes = w
        .generated
        .as_ref()
        .expect("generate a signer first")
        .private_key_bytes();
    w.raw_bytes = Some(bytes);
    w.constructed = Some(LocalSigner::try_from(bytes));
}

#[when("a local signer is constructed from those private key bytes")]
fn when_construct_from_bytes(w: &mut W) {
    let bytes = w.raw_bytes.expect("set private key bytes first");
    w.constructed = Some(LocalSigner::try_from(bytes));
}

#[when("its private key is encoded as a NIP-19 nsec and decoded back")]
fn when_encode_decode_nsec(w: &mut W) {
    let bytes = w
        .generated
        .as_ref()
        .expect("generate a signer first")
        .private_key_bytes();
    let nsec = fava_nip19::encode(&Nip19::Nsec(bytes)).expect("encode nsec");
    w.decoded_nip19 = Some(fava_nip19::decode(&nsec).expect("decode nsec"));
}

#[when("its public key is encoded as a NIP-19 npub and decoded back")]
fn when_encode_decode_npub(w: &mut W) {
    let pubkey = w
        .generated
        .as_ref()
        .expect("generate a signer first")
        .public_key();
    let npub = fava_nip19::encode(&Nip19::Npub(pubkey)).expect("encode npub");
    w.decoded_nip19 = Some(fava_nip19::decode(&npub).expect("decode npub"));
}

#[when("a local signer is constructed from that decoded NIP-19 value")]
fn when_construct_from_nip19(w: &mut W) {
    let entity = w
        .decoded_nip19
        .clone()
        .expect("decode a NIP-19 value first");
    w.constructed = Some(LocalSigner::try_from(entity));
}

#[when(expr = "{word} signs a draft of kind {int} with content {string}")]
async fn when_sign_draft(w: &mut W, name: String, kind: u16, content: String) {
    let signer = named_signer(w, &name).clone();
    let draft = EventBuilder::new().kind(kind).set_content(content);
    w.signed_result = Some(signer.sign(draft).await);
}

#[when(expr = "{word} signs that existing event directly")]
async fn when_sign_existing_event(w: &mut W, name: String) {
    let signer = named_signer(w, &name).clone();
    let existing = w
        .original_event
        .as_ref()
        .expect("define an original event first");
    w.signed_result = Some(signer.sign(existing).await);
}

#[when(expr = "{word} produces a signature for that finalized event")]
async fn when_produce_signature(w: &mut W, name: String) {
    let signer = named_signer(w, &name).clone();
    let event = w
        .finalized_event
        .as_ref()
        .expect("define a finalized event first");
    w.signature_result = Some(signer.signature(event).await);
}

#[when(expr = "{word} encrypts {string} for {word} with NIP-44")]
async fn when_encrypt_nip44(w: &mut W, sender: String, plaintext: String, recipient: String) {
    let peer = named_signer(w, &recipient).public_key();
    let ciphertext = named_signer(w, &sender)
        .nip44()
        .expect("LocalSigner exposes NIP-44")
        .encrypt(peer, &plaintext)
        .await
        .expect("NIP-44 encryption succeeds");
    w.ciphertext = Some(ciphertext);
}

#[when(expr = "{word} encrypts {string} for {word} with NIP-04")]
async fn when_encrypt_nip04(w: &mut W, sender: String, plaintext: String, recipient: String) {
    let peer = named_signer(w, &recipient).public_key();
    let ciphertext = named_signer(w, &sender)
        .nip04()
        .expect("LocalSigner exposes NIP-04")
        .encrypt(peer, &plaintext)
        .await
        .expect("NIP-04 encryption succeeds");
    w.ciphertext = Some(ciphertext);
}

#[then("constructing the signer succeeds")]
fn then_construct_succeeds(w: &mut W) {
    let result = w.constructed.as_ref().expect("construct a signer first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("constructing the signer fails")]
fn then_construct_fails(w: &mut W) {
    let result = w.constructed.as_ref().expect("construct a signer first");
    assert!(result.is_err(), "expected Err, got {result:?}");
}

#[then("the imported signer derives the same public key as the generated signer")]
fn then_same_public_key(w: &mut W) {
    let generated = w.generated.as_ref().expect("generate a signer first");
    assert_eq!(imported_signer(w).public_key(), generated.public_key());
}

#[then("the imported signer exports the same private key bytes")]
fn then_same_private_key_bytes(w: &mut W) {
    let expected = w.raw_bytes.expect("export private key bytes first");
    assert_eq!(imported_signer(w).private_key_bytes(), expected);
}

#[then(expr = "the imported signer's public key hex is {string}")]
fn then_public_key_hex(w: &mut W, expected: String) {
    assert_eq!(imported_signer(w).public_key().to_hex(), expected);
}

#[then(expr = "the imported signer exports private key hex {string}")]
fn then_private_key_hex(w: &mut W, expected: String) {
    assert_eq!(
        bytes32_to_hex(imported_signer(w).private_key_bytes()),
        expected
    );
}

#[then("signing succeeds")]
fn then_signing_succeeds(w: &mut W) {
    let result = w.signed_result.as_ref().expect("sign first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then(expr = "the signed event has author {word}")]
fn then_signed_author(w: &mut W, name: String) {
    assert_eq!(signed_event(w).pubkey, named_signer(w, &name).public_key());
}

#[then(expr = "the signed event has kind {int} and content {string}")]
fn then_signed_kind_and_content(w: &mut W, kind: u16, content: String) {
    let event = signed_event(w);
    assert_eq!(event.kind, kind);
    assert_eq!(event.content, content);
}

#[then("the signed event has a different id and creation time from the original event")]
fn then_signed_fresh_metadata(w: &mut W) {
    let original = w
        .original_event
        .as_ref()
        .expect("define an original event first");
    let signed = signed_event(w);
    assert_ne!(signed.id, original.id);
    assert_ne!(signed.created_at, original.created_at);
}

#[then("the signed event verifies as a valid BIP-340 Nostr event")]
fn then_signed_verifies(w: &mut W) {
    assert_eq!(signed_event(w).verify(), Ok(()));
}

#[then("producing the signature succeeds")]
fn then_signature_succeeds(w: &mut W) {
    let result = w
        .signature_result
        .as_ref()
        .expect("produce a signature first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("attaching that signature to the finalized event verifies as a valid BIP-340 Nostr event")]
fn then_attached_signature_verifies(w: &mut W) {
    let sig = *w
        .signature_result
        .as_ref()
        .expect("produce a signature first")
        .as_ref()
        .expect("signature should have succeeded");
    let mut event = w
        .finalized_event
        .clone()
        .expect("define a finalized event first");
    event.sig = Some(sig);
    assert_eq!(event.verify(), Ok(()));
}

#[then("producing the signature fails with a pubkey mismatch error")]
fn then_signature_pubkey_mismatch(w: &mut W) {
    let error = w
        .signature_result
        .as_ref()
        .expect("produce a signature first")
        .as_ref()
        .expect_err("expected pubkey mismatch error");
    assert!(
        error.to_string().contains("pubkey mismatch"),
        "unexpected error: {error}"
    );
}

#[then(expr = "{word} exposes NIP-04 encryption support")]
fn then_exposes_nip04(w: &mut W, name: String) {
    assert!(named_signer(w, &name).nip04().is_some());
}

#[then(expr = "{word} exposes NIP-44 encryption support")]
fn then_exposes_nip44(w: &mut W, name: String) {
    assert!(named_signer(w, &name).nip44().is_some());
}

#[then(expr = "the ciphertext contains {string}")]
fn then_ciphertext_contains(w: &mut W, needle: String) {
    let ciphertext = w.ciphertext.as_deref().expect("encrypt a message first");
    assert!(ciphertext.contains(&needle), "ciphertext was {ciphertext}");
}

#[then(expr = "{word} decrypts that ciphertext from {word} with NIP-44 to {string}")]
async fn then_decrypt_nip44(w: &mut W, reader: String, sender: String, expected: String) {
    let peer = named_signer(w, &sender).public_key();
    let ciphertext = w.ciphertext.as_deref().expect("encrypt a message first");
    let plaintext = named_signer(w, &reader)
        .nip44()
        .expect("LocalSigner exposes NIP-44")
        .decrypt(peer, ciphertext)
        .await
        .expect("NIP-44 decryption succeeds");
    assert_eq!(plaintext, expected);
}

#[then(expr = "{word} decrypting that ciphertext as self with NIP-44 fails")]
async fn then_decrypt_nip44_self_fails(w: &mut W, reader: String) {
    let signer = named_signer(w, &reader);
    let ciphertext = w.ciphertext.as_deref().expect("encrypt a message first");
    let result = signer
        .nip44()
        .expect("LocalSigner exposes NIP-44")
        .decrypt(signer.public_key(), ciphertext)
        .await;
    assert!(result.is_err(), "expected Err, got {result:?}");
}

#[then(expr = "{word} decrypts that ciphertext from {word} with NIP-04 to {string}")]
async fn then_decrypt_nip04(w: &mut W, reader: String, sender: String, expected: String) {
    let peer = named_signer(w, &sender).public_key();
    let ciphertext = w.ciphertext.as_deref().expect("encrypt a message first");
    let plaintext = named_signer(w, &reader)
        .nip04()
        .expect("LocalSigner exposes NIP-04")
        .decrypt(peer, ciphertext)
        .await
        .expect("NIP-04 decryption succeeds");
    assert_eq!(plaintext, expected);
}

#[then(expr = "{word} auto-decrypts that ciphertext from {word} to {string}")]
async fn then_auto_decrypt(w: &mut W, reader: String, sender: String, expected: String) {
    let peer = named_signer(w, &sender).public_key();
    let ciphertext = w.ciphertext.as_deref().expect("encrypt a message first");
    let plaintext = named_signer(w, &reader)
        .decrypt(peer, ciphertext)
        .await
        .expect("Signer::decrypt auto-detection succeeds");
    assert_eq!(plaintext, expected);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
