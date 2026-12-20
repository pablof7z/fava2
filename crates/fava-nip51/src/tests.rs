use fava_event_builder::{BuildError, Encryptor};
use fava_primitives::{PublicKey, Timestamp};
use serde_json::json;

use super::*;

const KIND: u16 = 12345;

fn key(byte: u8) -> PublicKey {
    PublicKey::from_byte_array([byte; 32])
}

fn p(byte: u8) -> Tag {
    Tag::public_key(key(byte))
}

fn list() -> List {
    List::new().kind(KIND)
}

fn rows(event: &Event) -> Vec<Tag> {
    event.tags.iter().cloned().collect()
}

/// "Encrypts" to itself by prefixing `sealed:`, from key 1, so a test can read the plaintext back.
struct Seal;

impl Encryptor for Seal {
    type Error = ();

    async fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> Result<(PublicKey, String), ()> {
        assert_eq!(peer, None, "a list encrypts to its author");
        Ok((key(1), format!("sealed:{plaintext}")))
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

/// The event `list` publishes as key 1, encrypted with [`Seal`] when it has private edits.
fn event(list: List) -> Event {
    EventBuilder::from(ready(list.encrypt(&Seal)).unwrap())
        .finalize(key(1))
        .unwrap()
}

/// The event as `fava.decrypt` would return it after [`Seal`].
fn decrypted(event: Event) -> Decrypted {
    let plaintext = event
        .content
        .strip_prefix("sealed:")
        .unwrap_or("")
        .to_owned();
    Decrypted { event, plaintext }
}

#[test]
fn a_public_list_is_an_event_builder_with_its_kind_tags_and_empty_content() {
    let event = event(list().add_item(p(1)));

    assert_eq!(event.kind, KIND);
    assert_eq!(rows(&event), vec![p(1)]);
    assert_eq!(event.content, "");
}

#[test]
fn a_private_edit_sets_content_to_encrypt_and_the_list_does_not_finalize_before() {
    let pending = list().add_private_item(p(1));
    assert_eq!(
        EventBuilder::from(pending.clone()).finalize(key(1)),
        Err(BuildError::Unencrypted)
    );

    let event = event(pending);
    assert_eq!(
        event.content,
        format!("sealed:[[\"p\",\"{}\"]]", key(1).to_hex())
    );
}

#[test]
fn adding_an_item_twice_adds_it_once_and_a_longer_row_matches_a_shorter_one() {
    let hinted = Tag::custom("p", [key(1).to_hex(), "wss://hint".to_owned()]);
    let first = event(
        list()
            .add_item(p(1))
            .add_item(p(1))
            .add_item(hinted.clone()),
    );
    assert_eq!(rows(&first), vec![p(1)]);

    let second = event(list().add_item(hinted.clone()).add_item(p(1)));
    assert_eq!(rows(&second), vec![hinted]);
}

#[test]
fn removing_a_public_item_removes_matches_and_keeps_other_rows() {
    let hinted = Tag::custom("p", [key(1).to_hex(), "wss://hint".to_owned()]);
    let title = Tag::custom("title", ["mine"]);
    let event = event(
        list()
            .tag(title.clone())
            .add_tags([hinted, p(2)])
            .remove_item(p(1)),
    );

    assert_eq!(rows(&event), vec![title, p(2)]);
}

#[test]
fn a_public_edit_keeps_the_content_byte_for_byte() {
    let stored = EventBuilder::new()
        .kind(KIND)
        .set_content("not decryptable \u{0} at all")
        .finalize(key(1))
        .unwrap();
    let edited = event(List::from(&stored).add_item(p(1)).remove_item(p(2)));

    assert_eq!(edited.content, "not decryptable \u{0} at all");
}

#[test]
fn private_items_are_read_back_from_the_decrypted_event_and_public_ones_stay_in_the_tags() {
    let stored = event(
        list()
            .add_item(p(1))
            .add_private_item(p(2))
            .add_private_item(p(3)),
    );

    assert_eq!(rows(&stored), vec![p(1)]);
    assert_eq!(
        List::from(&decrypted(stored)).private_items(),
        Some(vec![p(2), p(3)])
    );
}

#[test]
fn private_edits_apply_in_order_to_the_decrypted_items() {
    let first = event(list().add_private_item(p(1)).add_private_item(p(2)));
    let second = event(
        List::from(&decrypted(first))
            .remove_private_item(p(1))
            .add_private_item(p(3))
            .add_private_item(p(1))
            .remove_private_item(p(3))
            .created_at(Timestamp::from_secs(7)),
    );

    assert_eq!(second.created_at, Timestamp::from_secs(7));
    assert_eq!(
        List::from(&decrypted(second)).private_items(),
        Some(vec![p(2), p(1)])
    );
}

#[test]
fn an_unedited_private_section_keeps_its_ciphertext() {
    let first = event(list().add_item(p(1)).add_private_item(p(1)));

    let removed_public = event(List::from(&decrypted(first.clone())).remove_item(p(1)));
    assert!(removed_public.tags.is_empty());
    assert_eq!(removed_public.content, first.content);

    let removed_private = event(List::from(&decrypted(first)).remove_private_item(p(1)));
    assert_eq!(rows(&removed_private), vec![p(1)]);
    assert_eq!(removed_private.content, "");
}

#[test]
fn rows_that_are_not_arrays_of_strings_are_skipped_when_read_and_kept_when_written() {
    let stored = EventBuilder::new()
        .kind(KIND)
        .set_content("ciphertext")
        .finalize(key(1))
        .unwrap();
    let plaintext = format!("[7, [], [\"p\", 1], [\"p\",\"{}\"]]", key(1).to_hex());
    let list = List::from(&Decrypted {
        event: stored,
        plaintext,
    });
    assert_eq!(list.private_items(), Some(vec![p(1)]));

    let edited = decrypted(event(list.add_private_item(p(2))));
    let rows: Vec<Value> = serde_json::from_str(&edited.plaintext).unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0], Value::from(7));
    assert_eq!(rows[2], json!(["p", 1]));
}

