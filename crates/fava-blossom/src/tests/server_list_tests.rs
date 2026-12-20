use std::collections::BTreeSet;
use std::time::Duration;

use fava::Signer;
use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_live::Live;
use fava_primitives::{KIND_TEXT_NOTE, RelayUrl, Tag, Timestamp};
use fava_test_support::TestAccount;

use super::{test_fava, test_fava_with_relay};
use crate::{FavaBlossom, KIND_SERVER_LIST, ServerList, ServerUrl};

#[test]
fn server_list_round_trip_dedup_remove_and_preserve_unknowns() {
    let author = TestAccount::new("author").public_key();
    let a = ServerUrl::parse("https://a.example").unwrap();
    let a_slash = ServerUrl::parse("https://a.example/").unwrap();
    let b = ServerUrl::parse("https://b.example/media").unwrap();

    // Build an event with valid servers, duplicates, hinted server tag, malformed server tag,
    // bare server tag, unrelated tag, and non-empty content.
    let existing = EventBuilder::new()
        .kind(KIND_TEXT_NOTE) // wrong kind to confirm From forces 10063
        .set_content("preserved content")
        .tag(Tag::custom("server", ["not-a-url"]))
        .tag(Tag::custom("server", Vec::<String>::new()))
        .tag(Tag::custom("server", ["https://a.example/", "hint"]))
        .tag(Tag::custom("server", ["https://a.example"]))
        .tag(Tag::custom("x", ["keep-me"]))
        .finalize(author)
        .unwrap();

    let list = ServerList::from(&existing);
    assert_eq!(list.servers(), vec![a_slash.clone()]);

    // Adding an equivalent URL is a no-op; adding a new URL appends it.
    let updated = list
        .add_server(&a)
        .add_server(&b)
        .add_server(&b)
        .created_at(Timestamp::from_secs(42));
    assert_eq!(updated.servers(), vec![a_slash.clone(), b.clone()]);

    let event = EventBuilder::from(updated.clone())
        .finalize(author)
        .unwrap();
    assert_eq!(event.kind, KIND_SERVER_LIST);
    assert_eq!(event.content, "preserved content");
    assert_eq!(event.created_at, Timestamp::from_secs(42));
    assert!(event.tags.iter().any(|t| t.as_slice() == ["x", "keep-me"]));
    assert!(
        event
            .tags
            .iter()
            .any(|t| t.as_slice() == ["server", "not-a-url"])
    );
    assert!(event.tags.iter().any(|t| t.as_slice() == ["server"]));

    // Removing `a` removes both `https://a.example/` (with hint) and `https://a.example`,
    // keeping `b`, malformed tags, unrelated tags, and content.
    let removed = ServerList::from(event).remove_server(&a);
    assert_eq!(removed.servers(), vec![b.clone()]);
    let final_event = EventBuilder::from(removed).finalize(author).unwrap();
    assert_eq!(final_event.content, "preserved content");
    assert!(
        final_event
            .tags
            .iter()
            .any(|t| t.as_slice() == ["server", "not-a-url"])
    );
    assert!(final_event.tags.iter().any(|t| t.as_slice() == ["server"]));
    assert!(
        final_event
            .tags
            .iter()
            .any(|t| t.as_slice() == ["x", "keep-me"])
    );
    assert!(
        !final_event
            .tags
            .iter()
            .any(|t| t.as_slice().get(1).is_some_and(|v| v.contains("a.example")))
    );
}

async fn wait_for_servers(live: &Live<Option<ServerList>>, expected: &[ServerUrl]) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let current = live.snapshot().as_ref().as_ref().map(ServerList::servers);
            if current.as_deref() == Some(expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("live server list reached expected state");
}

#[tokio::test]
async fn blossom_servers_subscribes_updates_reactively_and_closes_on_drop() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = test_fava_with_relay(&relay);
    let alice = TestAccount::new("alice");
    let s1 = ServerUrl::parse("https://one.example").unwrap();
    let s2 = ServerUrl::parse("https://two.example").unwrap();

    let query = fava.blossom_servers(alice.public_key());
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(transport.reqs().is_empty());

    let live = query.start().live();
    assert!(live.snapshot().is_none());

    tokio::time::timeout(Duration::from_secs(3), async {
        while transport.reqs().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("blossom_servers issued a REQ");

    let (_, sub_id, filters) = transport.reqs().remove(0);
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].kinds, Some(BTreeSet::from([KIND_SERVER_LIST])));
    assert_eq!(
        filters[0].authors,
        Some(BTreeSet::from([alice.public_key()]))
    );

    let first = alice
        .signer()
        .sign(
            ServerList::new()
                .add_server(&s1)
                .created_at(Timestamp::from_secs(10)),
        )
        .await
        .unwrap();
    transport.relay(&relay).push(first).await;
    wait_for_servers(&live, std::slice::from_ref(&s1)).await;

    let second = alice
        .signer()
        .sign(
            ServerList::new()
                .add_server(&s1)
                .add_server(&s2)
                .created_at(Timestamp::from_secs(20)),
        )
        .await
        .unwrap();
    transport.relay(&relay).push(second).await;
    wait_for_servers(&live, &[s1, s2]).await;

    drop(live);
    tokio::time::timeout(Duration::from_secs(3), async {
        while !transport.closed(&sub_id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("dropping live server list closed its subscription");
}

#[tokio::test]
async fn publish_server_list_surfaces_in_blossom_servers() {
    let fava = test_fava();
    let me = TestAccount::new("me");
    let server = ServerUrl::parse("https://blossom.example").unwrap();

    fava.log_in(me.signer());
    let list = ServerList::new().add_server(&server);
    fava.publish(list)
        .only_on_relays([fava_primitives::RelayUrl::parse("wss://relay.example").unwrap()])
        .start()
        .unwrap();

    let live = fava.blossom_servers(me.public_key()).start().live();
    wait_for_servers(&live, &[server]).await;
}
