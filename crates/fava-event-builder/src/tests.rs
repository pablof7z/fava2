use fava_primitives::{
    Coordinate, EventId, FilterSnapshot, KIND_COMMENT, KIND_TEXT_NOTE, PublicKey, Signature,
    SingleLetterTag, Tag, Timestamp, VerifyError, matches_filter,
};
use serde_json::json;

use crate::{
    BuildError, Encrypted, Encryptor, EventBuilder, ThreadTarget, reply_filter, thread_parent,
    thread_root,
};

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

fn carol() -> PublicKey {
    PublicKey::from_byte_array([3; 32])
}

#[test]
fn thread_root_and_parent_parse_nip10_marked_and_positional_notes() {
    let root = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("root")
        .created_at(Timestamp::from_secs(100))
        .finalize(author())
        .unwrap();
    assert_eq!(thread_root(&root), None);
    assert_eq!(thread_parent(&root), None);

    // Direct reply to root: root and parent are the same event.
    let first = EventBuilder::reply(&root)
        .set_content("first")
        .created_at(Timestamp::from_secs(101))
        .finalize(other())
        .unwrap();
    let expected_root = ThreadTarget::Event {
        id: root.id,
        kind: Some(KIND_TEXT_NOTE),
        author: Some(author()),
        hint: None,
    };
    assert_eq!(thread_root(&first), Some(expected_root.clone()));
    assert_eq!(thread_parent(&first), Some(expected_root.clone()));
    assert_eq!(expected_root.author(), Some(author()));
    assert_eq!(expected_root.event_id(), Some(root.id));
    assert_eq!(expected_root.hint(), None);
    assert_eq!(expected_root.coordinate(), None);

    // Nested reply: root is root, parent is first.
    let second = EventBuilder::reply(&first)
        .set_content("second")
        .created_at(Timestamp::from_secs(102))
        .finalize(carol())
        .unwrap();
    assert_eq!(thread_root(&second), Some(expected_root));
    assert_eq!(
        thread_parent(&second),
        Some(ThreadTarget::Event {
            id: first.id,
            kind: Some(KIND_TEXT_NOTE),
            author: Some(other()),
            hint: None,
        })
    );

    // Reply-only marked note (no root marker): both root and parent resolve to that row.
    let reply_only = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .tag(Tag::custom(
            "e",
            [
                root.id.to_hex(),
                "wss://relay.example".to_owned(),
                "reply".to_owned(),
                author().to_hex(),
            ],
        ))
        .finalize(other())
        .unwrap();
    let expected_reply_only = ThreadTarget::Event {
        id: root.id,
        kind: Some(KIND_TEXT_NOTE),
        author: Some(author()),
        hint: Some("wss://relay.example".to_owned()),
    };
    assert_eq!(thread_root(&reply_only), Some(expected_reply_only.clone()));
    assert_eq!(thread_parent(&reply_only), Some(expected_reply_only));

    // Positional scheme: 1 unmarked e tag -> both root and parent are that row; author from 4th slot.
    let pos_one = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .tag(Tag::custom(
            "e",
            [root.id.to_hex(), String::new(), author().to_hex()],
        ))
        .finalize(other())
        .unwrap();
    let expected_pos_one = ThreadTarget::Event {
        id: root.id,
        kind: Some(KIND_TEXT_NOTE),
        author: Some(author()),
        hint: None,
    };
    assert_eq!(thread_root(&pos_one), Some(expected_pos_one.clone()));
    assert_eq!(thread_parent(&pos_one), Some(expected_pos_one));

    // Positional scheme: 3 unmarked e tags with a mention and an unreadable e row skipped.
    let pos_multi = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .add_tags([
            Tag::custom("e", ["not-an-id"]),
            Tag::custom(
                "e",
                [second.id.to_hex(), String::new(), "mention".to_owned()],
            ),
            Tag::custom("e", [root.id.to_hex(), "wss://root.example".to_owned()]),
            Tag::custom("e", [second.id.to_hex()]),
            Tag::custom(
                "e",
                [
                    first.id.to_hex(),
                    "wss://parent.example".to_owned(),
                    other().to_hex(),
                ],
            ),
            Tag::custom(
                "e",
                [second.id.to_hex(), String::new(), "mention".to_owned()],
            ),
        ])
        .finalize(carol())
        .unwrap();
    assert_eq!(
        thread_root(&pos_multi),
        Some(ThreadTarget::Event {
            id: root.id,
            kind: Some(KIND_TEXT_NOTE),
            author: None,
            hint: Some("wss://root.example".to_owned()),
        })
    );
    assert_eq!(
        thread_parent(&pos_multi),
        Some(ThreadTarget::Event {
            id: first.id,
            kind: Some(KIND_TEXT_NOTE),
            author: Some(other()),
            hint: Some("wss://parent.example".to_owned()),
        })
    );

    // Only mention-marked e tags -> not a reply.
    let mention_only = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .tag(Tag::custom(
            "e",
            [root.id.to_hex(), String::new(), "mention".to_owned()],
        ))
        .finalize(other())
        .unwrap();
    assert_eq!(thread_root(&mention_only), None);
    assert_eq!(thread_parent(&mention_only), None);
}