#[test]
fn private_items_are_unknown_unless_decrypted_or_empty() {
    let stored = event(list().add_private_item(p(1)));
    assert_eq!(List::from(&stored).private_items(), None);

    let empty = event(list());
    assert_eq!(List::from(&empty).private_items(), Some(Vec::new()));

    let not_an_array = Decrypted {
        event: stored,
        plaintext: "{\"a\":1}".to_owned(),
    };
    assert_eq!(List::from(&not_an_array).private_items(), None);
}

#[test]
fn a_private_edit_on_unknown_items_is_refused_and_a_public_edit_still_works() {
    let stored = event(list().add_private_item(p(1)));

    for edited in [
        List::from(&stored).add_private_item(p(2)),
        List::from(&stored).remove_private_item(p(2)),
    ] {
        assert!(matches!(
            EventBuilder::from(edited).finalize(key(1)),
            Err(BuildError::Refused(_))
        ));
    }

    let public = event(List::from(&stored).add_item(p(3)));
    assert_eq!(public.content, stored.content);
    assert_eq!(rows(&public), vec![p(3)]);
}

#[test]
fn a_list_from_an_event_keeps_kind_tags_and_content_and_drops_the_rest() {
    let stored = event(list().created_at(Timestamp::from_secs(7)).add_item(p(1)));
    let again = event(List::from(&stored));

    assert_eq!(again.kind, stored.kind);
    assert_eq!(again.tags, stored.tags);
    assert_ne!(again.created_at, Timestamp::from_secs(7));
}

#[test]
fn a_row_that_is_only_a_tag_name_matches_no_item() {
    let bare = Tag::parse(["p".to_owned()]).unwrap();
    let base = event(list().add_item(bare.clone()));

    let added = event(List::from(&base).add_item(p(1)));
    assert_eq!(rows(&added), vec![bare.clone(), p(1)]);

    let removed = event(List::from(&added).remove_item(p(1)));
    assert_eq!(rows(&removed), vec![bare]);
}

