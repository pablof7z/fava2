use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::{BuildError, Draft, Encrypted, EventBuilder};
use fava_primitives::{Event, PublicKey, Signature, Tag, Timestamp};
use fava_signer::{
    Encryption, EncryptionError, SignError, Signer, SignerError, SignerFuture, peer,
};

const FIXED_SIG_BYTES: [u8; 64] = [9; 64];

fn fixed_signature() -> Signature {
    Signature::from_byte_array(FIXED_SIG_BYTES)
}

fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

fn key_name(public_key: PublicKey) -> &'static str {
    match public_key.as_bytes()[0] {
        1 => "alice",
        2 => "bob",
        3 => "carol",
        other => panic!("unknown key byte {other}"),
    }
}

/// Deterministic stub encryption part that logs scheme, operation, and peer.
struct StubEncryption {
    scheme: &'static str,
    refuse: Option<String>,
    log: Arc<Mutex<Vec<String>>>,
}

impl Encryption for StubEncryption {
    fn encrypt(&self, peer_key: PublicKey, plaintext: &str) -> SignerFuture<String> {
        let peer_label = key_name(peer_key);
        self.log
            .lock()
            .unwrap()
            .push(format!("{} encrypt for peer {peer_label}", self.scheme));
        let result = match &self.refuse {
            Some(message) => Err(SignerError::new(message.clone())),
            None if self.scheme == "NIP-04" => {
                Ok(format!("nip04:{peer_label}:{plaintext}?iv=stub"))
            }
            None => Ok(format!("nip44:{peer_label}:{plaintext}")),
        };
        Box::pin(std::future::ready(result))
    }

    fn decrypt(&self, peer_key: PublicKey, ciphertext: &str) -> SignerFuture<String> {
        let peer_label = key_name(peer_key);
        self.log
            .lock()
            .unwrap()
            .push(format!("{} decrypt for peer {peer_label}", self.scheme));
        let result = match &self.refuse {
            Some(message) => Err(SignerError::new(message.clone())),
            None if self.scheme == "NIP-04" => {
                let body = ciphertext
                    .split_once("?iv=")
                    .map_or(ciphertext, |(left, _)| left);
                Ok(body.to_owned())
            }
            None => Ok(ciphertext.to_owned()),
        };
        Box::pin(std::future::ready(result))
    }
}

/// Configurable stub signer for BDD scenarios.
struct StubSigner {
    public_key: PublicKey,
    refuse_sign: Option<String>,
    sign_calls: Arc<AtomicUsize>,
    nip04: Option<StubEncryption>,
    nip44: Option<StubEncryption>,
}

impl StubSigner {
    fn new(
        name: &str,
        sign_calls: Arc<AtomicUsize>,
        crypto_log: Arc<Mutex<Vec<String>>>,
        has_nip04: bool,
        has_nip44: bool,
        refuse_sign: Option<String>,
        refuse_crypto: Option<String>,
    ) -> Self {
        let nip04 = has_nip04.then(|| StubEncryption {
            scheme: "NIP-04",
            refuse: refuse_crypto.clone(),
            log: Arc::clone(&crypto_log),
        });
        let nip44 = has_nip44.then(|| StubEncryption {
            scheme: "NIP-44",
            refuse: refuse_crypto,
            log: crypto_log,
        });
        Self {
            public_key: key(name),
            refuse_sign,
            sign_calls,
            nip04,
            nip44,
        }
    }
}

impl Signer for StubSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn signature(&self, _event: &Event) -> SignerFuture<Signature> {
        self.sign_calls.fetch_add(1, Ordering::SeqCst);
        let result = match &self.refuse_sign {
            Some(message) => Err(SignerError::new(message.clone())),
            None => Ok(fixed_signature()),
        };
        Box::pin(std::future::ready(result))
    }

    fn nip04(&self) -> Option<&dyn Encryption> {
        self.nip04.as_ref().map(|part| part as &dyn Encryption)
    }

    fn nip44(&self) -> Option<&dyn Encryption> {
        self.nip44.as_ref().map(|part| part as &dyn Encryption)
    }
}

#[derive(Default, World)]
struct W {
    signer: Option<Arc<dyn Signer>>,
    sign_calls: Arc<AtomicUsize>,
    crypto_log: Arc<Mutex<Vec<String>>>,
    existing: Option<Event>,
    signed: Option<Result<Event, SignError>>,
    direct_sig: Option<Result<Signature, SignerError>>,
    decrypted: Option<Result<String, EncryptionError>>,
    extracted_peer: Option<PublicKey>,
    encrypted_draft: Option<Result<EventBuilder, EncryptionError>>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("has_signer", &self.signer.is_some())
            .field("sign_calls", &self.sign_calls.load(Ordering::SeqCst))
            .field("crypto_log", &self.crypto_log.lock().unwrap())
            .field("existing", &self.existing)
            .field("signed", &self.signed)
            .field("direct_sig", &self.direct_sig)
            .field("decrypted", &self.decrypted)
            .field("extracted_peer", &self.extracted_peer)
            .finish()
    }
}

