use std::sync::Arc;

use fava_primitives::{PublicKey, Timestamp};
use fava_signer::SignerFuture;
use fava_signer_local::LocalSigner;

use super::*;

const KIND: u16 = 12345;

fn signer() -> Arc<dyn Signer> {
    Arc::new(LocalSigner::generate())
}

fn key(byte: u8) -> PublicKey {
    PublicKey::from_byte_array([byte; 32])
}

fn p(byte: u8) -> Tag {
    Tag::public_key(key(byte))
}

fn list() -> List {
    List::new().kind(KIND)
}

/// A signer that signs and has no encryption.
struct NoEncryptionSigner(LocalSigner);

impl Signer for NoEncryptionSigner {
    fn public_key(&self) -> PublicKey {
        self.0.public_key()
    }

    fn signature(&self, event: &Event) -> SignerFuture<fava_primitives::Signature> {
        self.0.signature(event)
    }
}

fn rows(event: &Event) -> Vec<Tag> {
    event.tags.iter().cloned().collect()
}

/// The event `list` publishes as `signer`'s key.
fn event(list: List, signer: &Arc<dyn Signer>) -> Event {
    EventBuilder::from(list)
        .finalize(signer.public_key())
        .unwrap()
}

async fn encrypted(pending: PendingList, signer: &Arc<dyn Signer>) -> Event {
    event(pending.encrypt(signer).await.unwrap(), signer)
}

#[test]
fn a_public_list_is_an_event_builder_with_its_kind_tags_and_empty_content() {
    let signer = signer();
    let event = event(list().add_item(p(1)), &signer);

    assert_eq!(event.kind, KIND);
    assert_eq!(rows(&event), vec![p(1)]);
    assert_eq!(event.content, "");
}

#[tokio::test]
async fn encrypting_makes_the_signer_the_author() {
    let signer = signer();
    let list = list()
        .pubkey(key(9))
        .add_private_item(p(1))
        .encrypt(&signer)
        .await
        .unwrap();
    let event = EventBuilder::from(list).finalize(key(8)).unwrap();

    assert_eq!(event.pubkey, signer.public_key());
}

#[tokio::test]
async fn a_refused_encryption_leaves_the_pending_list_editable() {
    let plain: Arc<dyn Signer> = Arc::new(NoEncryptionSigner(LocalSigner::generate()));
    let pending = list().add_private_item(p(1));
    assert_eq!(
        pending.encrypt(&plain).await.unwrap_err(),
        Error::NoEncryption
    );

    let signer = signer();
    let event = encrypted(pending.add_private_item(p(2)), &signer).await;
    assert_eq!(
        private_items(&event, Some(&signer)).await.unwrap(),
        vec![p(1), p(2)]
    );
}

#[test]
fn adding_an_item_twice_adds_it_once_and_a_longer_row_matches_a_shorter_one() {
    let hinted = Tag::custom("p", [key(1).to_hex(), "wss://hint".to_owned()]);
    let signer = signer();
    let first = event(
        list()
            .add_item(p(1))
            .add_item(p(1))
            .add_item(hinted.clone()),
        &signer,
    );
    assert_eq!(rows(&first), vec![p(1)]);

    let second = event(list().add_item(hinted.clone()).add_item(p(1)), &signer);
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
        &signer(),
    );

    assert_eq!(rows(&event), vec![title, p(2)]);
}

#[test]
fn a_public_edit_keeps_the_content_byte_for_byte() {
    let event = event(
        list()
            .set_content("not decryptable \u{0} at all")
            .add_item(p(1))
            .remove_item(p(2)),
        &signer(),
    );

    assert_eq!(event.content, "not decryptable \u{0} at all");
}

#[tokio::test]
async fn encrypted_items_are_read_back_and_public_ones_stay_in_the_tags() {
    let signer = signer();
    let event = encrypted(
        list()
            .add_item(p(1))
            .add_private_item(p(2))
            .add_private_item(p(3)),
        &signer,
    )
    .await;

    assert_eq!(rows(&event), vec![p(1)]);
    assert!(!event.content.contains("?iv="));
    assert_eq!(
        private_items(&event, Some(&signer)).await.unwrap(),
        vec![p(2), p(3)]
    );
}

#[tokio::test]
async fn public_edits_on_a_pending_list_apply_at_once() {
    let signer = signer();
    let event = encrypted(
        list()
            .add_item(p(1))
            .add_private_item(p(2))
            .add_item(p(3))
            .remove_item(p(1))
            .created_at(Timestamp::from_secs(7)),
        &signer,
    )
    .await;

    assert_eq!(rows(&event), vec![p(3)]);
    assert_eq!(event.created_at, Timestamp::from_secs(7));
    assert_eq!(
        private_items(&event, Some(&signer)).await.unwrap(),
        vec![p(2)]
    );
}

#[tokio::test]
async fn encrypted_edits_apply_in_order_to_the_existing_encrypted_items() {
    let signer = signer();
    let first = encrypted(
        list().add_private_item(p(1)).add_private_item(p(2)),
        &signer,
    )
    .await;

    let second = encrypted(
        List::from(&first)
            .remove_private_item(p(1))
            .add_private_item(p(3))
            .add_private_item(p(1))
            .remove_private_item(p(3)),
        &signer,
    )
    .await;

    assert_eq!(
        private_items(&second, Some(&signer)).await.unwrap(),
        vec![p(2), p(1)]
    );
}

