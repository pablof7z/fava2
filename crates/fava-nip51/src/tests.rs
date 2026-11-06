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