impl W {
    fn set_signer(
        &mut self,
        name: &str,
        has_nip04: bool,
        has_nip44: bool,
        refuse_sign: Option<String>,
        refuse_crypto: Option<String>,
    ) {
        self.sign_calls = Arc::new(AtomicUsize::new(0));
        self.crypto_log = Arc::new(Mutex::new(Vec::new()));
        self.signer = Some(Arc::new(StubSigner::new(
            name,
            Arc::clone(&self.sign_calls),
            Arc::clone(&self.crypto_log),
            has_nip04,
            has_nip44,
            refuse_sign,
            refuse_crypto,
        )));
    }

    fn signer(&self) -> &Arc<dyn Signer> {
        self.signer.as_ref().expect("configure a signer first")
    }

    fn signed_event(&self) -> &Event {
        self.signed
            .as_ref()
            .expect("sign something first")
            .as_ref()
            .expect("signing should have succeeded")
    }
}

#[given(expr = "a signer for {word} returning a fixed signature")]
fn signer_fixed(w: &mut W, name: String) {
    w.set_signer(&name, false, false, None, None);
}

#[given(expr = "a refusing signer for {word} with message {string}")]
fn signer_refusing(w: &mut W, name: String, message: String) {
    w.set_signer(&name, false, false, Some(message), None);
}

#[given(expr = "a signer for {word} with no encryption")]
fn signer_no_encryption(w: &mut W, name: String) {
    w.set_signer(&name, false, false, None, None);
}

#[given(expr = "a signer for {word} with only NIP-44 encryption")]
fn signer_only_nip44(w: &mut W, name: String) {
    w.set_signer(&name, false, true, None, None);
}

#[given(expr = "a signer for {word} with only NIP-04 encryption")]
fn signer_only_nip04(w: &mut W, name: String) {
    w.set_signer(&name, true, false, None, None);
}

#[given(expr = "a signer for {word} with both NIP-04 and NIP-44 encryption")]
fn signer_both_encryption(w: &mut W, name: String) {
    w.set_signer(&name, true, true, None, None);
}

#[given(expr = "a signer for {word} whose encryption refuses with {string}")]
fn signer_refusing_crypto(w: &mut W, name: String, message: String) {
    w.set_signer(&name, true, true, None, Some(message));
}

#[given(
    expr = "an existing event of kind {int} by {word} at creation time {int} with content {string} and tag {string} = {string}"
)]
fn existing_event_with_tag(
    w: &mut W,
    kind: u16,
    author: String,
    seconds: u64,
    content: String,
    tag_name: String,
    tag_value: String,
) {
    let event = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .tag(Tag::custom(tag_name, [tag_value]))
        .created_at(Timestamp::from_secs(seconds))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(
    expr = "an existing event of kind {int} by {word} at creation time {int} with content {string}"
)]
fn existing_event_plain(w: &mut W, kind: u16, author: String, seconds: u64, content: String) {
    let event = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .created_at(Timestamp::from_secs(seconds))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(expr = "an existing event of kind {int} by {word} with p tag for {word}")]
fn existing_event_with_p(w: &mut W, kind: u16, author: String, target: String) {
    let event = EventBuilder::new()
        .kind(kind)
        .tag(Tag::public_key(key(&target)))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(expr = "an existing event of kind {int} by {word} with no tags")]
fn existing_event_no_tags(w: &mut W, kind: u16, author: String) {
    let event = EventBuilder::new()
        .kind(kind)
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(
    expr = "an existing event of kind {int} by {word} with d tag {string} and p tag for {word}"
)]
fn existing_event_with_d_and_p(
    w: &mut W,
    kind: u16,
    author: String,
    d_tag: String,
    target: String,
) {
    let event = EventBuilder::new()
        .kind(kind)
        .tag(Tag::custom("d", [d_tag]))
        .tag(Tag::public_key(key(&target)))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(
    expr = "an existing event of kind {int} by {word} with content {string} and p tag for {word}"
)]
fn existing_event_with_content_and_p(
    w: &mut W,
    kind: u16,
    author: String,
    content: String,
    target: String,
) {
    let event = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .tag(Tag::public_key(key(&target)))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[when(expr = "{word} signs a draft of kind {int} with content {string} and creation time {int}")]
async fn sign_draft_with_time(w: &mut W, actor: String, kind: u16, content: String, seconds: u64) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let draft = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .created_at(Timestamp::from_secs(seconds));
    w.signed = Some(w.signer().sign(draft).await);
}