#[tokio::test]
async fn an_encrypted_edit_does_not_touch_the_public_section_and_the_reverse() {
    let signer = signer();
    let first = encrypted(list().add_item(p(1)).add_private_item(p(1)), &signer).await;

    let removed_private = encrypted(List::from(&first).remove_private_item(p(1)), &signer).await;
    assert_eq!(rows(&removed_private), vec![p(1)]);
    assert_eq!(removed_private.content, "");

    let removed_public = event(List::from(&first).remove_item(p(1)), &signer);
    assert!(removed_public.tags.is_empty());
    assert_eq!(removed_public.content, first.content);
}

#[tokio::test]
async fn removing_the_last_encrypted_item_empties_the_content() {
    let signer = signer();
    let first = encrypted(list().add_private_item(p(1)), &signer).await;
    let second = encrypted(List::from(&first).remove_private_item(p(1)), &signer).await;

    assert_eq!(second.content, "");
    assert_eq!(
        private_items(&second, None).await.unwrap(),
        Vec::<Tag>::new()
    );
}

#[tokio::test]
async fn an_old_nip04_list_is_read_and_becomes_nip44_on_an_encrypted_edit_only() {
    let local = LocalSigner::generate();
    let own = local.public_key();
    let old = local
        .nip04()
        .unwrap()
        .encrypt(own, &format!("[[\"p\",\"{}\"]]", key(1).to_hex()))
        .await
        .unwrap();
    assert!(old.contains("?iv="));
    let signer: Arc<dyn Signer> = Arc::new(local);
    let stored = event(list().set_content(old.clone()), &signer);
    assert_eq!(
        private_items(&stored, Some(&signer)).await.unwrap(),
        vec![p(1)]
    );

    let public_edit = event(List::from(&stored).add_item(p(5)), &signer);
    assert_eq!(public_edit.content, old);

    let upgraded = encrypted(List::from(&stored).add_private_item(p(2)), &signer).await;
    assert!(!upgraded.content.contains("?iv="));
    assert_eq!(
        private_items(&upgraded, Some(&signer)).await.unwrap(),
        vec![p(1), p(2)]
    );
}

#[tokio::test]
async fn rows_that_are_not_arrays_of_strings_are_skipped_when_read_and_kept_when_written() {
    let local = LocalSigner::generate();
    let own = local.public_key();
    let content = local
        .nip44()
        .unwrap()
        .encrypt(
            own,
            &format!("[7, [], [\"p\", 1], [\"p\",\"{}\"]]", key(1).to_hex()),
        )
        .await
        .unwrap();
    let signer: Arc<dyn Signer> = Arc::new(local);
    let stored = event(list().set_content(content), &signer);
    assert_eq!(
        private_items(&stored, Some(&signer)).await.unwrap(),
        vec![p(1)]
    );

    let edited = encrypted(List::from(&stored).add_private_item(p(2)), &signer).await;
    let text = signer
        .nip44()
        .unwrap()
        .decrypt(signer.public_key(), &edited.content)
        .await
        .unwrap();
    let rows: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0], Value::from(7));
    assert_eq!(rows[2], serde_json::json!(["p", 1]));
}

#[tokio::test]
async fn encrypted_content_that_is_not_a_json_array_is_refused() {
    let local = LocalSigner::generate();
    let own = local.public_key();
    let content = local
        .nip44()
        .unwrap()
        .encrypt(own, "{\"a\":1}")
        .await
        .unwrap();
    let signer: Arc<dyn Signer> = Arc::new(local);
    let stored = event(list().set_content(content), &signer);

    assert_eq!(
        private_items(&stored, Some(&signer)).await.unwrap_err(),
        Error::Content
    );
    assert_eq!(
        List::from(&stored)
            .add_private_item(p(1))
            .encrypt(&signer)
            .await
            .unwrap_err(),
        Error::Content
    );
}

#[tokio::test]
async fn reading_encrypted_items_needs_a_signer_unless_the_content_is_empty() {
    let signer = signer();
    let empty = event(list(), &signer);
    assert!(private_items(&empty, None).await.unwrap().is_empty());

    let stored = encrypted(list().add_private_item(p(1)), &signer).await;
    assert_eq!(
        private_items(&stored, None).await.unwrap_err(),
        Error::NoSigner
    );
}

#[tokio::test]
async fn reading_needs_the_encryption_the_content_was_written_with() {
    let plain: Arc<dyn Signer> = Arc::new(NoEncryptionSigner(LocalSigner::generate()));
    let local = signer();
    let stored = encrypted(list().add_private_item(p(1)), &local).await;
    assert_eq!(
        private_items(&stored, Some(&plain)).await.unwrap_err(),
        Error::NoEncryption
    );
}

#[test]
fn a_list_from_an_event_keeps_kind_tags_and_content_and_drops_the_rest() {
    let signer = signer();
    let stored = event(
        list().created_at(Timestamp::from_secs(7)).add_item(p(1)),
        &signer,
    );
    let again = event(List::from(&stored), &signer);

    assert_eq!(again.kind, stored.kind);
    assert_eq!(again.tags, stored.tags);
    assert_ne!(again.created_at, Timestamp::from_secs(7));
}

#[test]
fn a_row_that_is_only_a_tag_name_matches_no_item() {
    let bare = Tag::parse(["p".to_owned()]).unwrap();
    let signer = signer();
    let base = event(list().add_item(bare.clone()), &signer);

    let added = event(List::from(&base).add_item(p(1)), &signer);
    assert_eq!(rows(&added), vec![bare.clone(), p(1)]);

    let removed = event(List::from(&added).remove_item(p(1)), &signer);
    assert_eq!(rows(&removed), vec![bare]);
}