#[test]
fn thread_root_and_parent_parse_nip22_comments_and_malformed_scopes() {
    // Comment on an addressable article.
    let article = EventBuilder::new()
        .kind(30023)
        .tag(Tag::identifier("post"))
        .created_at(Timestamp::from_secs(100))
        .finalize(author())
        .unwrap();
    let coord = Coordinate::new(30023, author()).identifier("post");
    assert_eq!(thread_root(&article), None);
    assert_eq!(thread_parent(&article), None);

    let comment = EventBuilder::reply(&article)
        .set_content("nice")
        .created_at(Timestamp::from_secs(101))
        .finalize(other())
        .unwrap();
    assert_eq!(
        thread_root(&comment),
        Some(ThreadTarget::Coordinate {
            coordinate: coord.clone(),
            id: None,
            hint: None,
        })
    );
    let comment_parent = thread_parent(&comment).unwrap();
    assert_eq!(
        comment_parent,
        ThreadTarget::Coordinate {
            coordinate: coord.clone(),
            id: Some(article.id),
            hint: None,
        }
    );
    assert_eq!(comment_parent.author(), Some(author()));
    assert_eq!(comment_parent.event_id(), Some(article.id));
    assert_eq!(comment_parent.coordinate(), Some(&coord));

    // Nested reply to that comment.
    let nested = EventBuilder::reply(&comment)
        .set_content("agreed")
        .created_at(Timestamp::from_secs(102))
        .finalize(carol())
        .unwrap();
    assert_eq!(
        thread_root(&nested),
        Some(ThreadTarget::Coordinate {
            coordinate: coord.clone(),
            id: None,
            hint: None,
        })
    );
    assert_eq!(
        thread_parent(&nested),
        Some(ThreadTarget::Event {
            id: comment.id,
            kind: Some(KIND_COMMENT),
            author: Some(other()),
            hint: None,
        })
    );

    // Comment on a regular event (kind 1063).
    let file = EventBuilder::new()
        .kind(1063)
        .created_at(Timestamp::from_secs(100))
        .finalize(author())
        .unwrap();
    let file_comment = EventBuilder::reply(&file).finalize(other()).unwrap();
    let expected_file = ThreadTarget::Event {
        id: file.id,
        kind: Some(1063),
        author: Some(author()),
        hint: None,
    };
    assert_eq!(thread_root(&file_comment), Some(expected_file.clone()));
    assert_eq!(thread_parent(&file_comment), Some(expected_file));

    // Comment on an external identifier with malformed conflicting E and second K dropped.
    let external = EventBuilder::new()
        .kind(KIND_COMMENT)
        .add_tags([
            Tag::custom("I", ["https://example.com/post", "https://hint.example"]),
            Tag::custom("E", [file.id.to_hex(), String::new(), author().to_hex()]),
            Tag::custom("K", ["web"]),
            Tag::custom("K", ["1063"]),
            Tag::custom("i", ["https://example.com/post"]),
            Tag::custom("k", ["web"]),
        ])
        .finalize(other())
        .unwrap();
    let ext_root = thread_root(&external).unwrap();
    assert_eq!(
        ext_root,
        ThreadTarget::External {
            id: "https://example.com/post".to_owned(),
            kind: Some("web".to_owned()),
            hint: Some("https://hint.example".to_owned()),
        }
    );
    assert_eq!(ext_root.author(), None);
    assert_eq!(ext_root.hint(), Some("https://hint.example"));
    assert_eq!(ext_root.event_id(), None);
    assert_eq!(
        thread_parent(&external),
        Some(ThreadTarget::External {
            id: "https://example.com/post".to_owned(),
            kind: Some("web".to_owned()),
            hint: None,
        })
    );

    // Paired E before A still yields Coordinate with both id and coordinate, and falls back to E's hint.
    let paired = EventBuilder::new()
        .kind(KIND_COMMENT)
        .add_tags([
            Tag::custom(
                "E",
                [
                    article.id.to_hex(),
                    "wss://e.example".to_owned(),
                    author().to_hex(),
                ],
            ),
            Tag::custom("A", [coord.to_string()]),
            Tag::custom("E", [file.id.to_hex()]),
        ])
        .finalize(other())
        .unwrap();
    assert_eq!(
        thread_root(&paired),
        Some(ThreadTarget::Coordinate {
            coordinate: coord,
            id: Some(article.id),
            hint: Some("wss://e.example".to_owned()),
        })
    );

    // Malformed E comment with non-numeric K yields kind: None, author from E's 4th slot.
    let bad_k = EventBuilder::new()
        .kind(KIND_COMMENT)
        .add_tags([
            Tag::custom("E", [file.id.to_hex(), String::new(), author().to_hex()]),
            Tag::custom("K", ["not-a-kind"]),
        ])
        .finalize(other())
        .unwrap();
    assert_eq!(
        thread_root(&bad_k),
        Some(ThreadTarget::Event {
            id: file.id,
            kind: None,
            author: Some(author()),
            hint: None,
        })
    );

    // Comment with no readable root tags returns None.
    let unreadable = EventBuilder::new()
        .kind(KIND_COMMENT)
        .add_tags([
            Tag::custom("E", ["junk"]),
            Tag::custom("A", ["junk"]),
            Tag::custom("I", [""]),
            Tag::custom("P", [author().to_hex()]),
        ])
        .finalize(other())
        .unwrap();
    assert_eq!(thread_root(&unreadable), None);
    assert_eq!(thread_parent(&unreadable), None);
}

