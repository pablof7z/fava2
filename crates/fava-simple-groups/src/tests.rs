use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use fava_event_builder::{BuildError, EventBuilderExt};
use fava_primitives::{Decrypted, Timestamp};
use fava_publications_store_memory::MemoryPublicationStore;
use fava_relay::{ClientMessage, RelayMessage};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

use super::*;

mod composition;
mod reads;

fn group() -> SimpleGroup {
    SimpleGroup::new("pizza", ["wss://pizza.example"]).unwrap()
}

fn event(draft: impl Into<EventBuilder>) -> Event {
    draft
        .into()
        .finalize(TestAccount::new("author").public_key())
        .unwrap()
}

fn row(values: &[&str]) -> Tag {
    Tag::parse(values.iter().copied()).unwrap()
}

fn fava(transport: &MockTransport) -> Fava {
    Fava::builder(
        MemoryPublicationStore::new(),
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(NonZeroUsize::new(1000).unwrap()),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap()
}

#[test]
fn construction_delegates_urls_and_keeps_supplied_id_order_and_duplicates() {
    let group = SimpleGroup::new(
        " id:as supplied ",
        ["wss://b.example", "wss://a.example/", "wss://b.example"],
    )
    .unwrap();
    assert_eq!(group.id(), " id:as supplied ");
    assert_eq!(
        group
            .relays()
            .iter()
            .map(RelayUrl::as_str)
            .collect::<Vec<_>>(),
        ["wss://b.example", "wss://a.example/", "wss://b.example"]
    );
    assert!(SimpleGroup::new("", ["wss://a.example"]).is_err());
    assert!(SimpleGroup::new("pizza", [] as [&str; 0]).is_err());
    assert!(SimpleGroup::new("pizza", ["https://a.example"]).is_err());
}

#[tokio::test]
async fn one_publication_keeps_existing_group_rows_and_uses_only_selected_relay_union() {
    let transport = MockTransport::new();
    let fava = fava(&transport);
    let author = TestAccount::new("author");
    fava.log_in(author.signer());
    let pizza = group();
    let pasta = SimpleGroup::new("pasta", ["wss://pasta.example", "wss://pizza.example"]).unwrap();
    let tags = vec![
        row(&["h", "pizza", "keep hint"]),
        row(&["h", "other"]),
        row(&["x", "unreadable to this crate"]),
    ];
    let draft = EventBuilder::new()
        .kind(17)
        .set_content("any content kind")
        .created_at(Timestamp::from_secs(123))
        .add_tags(tags.clone());

    let id = [&pizza, &pasta, &pizza]
        .publish(&fava, draft)
        .on_relays([RelayUrl::parse("wss://outside.example").unwrap()])
        .start()
        .unwrap();
    let state = fava.publication(id).unwrap().snapshot();
    let mut expected_tags = tags;
    expected_tags.push(row(&["h", "pasta"]));
    assert_eq!(state.record.event.tags.as_slice(), expected_tags);
    assert_eq!(state.record.event.kind, 17);
    assert_eq!(state.record.event.content, "any content kind");
    assert_eq!(state.record.event.created_at, Timestamp::from_secs(123));
    assert_eq!(state.record.event.pubkey, author.public_key());
    assert_eq!(
        state.record.targets,
        pizza
            .relays()
            .iter()
            .chain(pasta.relays())
            .cloned()
            .collect()
    );
    assert!(state.record.routing_finished);
    assert_eq!(
        transport
            .relay(&RelayUrl::parse("wss://outside.example").unwrap())
            .connects(),
        0
    );
}

#[tokio::test]
async fn native_session_setter_authors_and_signs_the_group_event_on_the_wire() {
    let transport = MockTransport::new();
    let group = group();
    let relay = transport.relay(&group.relays()[0]);
    relay.stepped(true);
    let fava = fava(&transport);
    fava.log_in(TestAccount::new("default").signer());
    let other = TestAccount::new("other");
    let publication = group
        .publish(&fava, group.join_request(Some("welcome")))
        .with_session(other.signer())
        .start()
        .unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        relay.next_connect().await.accept();
        let ClientMessage::Event(event) = relay.next_write().await.finish() else {
            panic!("group publication writes an event");
        };
        assert_eq!(event.pubkey, other.public_key());
        assert_eq!(event.kind, KIND_SIMPLE_GROUP_JOIN_REQUEST);
        assert_eq!(
            event.tags.as_slice(),
            [row(&["h", "pizza"]), row(&["code", "welcome"])]
        );
        event.verify().unwrap();
        relay
            .reply(RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("accepted".into()),
            })
            .await;
        let mut state = fava.publication(publication).unwrap();
        while state.snapshot().record.accepted_relays().is_empty() {
            state.changed().await.unwrap();
        }
        assert_eq!(
            state.snapshot().record.accepted_relays(),
            BTreeSet::from([group.relays()[0].clone()])
        );
    })
    .await
    .unwrap();
}