#[when(expr = "{word} signs a draft of kind {int} with content {string}")]
async fn sign_draft(w: &mut W, actor: String, kind: u16, content: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let draft = EventBuilder::new().kind(kind).set_content(content);
    w.signed = Some(w.signer().sign(draft).await);
}

#[when(expr = "{word} signs that existing event")]
async fn sign_existing_event(w: &mut W, actor: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let existing = w.existing.as_ref().expect("define an existing event first");
    w.signed = Some(w.signer().sign(existing).await);
}

#[when(expr = "{word} requests a direct signature on that existing event through Arc<dyn Signer>")]
async fn request_direct_signature(w: &mut W, actor: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let existing = w.existing.as_ref().expect("define an existing event first");
    w.direct_sig = Some(w.signer().signature(existing).await);
}

#[when(expr = "{word} signs an empty draft with no kind")]
async fn sign_empty_draft(w: &mut W, actor: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    w.signed = Some(w.signer().sign(EventBuilder::new()).await);
}

#[when(expr = "{word} decrypts ciphertext {string} from {word}")]
async fn decrypt_ciphertext(w: &mut W, actor: String, ciphertext: String, sender: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    w.decrypted = Some(w.signer().decrypt(key(&sender), &ciphertext).await);
}

#[when(expr = "the encryption peer is extracted for reader {word}")]
fn extract_peer(w: &mut W, reader: String) {
    let existing = w.existing.as_ref().expect("define an existing event first");
    w.extracted_peer = Some(peer(existing, key(&reader)));
}

#[when(
    expr = "{word} encrypts a draft of kind {int} with pending content {string} for peer {word}"
)]
async fn encrypt_draft_for_peer(
    w: &mut W,
    actor: String,
    kind: u16,
    plaintext: String,
    target: String,
) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let draft = EventBuilder::new()
        .kind(kind)
        .set_content(Encrypted::to(key(&target), plaintext));
    w.encrypted_draft = Some(draft.encrypt(w.signer()).await);
}

#[when(expr = "{word} encrypts a draft of kind {int} with pending self-encrypted content {string}")]
async fn encrypt_draft_for_self(w: &mut W, actor: String, kind: u16, plaintext: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let draft = EventBuilder::new()
        .kind(kind)
        .set_content(Encrypted::to_self(plaintext));
    w.encrypted_draft = Some(draft.encrypt(w.signer()).await);
}

#[when(
    expr = "{word} extracts the peer, decrypts that event, and re-encrypts a kind {int} draft to self"
)]
async fn upgrade_nip04_to_nip44(w: &mut W, actor: String, kind: u16) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let existing = w.existing.as_ref().expect("define an existing event first");
    let event_peer = peer(existing, w.signer().public_key());
    let plaintext = w
        .signer()
        .decrypt(event_peer, &existing.content)
        .await
        .expect("NIP-04 decryption succeeds");
    let draft = EventBuilder::new()
        .kind(kind)
        .set_content(Encrypted::to_self(plaintext));
    w.encrypted_draft = Some(draft.encrypt(w.signer()).await);
}

