use std::sync::Arc;

use fava_primitives::{Kind, PublicKey, Timestamp};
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

async fn finalized(list: &List, signer: &Arc<dyn Signer>) -> Event {
    list.finalize(Some(signer)).await.unwrap()
}

#[tokio::test]
async fn a_public_list_takes_its_author_from_the_signer() {
    let signer = signer();
    let event = finalized(&list().add_item(p(1), false), &signer).await;

    assert_eq!(event.pubkey, signer.public_key());
    assert_eq!(event.kind, Kind::from(KIND));
    assert_eq!(rows(&event), vec![p(1)]);
    assert_eq!(event.content, "");
}

#[tokio::test]
async fn a_preset_author_wins_over_the_signer() {
    let signer = signer();
    let event = finalized(&list().pubkey(key(9)), &signer).await;

    assert_eq!(event.pubkey, key(9));
}

#[tokio::test]
async fn a_list_without_a_signer_is_refused_and_stays_editable() {
    let list = list().add_item(p(1), true);
    assert_eq!(list.finalize(None).await.unwrap_err(), Error::NoSigner);

    let event = finalized(&list, &signer()).await;
    assert!(!event.content.is_empty());
}

#[tokio::test]
async fn adding_an_item_twice_adds_it_once_and_a_longer_row_matches_a_shorter_one() {
    let hinted = Tag::custom("p", [key(1).to_hex(), "wss://hint".to_owned()]);
    let signer = signer();
    let event = finalized(
        &list()
            .add_item(p(1), false)
            .add_item(p(1), false)
            .add_item(hinted.clone(), false),
        &signer,
    )
    .await;

    assert_eq!(rows(&event), vec![p(1)]);

    let event = finalized(
        &list().add_item(hinted.clone(), false).add_item(p(1), false),
        &signer,
    )
    .await;
    assert_eq!(rows(&event), vec![hinted]);
}

#[tokio::test]
async fn removing_a_public_item_removes_matches_and_keeps_other_rows() {
    let hinted = Tag::custom("p", [key(1).to_hex(), "wss://hint".to_owned()]);
    let title = Tag::custom("title", ["mine"]);
    let signer = signer();
    let event = finalized(
        &list()
            .tag(title.clone())
            .add_tags([hinted, p(2)])
            .remove_item(p(1), false),
        &signer,
    )
    .await;

    assert_eq!(rows(&event), vec![title, p(2)]);
}

#[tokio::test]
async fn a_public_edit_keeps_the_content_byte_for_byte_and_asks_the_signer_nothing() {
    let signer: Arc<dyn Signer> = Arc::new(NoEncryptionSigner(LocalSigner::generate()));
    let event = finalized(
        &list()
            .set_content("not decryptable \u{0} at all")
            .add_item(p(1), false)
            .remove_item(p(2), false),
        &signer,
    )
    .await;

    assert_eq!(event.content, "not decryptable \u{0} at all");
}

