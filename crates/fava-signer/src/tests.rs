use std::sync::atomic::{AtomicUsize, Ordering};

use fava_event_builder::{BuildError, Draft};
use fava_primitives::{Kind, Tag, Timestamp};

use super::*;

const FIXED: [u8; 64] = [9; 64];

/// Answers every request with a fixed signature, or refuses, and counts the requests.
struct Stub {
    key: PublicKey,
    refuse: bool,
    calls: AtomicUsize,
}

impl Stub {
    fn new(key: u8) -> Self {
        Self {
            key: PublicKey::from_byte_array([key; 32]),
            refuse: false,
            calls: AtomicUsize::new(0),
        }
    }
}

impl Signer for Stub {
    fn public_key(&self) -> PublicKey {
        self.key
    }

    fn signature(&self, _: &Event) -> SignerFuture<Signature> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let result = if self.refuse {
            Err(SignerError::new("declined"))
        } else {
            Ok(Signature::from_byte_array(FIXED))
        };
        Box::pin(std::future::ready(result))
    }
}

/// Drives a future that is ready at once; no runtime is involved.
fn ready<T>(future: impl Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the stub answers on the first poll"),
    }
}

#[test]
fn a_builders_explicit_fields_are_kept_and_the_signer_authors_and_signs() {
    let signer = Stub::new(1);
    let draft = EventBuilder::new()
        .kind(1)
        .set_content("hello")
        .created_at(Timestamp::from_secs(5));
    let finalized = draft.finalize(signer.public_key()).unwrap();

    let event = ready(signer.sign(draft)).unwrap();

    assert_eq!(event.pubkey, signer.public_key());
    assert_eq!(event.created_at, Timestamp::from_secs(5));
    assert_eq!(event.id, finalized.id);
    assert_eq!(event.sig, Some(Signature::from_byte_array(FIXED)));
    assert_eq!(signer.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn an_event_becomes_a_fresh_draft_by_reference_or_owned() {
    let signer = Stub::new(1);
    let original = EventBuilder::new()
        .kind(7)
        .set_content("+")
        .tag(Tag::custom("t", ["nostr"]))
        .created_at(Timestamp::from_secs(1))
        .finalize(PublicKey::from_byte_array([2; 32]))
        .unwrap();

    let by_reference = ready(signer.sign(&original)).unwrap();
    let owned = ready(signer.sign(original.clone())).unwrap();

    for derived in [by_reference, owned] {
        assert_eq!(derived.pubkey, signer.public_key());
        assert_eq!(derived.kind, Kind::from(7));
        assert_eq!(derived.content, "+");
        assert_eq!(derived.tags, original.tags);
        assert_ne!(derived.created_at, original.created_at);
        assert_ne!(derived.id, original.id);
        assert_eq!(derived.sig, Some(Signature::from_byte_array(FIXED)));
    }
}

#[test]
fn a_draft_without_a_kind_is_a_build_error_and_asks_no_signature() {
    let signer = Stub::new(1);

    assert_eq!(
        ready(signer.sign(EventBuilder::new())),
        Err(SignError::Build(BuildError::MissingKind))
    );
    assert_eq!(signer.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_refusal_is_the_signers() {
    let signer = Stub {
        refuse: true,
        ..Stub::new(1)
    };

    assert_eq!(
        ready(signer.sign(EventBuilder::new().kind(1))),
        Err(SignError::Signer(SignerError::new("declined")))
    );
}

#[test]
fn an_arc_of_a_dyn_signer_forwards_to_the_signer() {
    let stub = Arc::new(Stub::new(3));
    let signer: Arc<dyn Signer> = stub.clone();

    let event = ready(signer.sign(EventBuilder::new().kind(1))).unwrap();

    assert_eq!(signer.public_key(), stub.public_key());
    assert_eq!(event.pubkey, stub.public_key());
    assert_eq!(event.sig, Some(Signature::from_byte_array(FIXED)));
    assert_eq!(stub.calls.load(Ordering::SeqCst), 1);
}

/// Reverses the text, so a test can tell which part answered.
struct Reverse;

impl Encryption for Reverse {
    fn encrypt(&self, _: PublicKey, plaintext: &str) -> SignerFuture<String> {
        Box::pin(std::future::ready(Ok(plaintext.chars().rev().collect())))
    }

    fn decrypt(&self, _: PublicKey, _: &str) -> SignerFuture<String> {
        Box::pin(std::future::ready(Err(SignerError::new("declined"))))
    }
}

/// A signer with NIP-44 only.
struct WithNip44(Stub);

impl Signer for WithNip44 {
    fn public_key(&self) -> PublicKey {
        self.0.public_key()
    }

    fn signature(&self, event: &Event) -> SignerFuture<Signature> {
        self.0.signature(event)
    }

    fn nip44(&self) -> Option<&dyn Encryption> {
        Some(&Reverse)
    }
}

#[test]
fn a_signer_has_no_encryption_unless_it_provides_it() {
    let plain: Arc<dyn Signer> = Arc::new(Stub::new(1));

    assert!(plain.nip04().is_none());
    assert!(plain.nip44().is_none());
}

#[test]
fn an_arc_forwards_the_encryption_parts() {
    let signer: Arc<dyn Signer> = Arc::new(WithNip44(Stub::new(1)));
    let peer = PublicKey::from_byte_array([2; 32]);

    assert!(signer.nip04().is_none());
    let nip44 = signer.nip44().unwrap();
    assert_eq!(ready(nip44.encrypt(peer, "abc")).unwrap(), "cba");
    assert_eq!(
        ready(nip44.decrypt(peer, "x")),
        Err(SignerError::new("declined"))
    );
}