#[then("signing succeeds")]
fn signing_succeeds(w: &mut W) {
    let result = w.signed.as_ref().expect("sign something first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then(expr = "the signed event has author {word}")]
fn signed_author(w: &mut W, author: String) {
    assert_eq!(w.signed_event().pubkey, key(&author));
}

#[then(expr = "the signed event has kind {int}")]
fn signed_kind(w: &mut W, kind: u16) {
    assert_eq!(w.signed_event().kind, kind);
}

#[then(expr = "the signed event has content {string}")]
fn signed_content(w: &mut W, content: String) {
    assert_eq!(w.signed_event().content, content);
}

#[then(expr = "the signed event has creation time {int}")]
fn signed_created_at(w: &mut W, seconds: u64) {
    assert_eq!(w.signed_event().created_at, Timestamp::from_secs(seconds));
}

#[then(expr = "the signed event has tag {string} = {string}")]
fn signed_has_tag(w: &mut W, tag_name: String, tag_value: String) {
    let expected = Tag::custom(tag_name, [tag_value]);
    assert!(
        w.signed_event().tags.contains(&expected),
        "expected tag {expected:?} in {:?}",
        w.signed_event().tags
    );
}

#[then("the signed event has a different id and creation time from the existing event")]
fn signed_fresh_metadata(w: &mut W) {
    let existing = w.existing.as_ref().expect("define an existing event first");
    let signed = w.signed_event();
    assert_ne!(signed.id, existing.id);
    assert_ne!(signed.created_at, existing.created_at);
}

#[then(regex = r"^the signed event has (\w+)'s fixed signature attached without verification$")]
fn signed_fixed_sig_unverified(w: &mut W, actor: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    let event = w.signed_event();
    assert_eq!(event.sig, Some(fixed_signature()));
    assert!(
        event.verify().is_err(),
        "stub fixed signature must be cryptographically invalid to prove Signer::sign did not verify it"
    );
}

#[then(regex = r"^the direct signature succeeds with (\w+)'s fixed signature$")]
fn direct_sig_matches(w: &mut W, actor: String) {
    assert_eq!(w.signer().public_key(), key(&actor));
    assert_eq!(w.direct_sig, Some(Ok(fixed_signature())));
}

#[then(regex = r"^the signer's signature operation was called (\d+) times?$")]
fn sign_call_count(w: &mut W, expected: usize) {
    assert_eq!(w.sign_calls.load(Ordering::SeqCst), expected);
}

#[then("signing fails with a missing-kind build error")]
fn signing_fails_missing_kind(w: &mut W) {
    assert_eq!(
        w.signed,
        Some(Err(SignError::Build(BuildError::MissingKind)))
    );
}

#[then(expr = "signing fails with signer error {string}")]
fn signing_fails_signer_error(w: &mut W, message: String) {
    assert_eq!(
        w.signed,
        Some(Err(SignError::Signer(SignerError::new(message))))
    );
}

#[then("the signer reports no NIP-04 capability")]
fn no_nip04(w: &mut W) {
    assert!(w.signer().nip04().is_none());
}

#[then("the signer reports no NIP-44 capability")]
fn no_nip44(w: &mut W) {
    assert!(w.signer().nip44().is_none());
}

#[then("the signer reports NIP-44 capability")]
fn has_nip44(w: &mut W) {
    assert!(w.signer().nip44().is_some());
}

#[then(expr = "decryption succeeds with plaintext {string}")]
fn decryption_succeeds(w: &mut W, expected: String) {
    assert_eq!(w.decrypted, Some(Ok(expected)));
}

#[then("decryption fails with no encryption")]
fn decryption_fails_no_encryption(w: &mut W) {
    assert_eq!(w.decrypted, Some(Err(EncryptionError::NoEncryption)));
}

#[then(expr = "decryption fails with signer error {string}")]
fn decryption_fails_signer_error(w: &mut W, message: String) {
    assert_eq!(
        w.decrypted,
        Some(Err(EncryptionError::Signer(SignerError::new(message))))
    );
}

#[then(expr = "the last crypto operation was {word} {word} for peer {word}")]
fn last_crypto_op(w: &mut W, scheme: String, op: String, peer_label: String) {
    let log = w.crypto_log.lock().unwrap();
    let expected = format!("{scheme} {op} for peer {peer_label}");
    assert_eq!(log.last().map(String::as_str), Some(expected.as_str()));
}

#[then("the crypto operation log was")]
fn crypto_log_was(w: &mut W, step: &Step) {
    let expected: Vec<String> = step
        .table
        .as_ref()
        .expect("step needs a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("log table has one entry per row");
            };
            cell.clone()
        })
        .collect();
    assert_eq!(*w.crypto_log.lock().unwrap(), expected);
}

#[then(expr = "the extracted peer is {word}")]
fn extracted_peer_is(w: &mut W, expected: String) {
    assert_eq!(w.extracted_peer, Some(key(&expected)));
}

#[then("draft encryption succeeds")]
fn draft_encryption_succeeds(w: &mut W) {
    let result = w.encrypted_draft.as_ref().expect("encrypt a draft first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("draft encryption fails with no encryption")]
fn draft_encryption_fails_no_encryption(w: &mut W) {
    let result = w.encrypted_draft.as_ref().expect("encrypt a draft first");
    assert_eq!(
        result.as_ref().err(),
        Some(&EncryptionError::NoEncryption),
        "expected NoEncryption, got {result:?}"
    );
}

#[then(expr = "finalizing that encrypted draft produces author {word} and content {string}")]
fn finalized_encrypted_draft(w: &mut W, author: String, content: String) {
    let draft = w
        .encrypted_draft
        .as_ref()
        .expect("encrypt a draft first")
        .as_ref()
        .expect("draft encryption should have succeeded");
    // Finalize with a different fallback key to prove Draft::encrypt already pinned the signer's author.
    let event = draft.finalize(key("carol")).unwrap();
    assert_eq!(event.pubkey, key(&author));
    assert_eq!(event.content, content);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