#[test]
fn single_letter_tags_with_differing_relay_hints_deduplicate_and_remove_in_both_sections() {
    let id = "11".repeat(32);
    let pk = key(2).to_hex();
    let coord = format!("30023:{pk}:article");

    for (name, value) in [
        ("e", id.as_str()),
        ("p", pk.as_str()),
        ("a", coord.as_str()),
    ] {
        let hint_a = Tag::custom(name, [value, "wss://a.example"]);
        let hint_b = Tag::custom(name, [value, "wss://b.example"]);

        let public_added = event(list().add_item(hint_a.clone()).add_item(hint_b.clone()));
        assert_eq!(rows(&public_added), vec![hint_a.clone()]);

        let public_removed = event(List::from(&public_added).remove_item(hint_b.clone()));
        assert!(rows(&public_removed).is_empty());

        let private_added = event(
            list()
                .add_private_item(hint_a.clone())
                .add_private_item(hint_b.clone()),
        );
        assert_eq!(
            List::from(&decrypted(private_added.clone())).private_items(),
            Some(vec![hint_a])
        );

        let private_removed =
            event(List::from(&decrypted(private_added)).remove_private_item(hint_b));
        assert_eq!(private_removed.content, "");
        assert_eq!(
            List::from(&decrypted(private_removed)).private_items(),
            Some(Vec::new())
        );
    }
}

#[test]
fn malformed_shorter_multi_letter_row_neither_blocks_add_nor_is_removed() {
    let malformed = Tag::custom("group", ["pizza"]);
    let valid = Tag::custom("group", ["pizza", "wss://pizza.example"]);
    let named = Tag::custom("group", ["pizza", "wss://pizza.example", "Pizza Lovers"]);

    let public_base = event(list().add_item(malformed.clone()));
    let public_added = event(List::from(&public_base).add_item(valid.clone()));
    assert_eq!(rows(&public_added), vec![malformed.clone(), valid.clone()]);

    let public_removed = event(List::from(&public_added).remove_item(valid.clone()));
    assert_eq!(rows(&public_removed), vec![malformed.clone()]);

    // Longer multi-letter rows still match a shorter valid prefix.
    let named_base = event(list().add_item(named.clone()));
    assert_eq!(
        rows(&event(List::from(&named_base).add_item(valid.clone()))),
        vec![named]
    );
    assert!(rows(&event(List::from(&named_base).remove_item(valid.clone()))).is_empty());

    // Identical one-way rule in encrypted rows.
    let private_base = event(list().add_private_item(malformed.clone()));
    let private_added = event(List::from(&decrypted(private_base)).add_private_item(valid.clone()));
    assert_eq!(
        List::from(&decrypted(private_added.clone())).private_items(),
        Some(vec![malformed.clone(), valid.clone()])
    );
    let private_removed = event(List::from(&decrypted(private_added)).remove_private_item(valid));
    assert_eq!(
        List::from(&decrypted(private_removed)).private_items(),
        Some(vec![malformed])
    );
}

