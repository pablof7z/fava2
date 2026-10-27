use fava_primitives::{Kind, PublicKey, Tag, Timestamp};
use serde_json::json;

use crate::{BuildError, EventBuilder};

fn author() -> PublicKey {
    PublicKey::from_hex("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798").unwrap()
}

#[test]
fn json_input_is_an_object() {
    assert!(EventBuilder::from(json!([1, "hello", [], 10000])).is_err());
    assert!(EventBuilder::from(json!("{\"kind\":1}")).is_err());
}

#[test]
fn json_draft_reports_missing_kind_then_finalizes_after_editing() {
    let builder = EventBuilder::from(json!({
        "content": "hello world",
        "created_at": 10000,
        "tags": [["hello"]]
    }))
    .unwrap();

    let error = builder.finalize(author()).unwrap_err();
    assert_eq!(error, BuildError::MissingKind);
    assert!(error.to_string().contains("kind"));

    let event = builder.kind(1).finalize(author()).unwrap();
    assert_eq!(event.kind, Kind::TEXT_NOTE);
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
        .content("hello world")
        .tag(Tag::custom("hello", [] as [&str; 0]))
        .tags([Tag::hashtag("nostr"), Tag::identifier("first")])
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
fn an_empty_draft_serializes_its_four_fields_with_nulls() {
    assert_eq!(
        serde_json::to_value(EventBuilder::new()).unwrap(),
        json!({ "kind": null, "content": "", "tags": [], "created_at": null })
    );
}

#[test]
fn a_populated_draft_serializes_and_reloads_to_the_same_event() {
    let builder = EventBuilder::new()
        .kind(1)
        .content("hello world")
        .tag(Tag::hashtag("nostr"))
        .created_at(Timestamp::from_secs(10000));
    let value = serde_json::to_value(&builder).unwrap();
    assert_eq!(
        value,
        json!({
            "kind": 1,
            "content": "hello world",
            "tags": [["t", "nostr"]],
            "created_at": 10000
        })
    );
    assert_eq!(
        EventBuilder::from(value).unwrap().finalize(author()),
        builder.finalize(author())
    );
}