#[test]
fn metadata_edit_keeps_unknown_malformed_and_ordered_children_rows() {
    let tags = vec![
        row(&["d", "pizza"]),
        row(&["name", "Old name"]),
        row(&["name", "duplicate"]),
        row(&["child", "second"]),
        row(&["strange", "preserve me"]),
        row(&["child", "first"]),
        row(&["picture"]),
        row(&["private"]),
        row(&["supported_kinds", "9", "broken", "65535"]),
    ];
    let current = event(
        EventBuilder::new()
            .kind(KIND_SIMPLE_GROUP_METADATA)
            .add_tags(tags.clone()),
    );
    let metadata = SimpleGroupMetadata::from_event(&current).unwrap();
    assert_eq!(metadata.name.as_deref(), Some("Old name"));
    assert_eq!(metadata.children, ["second", "first"]);
    assert_eq!(metadata.supported_kinds, Some(vec![9, 65535]));
    assert_eq!(metadata.tags, tags);

    let changed = event(
        group()
            .edit_metadata(Some(&metadata))
            .name(Some("New name".into()))
            .private(false),
    );
    assert_eq!(changed.kind, KIND_SIMPLE_GROUP_EDIT_METADATA);
    assert_eq!(
        changed.tags.as_slice(),
        [
            row(&["h", "pizza"]),
            row(&["child", "second"]),
            row(&["strange", "preserve me"]),
            row(&["child", "first"]),
            row(&["picture"]),
            row(&["supported_kinds", "9", "broken", "65535"]),
            row(&["name", "New name"]),
        ]
    );
}

#[test]
fn metadata_setters_preserve_absent_vs_empty_supported_kinds_and_remove_fields() {
    let changed = event(
        group()
            .edit_metadata(None)
            .name(Some("name".into()))
            .name(None)
            .picture(Some("picture".into()))
            .banner(Some("banner".into()))
            .about(Some("about".into()))
            .private(true)
            .restricted(true)
            .hidden(true)
            .closed(true)
            .livekit(true)
            .parent(Some("parent".into()))
            .parent(None)
            .supported_kinds(Some(vec![])),
    );
    assert!(
        changed
            .tags
            .iter()
            .any(|tag| tag.as_slice() == ["supported_kinds"])
    );
    assert!(
        !changed
            .tags
            .iter()
            .any(|tag| matches!(tag.kind(), "name" | "parent"))
    );
    let metadata = SimpleGroupMetadata::from_event(&event(
        EventBuilder::from(&changed)
            .kind(KIND_SIMPLE_GROUP_METADATA)
            .tag(row(&["d", "pizza"])),
    ))
    .unwrap();
    assert_eq!(metadata.supported_kinds, Some(vec![]));
    assert!(
        metadata.private
            && metadata.restricted
            && metadata.hidden
            && metadata.closed
            && metadata.livekit
    );
    let changed = event(group().edit_metadata(Some(&metadata)).supported_kinds(None));
    assert!(
        !changed
            .tags
            .iter()
            .any(|tag| tag.kind() == "supported_kinds")
    );
}

#[test]
fn pin_replacement_keeps_mixed_pin_order_and_can_clear_the_list() {
    let group = group();
    let first = EventId::from_byte_array([1; 32]);
    let last = EventId::from_byte_array([2; 32]);
    let address =
        Coordinate::new(30023, TestAccount::new("pin-author").public_key()).identifier("article");
    let pins = event(group.update_pin_list([first.into(), address.clone().into(), last.into()]));
    assert_eq!(
        pins.tags.as_slice(),
        [
            row(&["h", "pizza"]),
            Tag::custom("e", [first.to_hex()]),
            Tag::coordinate(&address, None),
            Tag::custom("e", [last.to_hex()]),
        ]
    );
    assert_eq!(
        event(group.update_pin_list([])).tags.as_slice(),
        [row(&["h", "pizza"])]
    );
}

#[test]
fn public_list_edits_match_named_rows_and_keep_every_other_row_and_content() {
    let pizza = group();
    let old = event(
        EventBuilder::new()
            .kind(KIND_SIMPLE_GROUP_LIST)
            .set_content("opaque ciphertext")
            .add_tags([
                row(&["group", "pizza", "wss://pizza.example", "Pizza Lovers"]),
                row(&["group", "pizza", "wss://mirror.example"]),
                row(&["group"]),
                row(&["x", "unknown"]),
                row(&["x", "unknown"]),
            ]),
    );
    let unchanged = event(List::from(&old).add_group(&pizza));
    assert_eq!(unchanged.tags, old.tags);
    let changed = event(List::from(&old).remove_group(&pizza));
    assert_eq!(changed.content, old.content);
    assert_eq!(
        changed.tags.as_slice(),
        [
            row(&["group", "pizza", "wss://mirror.example"]),
            row(&["group"]),
            row(&["x", "unknown"]),
            row(&["x", "unknown"]),
        ]
    );
}

