use fava_primitives::{EventId, KIND_TEXT_NOTE, PublicKey, Signature, Tag, Timestamp, VerifyError};
use serde_json::json;

use crate::{BuildError, Draft, Encrypted, Encryptor, EventBuilder};

fn author() -> PublicKey {
    PublicKey::from_hex("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798").unwrap()
}

fn other() -> PublicKey {
    PublicKey::from_byte_array([2; 32])
}

#[test]
fn json_input_is_an_object() {
    assert!(EventBuilder::try_from(json!([1, "hello", [], 10000])).is_err());
    assert!(EventBuilder::try_from(json!("{\"kind\":1}")).is_err());
}

#[test]
fn json_id_that_is_not_an_event_id_is_an_error() {
    assert!(EventBuilder::try_from(json!({ "id": "invalid-id", "kind": 1 })).is_err());
}

#[test]
fn preset_id_is_kept_and_fails_verification() {
    let wrong = "0000000000000000000000000000000000000000000000000000000000000000";
    let event = EventBuilder::try_from(json!({ "id": wrong, "kind": 1 }))
        .unwrap()
        .finalize(author())
        .unwrap();
    assert_eq!(event.id, EventId::from_hex(wrong).unwrap());
    assert_eq!(event.verify(), Err(VerifyError::Id));

    let event = EventBuilder::new()
        .kind(1)
        .id(EventId::from_hex(wrong).unwrap())
        .finalize(author())
        .unwrap();
    assert_eq!(event.verify(), Err(VerifyError::Id));
}

#[test]
fn preset_signature_is_kept_and_the_id_is_still_computed() {
    let sig = Signature::from_byte_array([7; 64]);
    let event = EventBuilder::new()
        .kind(1)
        .sig(sig)
        .finalize(author())
        .unwrap();
    assert_eq!(event.sig, Some(sig));
    assert_eq!(event.id, event.compute_id());
    assert_eq!(event.verify(), Err(VerifyError::Signature));
}

#[test]
fn preset_author_wins_over_the_finalize_argument() {
    let event = EventBuilder::new()
        .kind(1)
        .pubkey(other())
        .finalize(author())
        .unwrap();
    assert_eq!(event.pubkey, other());
    assert_eq!(event.id, event.compute_id());
}

#[test]
fn an_event_json_round_trips_to_the_same_event() {
    let event = EventBuilder::new()
        .kind(1)
        .set_content("hello")
        .sig(Signature::from_byte_array([7; 64]))
        .finalize(author())
        .unwrap();
    let draft = EventBuilder::try_from(serde_json::to_value(&event).unwrap()).unwrap();
    assert_eq!(draft.finalize(other()).unwrap(), event);
}

#[test]
fn a_draft_from_an_event_keeps_kind_tags_and_content_only() {
    let original = EventBuilder::new()
        .kind(30023)
        .set_content("article")
        .tag(Tag::identifier("intro"))
        .created_at(Timestamp::from_secs(10000))
        .sig(Signature::from_byte_array([7; 64]))
        .finalize(other())
        .unwrap();

    let copy = EventBuilder::from(&original)
        .tag(Tag::hashtag("new-tag"))
        .finalize(author())
        .unwrap();

    assert_eq!(copy.kind, original.kind);
    assert_eq!(copy.content, original.content);
    assert_eq!(
        copy.tags.iter().cloned().collect::<Vec<_>>(),
        vec![Tag::identifier("intro"), Tag::hashtag("new-tag")]
    );
    assert_eq!(copy.pubkey, author());
    assert_ne!(copy.created_at, original.created_at);
    assert_eq!(copy.id, copy.compute_id());
    assert_eq!(copy.sig, None);
}

#[test]
fn json_draft_reports_missing_kind_then_finalizes_after_editing() {
    let builder = EventBuilder::try_from(json!({
        "content": "hello world",
        "created_at": 10000,
        "tags": [["hello"]]
    }))
    .unwrap();

    let error = builder.finalize(author()).unwrap_err();
    assert_eq!(error, BuildError::MissingKind);
    assert!(error.to_string().contains("kind"));

    let event = builder.kind(1).finalize(author()).unwrap();
    assert_eq!(event.kind, KIND_TEXT_NOTE);
    assert_eq!(event.content, "hello world");
    assert_eq!(event.created_at, Timestamp::from_secs(10000));
    assert_eq!(event.tags[0], Tag::custom("hello", [] as [&str; 0]));
    assert_eq!(event.pubkey, author());
    assert_eq!(event.id, event.compute_id());
    assert_eq!(event.sig, None);
}

#[test]
fn dsl_finalization_uses_the_current_time_when_none_was_supplied() {
    let before = Timestamp::now();
    let event = EventBuilder::new().kind(1000).finalize(author()).unwrap();
    let after = Timestamp::now();

    assert!(event.created_at >= before && event.created_at <= after);
    assert_eq!(event.pubkey, author());
    assert_eq!(event.id, event.compute_id());
    assert_eq!(event.sig, None);
}