#[tokio::test]
async fn encrypted_items_are_read_back_and_public_ones_stay_in_the_tags() {
    let signer = signer();
    let event = finalized(
        &list()
            .add_item(p(1), false)
            .add_item(p(2), true)
            .add_item(p(3), true),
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
async fn encrypted_edits_apply_in_order_to_the_existing_encrypted_items() {
    let signer = signer();
    let first = finalized(&list().add_item(p(1), true).add_item(p(2), true), &signer).await;

    let second = finalized(
        &List::from(&first)
            .remove_item(p(1), true)
            .add_item(p(3), true)
            .add_item(p(1), true)
            .remove_item(p(3), true),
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
    let first = finalized(&list().add_item(p(1), false).add_item(p(1), true), &signer).await;

    let removed_private = finalized(&List::from(&first).remove_item(p(1), true), &signer).await;
    assert_eq!(rows(&removed_private), vec![p(1)]);
    assert_eq!(removed_private.content, "");

    let removed_public = finalized(&List::from(&first).remove_item(p(1), false), &signer).await;
    assert!(removed_public.tags.is_empty());
    assert_eq!(removed_public.content, first.content);
}

#[tokio::test]
async fn removing_the_last_encrypted_item_empties_the_content() {
    let signer = signer();
    let first = finalized(&list().add_item(p(1), true), &signer).await;
    let second = finalized(&List::from(&first).remove_item(p(1), true), &signer).await;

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
    let event = finalized(&list().set_content(old.clone()), &signer).await;
    assert_eq!(
        private_items(&event, Some(&signer)).await.unwrap(),
        vec![p(1)]
    );

    let public_edit = finalized(&List::from(&event).add_item(p(5), false), &signer).await;
    assert_eq!(public_edit.content, old);

    let upgraded = finalized(&List::from(&event).add_item(p(2), true), &signer).await;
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
    let stored = local
        .nip44()
        .unwrap()
        .encrypt(
            own,
            &format!("[7, [], [\"p\", 1], [\"p\",\"{}\"]]", key(1).to_hex()),
        )
        .await
        .unwrap();
    let signer: Arc<dyn Signer> = Arc::new(local);
    let event = finalized(&list().set_content(stored), &signer).await;
    assert_eq!(
        private_items(&event, Some(&signer)).await.unwrap(),
        vec![p(1)]
    );

    let edited = finalized(&List::from(&event).add_item(p(2), true), &signer).await;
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
    let stored = local
        .nip44()
        .unwrap()
        .encrypt(own, "{\"a\":1}")
        .await
        .unwrap();
    let signer: Arc<dyn Signer> = Arc::new(local);
    let event = finalized(&list().set_content(stored), &signer).await;

    assert_eq!(
        private_items(&event, Some(&signer)).await.unwrap_err(),
        Error::Content
    );
    assert_eq!(
        List::from(&event)
            .add_item(p(1), true)
            .finalize(Some(&signer))
            .await
            .unwrap_err(),
        Error::Content
    );
}

#[tokio::test]
async fn reading_encrypted_items_needs_a_signer_unless_the_content_is_empty() {
    let signer = signer();
    let empty = finalized(&list(), &signer).await;
    assert!(private_items(&empty, None).await.unwrap().is_empty());

    let encrypted = finalized(&list().add_item(p(1), true), &signer).await;
    assert_eq!(
        private_items(&encrypted, None).await.unwrap_err(),
        Error::NoSigner
    );
}

#[tokio::test]
async fn a_signer_without_the_needed_encryption_is_refused() {
    let plain: Arc<dyn Signer> = Arc::new(NoEncryptionSigner(LocalSigner::generate()));
    assert_eq!(
        list()
            .add_item(p(1), true)
            .finalize(Some(&plain))
            .await
            .unwrap_err(),
        Error::NoEncryption
    );

    let local = signer();
    let encrypted = finalized(&list().add_item(p(1), true), &local).await;
    assert_eq!(
        private_items(&encrypted, Some(&plain)).await.unwrap_err(),
        Error::NoEncryption
    );
}

#[tokio::test]
async fn a_list_without_a_kind_cannot_be_finalized() {
    assert_eq!(
        List::new().finalize(Some(&signer())).await.unwrap_err(),
        Error::Build(BuildError::MissingKind)
    );
}

#[tokio::test]
async fn a_list_from_an_event_keeps_kind_tags_and_content_and_drops_the_rest() {
    let signer = signer();
    let event = finalized(
        &list()
            .created_at(Timestamp::from_secs(7))
            .add_item(p(1), false),
        &signer,
    )
    .await;
    let again = finalized(&List::from(&event), &signer).await;

    assert_eq!(again.kind, event.kind);
    assert_eq!(again.tags, event.tags);
    assert_ne!(again.created_at, Timestamp::from_secs(7));
}

#[tokio::test]
async fn a_row_that_is_only_a_tag_name_matches_no_item() {
    let bare = Tag::parse(["p".to_owned()]).unwrap();
    let signer = signer();
    let base = finalized(&list().add_item(bare.clone(), false), &signer).await;

    let added = finalized(&List::from(&base).add_item(p(1), false), &signer).await;
    assert_eq!(rows(&added), vec![bare.clone(), p(1)]);

    let removed = finalized(&List::from(&added).remove_item(p(1), false), &signer).await;
    assert_eq!(rows(&removed), vec![bare]);
}