#[test]
fn list_rows_keep_each_relay_and_saver_and_skip_unreadable_rows() {
    let selected =
        SimpleGroup::new("pizza", ["wss://pizza.example", "wss://mirror.example"]).unwrap();
    let relay = RelayUrl::parse("wss://browser.example").unwrap();
    let list = List::new()
        .add_group(&selected)
        .add_group(&selected)
        .add_relay(&relay)
        .add_tags([
            row(&["group", "", "wss://pizza.example"]),
            row(&["group", "broken", "https://wrong.example"]),
            row(&["group", "missing-relay"]),
        ]);
    assert_eq!(list.groups().len(), 2);
    assert_eq!(list.relays(), [relay]);
    let list = event(list);
    let saved = saved_simple_groups(&list);
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().all(|(saver, group)| *saver == list.pubkey
        && group.id() == "pizza"
        && group.relays().len() == 1));
    assert_ne!(saved[0].1.relays(), saved[1].1.relays());
    assert!(saved_simple_groups(&event(EventBuilder::from(&list).kind(1))).is_empty());
}

#[tokio::test]
async fn private_list_edits_use_the_shared_encryption_path_and_preserve_unknown_rows() {
    let transport = MockTransport::new();
    let fava = fava(&transport);
    let author = TestAccount::new("private-list");
    fava.log_in(author.signer());
    let old = Decrypted {
        event: event(
            List::new()
                .set_content("old ciphertext")
                .tag(row(&["x", "public"])),
        ),
        plaintext: r#"[["x","unknown"],42,["group","old","wss://old.example","Old name"]]"#.into(),
    };
    let secret = group();
    let relay = RelayUrl::parse("wss://private-relay.example").unwrap();
    let draft = List::from(&old)
        .add_private_group(&secret)
        .add_private_relay(&relay);
    assert_eq!(draft.groups().len(), 2);
    assert_eq!(draft.relays().as_slice(), std::slice::from_ref(&relay));
    assert_eq!(
        EventBuilder::from(draft.clone()).finalize(author.public_key()),
        Err(BuildError::Unencrypted)
    );
    let encrypted = EventBuilder::from(draft.encrypt(&fava).await.unwrap())
        .finalize(author.public_key())
        .unwrap();
    let decrypted = fava.decrypt(&encrypted).await.unwrap();
    let rows: serde_json::Value = serde_json::from_str(&decrypted.plaintext).unwrap();
    assert_eq!(rows[0], serde_json::json!(["x", "unknown"]));
    assert_eq!(rows[1], 42);
    let list = List::from(&decrypted)
        .remove_private_group(&secret)
        .remove_private_relay(&relay);
    assert_eq!(
        list.groups(),
        [SimpleGroup::new("old", ["wss://old.example"]).unwrap()]
    );
    assert!(list.relays().is_empty());
    assert_eq!(list.tags(), [row(&["x", "public"])]);
}

#[test]
fn private_edits_of_an_undecrypted_list_are_refused_by_the_list_primitive() {
    let old = event(List::new().set_content("unknown encrypted rows"));
    let draft = List::from(&old).add_private_group(&group());
    assert!(matches!(
        EventBuilder::from(draft).finalize(old.pubkey),
        Err(BuildError::Refused(_))
    ));
}

#[test]
fn filters_are_new_and_keep_explicit_empty_sets() {
    let ids = simple_group_filter(["pizza", "pasta"]);
    let snapshot = fava::snapshot(&ids);
    assert_eq!(
        snapshot.generic_tags[&SingleLetterTag::from_char('h').unwrap()],
        BTreeSet::from(["pizza".into(), "pasta".into()])
    );
    assert!(snapshot.kinds.is_none());
    let authors = [TestAccount::new("reader").public_key()];
    let list = fava::snapshot(&simple_group_list(authors));
    assert_eq!(list.kinds, Some(BTreeSet::from([KIND_SIMPLE_GROUP_LIST])));
    assert_eq!(list.authors, Some(authors.into_iter().collect()));
    let empty = fava::snapshot(&simple_group_filter([] as [&str; 0]));
    assert!(empty.generic_tags[&SingleLetterTag::from_char('h').unwrap()].is_empty());
}