#[test]
fn dsl_finalization_preserves_explicit_time_and_ordered_tags() {
    let event = EventBuilder::new()
        .kind(1000)
        .set_content("hello world")
        .tag(Tag::custom("hello", [] as [&str; 0]))
        .add_tags([Tag::hashtag("nostr"), Tag::identifier("first")])
        .created_at(Timestamp::from_secs(10000))
        .finalize(author())
        .unwrap();

    assert_eq!(event.created_at, Timestamp::from_secs(10000));
    assert_eq!(
        event.tags.iter().map(Tag::kind).collect::<Vec<_>>(),
        vec!["hello", "t", "d"]
    );
    assert_eq!(event.id, event.compute_id());
}

#[test]
fn an_empty_draft_serializes_every_event_field_with_nulls() {
    assert_eq!(
        serde_json::to_string(&EventBuilder::new()).unwrap(),
        r#"{"id":null,"pubkey":null,"created_at":null,"kind":null,"tags":[],"content":"","sig":null}"#
    );
}

#[test]
fn a_populated_draft_serializes_and_reloads_to_the_same_event() {
    let builder = EventBuilder::new()
        .kind(1)
        .set_content("hello world")
        .tag(Tag::hashtag("nostr"))
        .created_at(Timestamp::from_secs(10000));
    let value = serde_json::to_value(&builder).unwrap();
    assert_eq!(
        value,
        json!({
            "id": null,
            "pubkey": null,
            "created_at": 10000,
            "kind": 1,
            "tags": [["t", "nostr"]],
            "content": "hello world",
            "sig": null
        })
    );
    assert_eq!(
        EventBuilder::try_from(value).unwrap().finalize(author()),
        builder.finalize(author())
    );
}

#[test]
fn readers_show_the_draft_and_retain_tags_removes_rejected_rows() {
    let draft = EventBuilder::new()
        .kind(1)
        .set_content("hello")
        .add_tags([Tag::hashtag("a"), Tag::hashtag("b"), Tag::identifier("c")])
        .retain_tags(|tag| tag.content() != Some("a"));
    assert_eq!(draft.content(), "hello");
    assert_eq!(
        draft.tags(),
        [Tag::hashtag("b"), Tag::identifier("c")].as_slice()
    );
}

/// Encrypts by reversing the text, from `key`, and records the peer it was asked for.
struct Reverse {
    key: PublicKey,
    asked: std::sync::Mutex<Vec<Option<PublicKey>>>,
}

impl Reverse {
    fn new(key: PublicKey) -> Self {
        Self {
            key,
            asked: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl Encryptor for Reverse {
    type Error = &'static str;

    async fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> Result<(PublicKey, String), &'static str> {
        self.asked.lock().unwrap().push(peer);
        Ok((self.key, plaintext.chars().rev().collect()))
    }
}

/// Drives a future that is ready at once; no runtime is involved.
fn ready<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the encryptor answers on the first poll"),
    }
}

#[test]
fn pending_content_refuses_to_finalize_until_encrypted() {
    let draft = EventBuilder::new()
        .kind(30078)
        .set_content(Encrypted::to_self("secret"));
    assert_eq!(draft.finalize(author()), Err(BuildError::Unencrypted));
    assert_eq!(draft.content(), "");

    let encryptor = Reverse::new(author());
    let event = ready(draft.encrypt(&encryptor))
        .unwrap()
        .finalize(other())
        .unwrap();

    assert_eq!(event.content, "terces");
    assert_eq!(event.pubkey, author());
    assert_eq!(*encryptor.asked.lock().unwrap(), [None]);
}

#[test]
fn encrypting_to_a_peer_asks_for_that_peer_and_replaces_a_preset_author() {
    let encryptor = Reverse::new(author());
    let draft = EventBuilder::new()
        .kind(4)
        .pubkey(other())
        .set_content(Encrypted::to(other(), "hi"));
    let event = ready(draft.encrypt(&encryptor))
        .unwrap()
        .finalize(other())
        .unwrap();

    assert_eq!(event.pubkey, author());
    assert_eq!(*encryptor.asked.lock().unwrap(), [Some(other())]);
}

#[test]
fn a_draft_with_nothing_to_encrypt_is_returned_as_it_is() {
    let encryptor = Reverse::new(author());
    let draft = EventBuilder::new().kind(1).set_content("plain");
    let event = ready(draft.encrypt(&encryptor))
        .unwrap()
        .finalize(other())
        .unwrap();

    assert_eq!(event.content, "plain");
    assert_eq!(event.pubkey, other());
    assert!(encryptor.asked.lock().unwrap().is_empty());
}

#[test]
fn text_set_after_a_pending_value_replaces_it() {
    let draft = EventBuilder::new()
        .kind(1)
        .set_content(Encrypted::to_self("secret"))
        .set_content("plain");
    assert_eq!(draft.finalize(author()).unwrap().content, "plain");
}