#[test]
fn reply_filter_matches_replies_across_nip10_and_nip22_targets() {
    // Kind 1 note: kinds [1], #e [note.id].
    let note = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .created_at(Timestamp::from_secs(100))
        .finalize(author())
        .unwrap();
    let note_filter = reply_filter(&note);
    assert_eq!(
        note_filter,
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).event(note.id)
    );
    let note_reply = EventBuilder::reply(&note).finalize(other()).unwrap();
    let note_nested = EventBuilder::reply(&note_reply).finalize(carol()).unwrap();
    assert!(matches_filter(&note_reply, &note_filter));
    assert!(matches_filter(&note_nested, &note_filter));

    // Addressable article: kinds [1111], #A [coordinate].
    let article = EventBuilder::new()
        .kind(30023)
        .tag(Tag::identifier("post"))
        .created_at(Timestamp::from_secs(100))
        .finalize(author())
        .unwrap();
    let article_filter = reply_filter(&article);
    assert_eq!(
        article_filter,
        FilterSnapshot::new().kind(KIND_COMMENT).custom_tag(
            SingleLetterTag::UPPERCASE_A,
            article.coordinate().unwrap().to_string(),
        )
    );
    let comment = EventBuilder::reply(&article).finalize(other()).unwrap();
    let comment_reply = EventBuilder::reply(&comment).finalize(carol()).unwrap();
    assert!(matches_filter(&comment, &article_filter));
    assert!(matches_filter(&comment_reply, &article_filter));

    // Comment target: kinds [1111], #e [comment.id].
    let comment_filter = reply_filter(&comment);
    assert_eq!(
        comment_filter,
        FilterSnapshot::new().kind(KIND_COMMENT).event(comment.id)
    );
    assert!(matches_filter(&comment_reply, &comment_filter));
    assert!(!matches_filter(&comment, &comment_filter));

    // Replaceable event (kind 10002): kinds [1111], #A [10002:author:].
    let relays = EventBuilder::new()
        .kind(10002)
        .created_at(Timestamp::from_secs(100))
        .finalize(author())
        .unwrap();
    let relays_filter = reply_filter(&relays);
    assert_eq!(
        relays_filter,
        FilterSnapshot::new().kind(KIND_COMMENT).custom_tag(
            SingleLetterTag::UPPERCASE_A,
            relays.coordinate().unwrap().to_string(),
        )
    );
    let relays_comment = EventBuilder::reply(&relays).finalize(other()).unwrap();
    assert!(matches_filter(&relays_comment, &relays_filter));

    // Regular non-kind-1 event (kind 1063): kinds [1111], #E [file.id].
    let file = EventBuilder::new()
        .kind(1063)
        .created_at(Timestamp::from_secs(100))
        .finalize(author())
        .unwrap();
    let file_filter = reply_filter(&file);
    assert_eq!(
        file_filter,
        FilterSnapshot::new()
            .kind(KIND_COMMENT)
            .custom_tag(SingleLetterTag::UPPERCASE_E, file.id.to_hex())
    );
    let file_comment = EventBuilder::reply(&file).finalize(other()).unwrap();
    let file_nested = EventBuilder::reply(&file_comment)
        .finalize(carol())
        .unwrap();
    assert!(matches_filter(&file_comment, &file_filter));
    assert!(matches_filter(&file_nested, &file_filter));
}

#[test]
fn runtime_mentions_write_public_references_and_keep_existing_recipient_tags() {
    use crate::{Content, ContentPart};
    use fava_nip19::{Nip27Target, nip27_references};

    let alice = other();
    let bob = PublicKey::from_byte_array([3; 32]);
    let content = Content::from_parts([
        ContentPart::Mention(alice),
        ContentPart::Text(" hello ".into()),
        ContentPart::Mention(bob),
        ContentPart::Text(" and again ".into()),
        ContentPart::Mention(alice),
    ])
    .unwrap();
    let alice_tag = Tag::custom("p", [alice.to_hex(), "wss://relay.example".to_owned()]);
    let event = EventBuilder::new()
        .kind(9)
        .tag(alice_tag.clone())
        .set_content(content)
        .finalize(author())
        .unwrap();
    assert!(event.content.starts_with("nostr:npub1"));
    assert!(event.content.contains(" hello nostr:npub1"));
    assert!(event.content.contains(" and again nostr:npub1"));
    assert_eq!(
        nip27_references(&event.content)
            .into_iter()
            .map(|reference| reference.target)
            .collect::<Vec<_>>(),
        [alice, bob, alice].map(Nip27Target::Pubkey),
    );
    assert_eq!(
        event.tags.iter().cloned().collect::<Vec<_>>(),
        [alice_tag, Tag::public_key(bob)],
    );
}