#[test]
fn predicate_helpers_apply_custom_matching_preserve_non_tag_json_and_refuse_unknown_private() {
    let existing = Tag::custom("server", ["https://MEDIA.example/"]);
    let canonical = Tag::custom("server", ["https://media.example"]);
    let same_host = |tag: &Tag| {
        tag.kind() == "server"
            && tag.content().is_some_and(|raw| {
                raw.trim_end_matches('/')
                    .eq_ignore_ascii_case("https://media.example")
            })
    };

    let public_kept = event(
        list()
            .add_item(existing.clone())
            .add_item_matching(canonical.clone(), same_host),
    );
    assert_eq!(rows(&public_kept), vec![existing.clone()]);
    let public_removed = event(List::from(&public_kept).remove_items_matching(same_host));
    assert!(rows(&public_removed).is_empty());

    // Encrypted section with non-string-array JSON values preserved alongside predicate edits.
    let stored = EventBuilder::new()
        .kind(KIND)
        .set_content("ciphertext")
        .finalize(key(1))
        .unwrap();
    let with_extra = List::from(&Decrypted {
        event: stored,
        plaintext: r#"[7, ["server", "https://MEDIA.example/"]]"#.to_owned(),
    });
    let private_kept = decrypted(event(
        with_extra
            .clone()
            .add_private_item_matching(canonical.clone(), same_host),
    ));
    let kept_rows: Vec<Value> = serde_json::from_str(&private_kept.plaintext).unwrap();
    assert_eq!(
        kept_rows,
        vec![json!(7), json!(["server", "https://MEDIA.example/"])]
    );

    let private_removed = decrypted(event(with_extra.remove_private_items_matching(same_host)));
    let remaining_rows: Vec<Value> = serde_json::from_str(&private_removed.plaintext).unwrap();
    assert_eq!(remaining_rows, vec![json!(7)]);

    // Unknown private items refuse identically for predicate private helpers.
    let opaque = event(list().add_private_item(p(1)));
    for edited in [
        List::from(&opaque).add_private_item_matching(canonical, same_host),
        List::from(&opaque).remove_private_items_matching(same_host),
    ] {
        assert!(matches!(
            EventBuilder::from(edited).finalize(key(1)),
            Err(BuildError::Refused(_))
        ));
    }
}

#[test]
fn raw_content_replacement_invalidates_stale_private_rows_on_list_and_wrappers() {
    let base = event(list().add_private_item(p(1)));
    let known = List::from(&decrypted(base));
    assert_eq!(known.private_items(), Some(vec![p(1)]));

    // Nonempty raw replacement makes private rows unknown and refuses subsequent private edits.
    let overwritten = known.clone().set_content("opaque-ciphertext");
    assert_eq!(overwritten.private_items(), None);
    for edited in [
        overwritten.clone().add_private_item(p(2)),
        overwritten.clone().remove_private_item(p(1)),
    ] {
        assert!(matches!(
            EventBuilder::from(edited).finalize(key(1)),
            Err(BuildError::Refused(_))
        ));
    }
    // Public edits still keep the replaced raw content untouched.
    let public_only = event(overwritten.add_item(p(3)));
    assert_eq!(public_only.content, "opaque-ciphertext");
    assert_eq!(rows(&public_only), vec![p(3)]);

    // Raw pending encryption also makes private rows unknown.
    let raw_encrypted = known
        .clone()
        .set_content(fava_event_builder::Encrypted::to_self("raw"));
    assert_eq!(raw_encrypted.private_items(), None);
    assert!(matches!(
        EventBuilder::from(raw_encrypted.add_private_item(p(2))).finalize(key(1)),
        Err(BuildError::Refused(_))
    ));

    // Empty raw replacement makes private rows known-empty so stale rows are not restaged.
    let cleared = known.clone().set_content("");
    assert_eq!(cleared.private_items(), Some(Vec::new()));
    let after_clear = event(cleared.add_private_item(p(2)));
    assert_eq!(
        List::from(&decrypted(after_clear)).private_items(),
        Some(vec![p(2)])
    );

    // A typed wrapper forwarding EventBuilderExt to the inner List inherits the same authority.
    struct TypedList(List);
    impl EventBuilderExt for TypedList {
        fn event_builder_mut(&mut self) -> &mut EventBuilder {
            self.0.event_builder_mut()
        }
        fn event_builder(&self) -> &EventBuilder {
            self.0.event_builder()
        }
    }
    let wrapped = TypedList(known).set_content("wrapper-opaque");
    assert_eq!(wrapped.0.private_items(), None);
    assert!(matches!(
        EventBuilder::from(wrapped.0.add_private_item(p(2))).finalize(key(1)),
        Err(BuildError::Refused(_))
    ));
}
