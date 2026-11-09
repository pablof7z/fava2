use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::time::Duration;

use fava::{Fava, Filter, ValueSubscription};
use fava_live::Live;
use fava_primitives::{Event, EventId, RelayUrl, SingleLetterTag, Tag, Timestamp};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;
use tokio::sync::mpsc;

use super::{event, fava, group, row};
use crate::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, KIND_SIMPLE_GROUP_METADATA, List,
    SimpleGroup, SimpleGroupAdmin, SimpleGroupMetadata, SimpleGroupPublish, events_in,
    simple_group_filter, simple_groups_on, simple_groups_saved_by,
};
use fava_event_builder::{Draft, EventBuilder};
use fava_relay::{ClientMessage, RelayMessage};

async fn wait_values<V>(subscription: &ValueSubscription<V>, expected: BTreeSet<V>)
where
    V: Ord + Clone + Send + Sync + Debug + 'static,
{
    let mut live = subscription.live();
    tokio::time::timeout(Duration::from_secs(5), async {
        while *live.snapshot() != expected {
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected {expected:?}, got {:?}", live.snapshot()));
}

async fn state(
    author: &TestAccount,
    kind: u16,
    id: &str,
    tags: impl IntoIterator<Item = Tag>,
    time: u64,
) -> Event {
    author
        .sign(event(
            EventBuilder::new()
                .kind(kind)
                .pubkey(author.public_key())
                .tag(Tag::custom("d", [id]))
                .add_tags(tags)
                .created_at(Timestamp::from_secs(time)),
        ))
        .await
}

async fn wait_metadata(current: &mut Live<Option<SimpleGroupMetadata>>, name: &str) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !current
            .snapshot()
            .iter()
            .any(|metadata| metadata.name.as_deref() == Some(name))
        {
            current.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected metadata {name}, got {:?}", current.snapshot()));
}

/// Its EOSE runs after the relay's earlier events have gone through all observation callbacks.
async fn processed(fava: &Fava, relay: RelayUrl, id: EventId) {
    let (sent, mut received) = mpsc::unbounded_channel();
    let barrier = fava
        .subscribe(Filter::new().ids(id))
        .only_on_relays([relay])
        .groupable(false)
        .on_eose(move |_, _| sent.send(()).unwrap())
        .start();
    tokio::time::timeout(Duration::from_secs(5), received.recv())
        .await
        .unwrap()
        .unwrap();
    barrier.stop();
}

#[tokio::test]
async fn metadata_uses_native_newest_order_across_signers_and_follows_live_updates() {
    let transport = MockTransport::new();
    let group = SimpleGroup::new("pizza", ["wss://one.example", "wss://two.example"]).unwrap();
    let one = TestAccount::new("metadata-one");
    let two = TestAccount::new("metadata-two");
    let a100 = state(
        &one,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "A100"])],
        100,
    )
    .await;
    let b200 = state(
        &two,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "B200"])],
        200,
    )
    .await;
    let b200_id = b200.id;
    let other_group = state(
        &two,
        KIND_SIMPLE_GROUP_METADATA,
        "pasta",
        [row(&["name", "Other group"])],
        400,
    )
    .await;
    transport.relay(&group.relays()[0]).store([a100]);
    transport
        .relay(&group.relays()[1])
        .store([b200, other_group]);
    let fava = fava(&transport);
    let mut current = group.metadata(&fava);
    wait_metadata(&mut current, "B200").await;

    let older_late = state(
        &one,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "A150"])],
        150,
    )
    .await;
    transport
        .relay(&group.relays()[0])
        .push(older_late.clone())
        .await;
    processed(&fava, group.relays()[0].clone(), older_late.id).await;
    assert_eq!(
        current
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .name
            .as_deref(),
        Some("B200")
    );

    let newer = state(
        &one,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "A300"])],
        300,
    )
    .await;
    let newer_id = newer.id;
    transport.relay(&group.relays()[0]).push(newer).await;
    wait_metadata(&mut current, "A300").await;

    fava.publish(
        EventBuilder::new()
            .kind(5)
            .tag(Tag::custom("e", [newer_id.to_hex()]))
            .created_at(Timestamp::from_secs(400)),
    )
    .with_session(one.signer())
    .only_on_relays([group.relays()[0].clone()])
    .start()
    .unwrap();
    wait_metadata(&mut current, "B200").await;
    fava.publish(
        EventBuilder::new()
            .kind(5)
            .tag(Tag::custom("e", [b200_id.to_hex()]))
            .created_at(Timestamp::from_secs(500)),
    )
    .with_session(two.signer())
    .only_on_relays([group.relays()[1].clone()])
    .start()
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while current.snapshot().is_some() {
            current.changed().await.unwrap();
        }
    })
    .await
    .expect("removing all selected metadata clears the current value");

    let requests: Vec<_> = transport
        .reqs()
        .into_iter()
        .filter(|(_, _, filters)| {
            filters
                .iter()
                .any(|filter| filter.kinds == Some(BTreeSet::from([KIND_SIMPLE_GROUP_METADATA])))
        })
        .collect();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests
            .iter()
            .map(|(relay, _, _)| relay.clone())
            .collect::<BTreeSet<_>>(),
        group.relays().iter().cloned().collect()
    );
    for (_, _, filters) in requests {
        assert_eq!(filters.len(), 1);
        assert_eq!(
            filters[0].generic_tags[&SingleLetterTag::LOWERCASE_D],
            BTreeSet::from(["pizza".into()])
        );
        assert!(filters[0].authors.is_none());
    }
}

#[tokio::test]
async fn metadata_keeps_the_generic_current_version_when_an_older_same_signer_event_arrives_later()
{
    let transport = MockTransport::new();
    let group = SimpleGroup::new("pizza", ["wss://one.example", "wss://two.example"]).unwrap();
    let signer = TestAccount::new("metadata-shared-signer");
    let newest = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Newer"])],
        200,
    )
    .await;
    transport.relay(&group.relays()[1]).store([newest]);
    let fava = fava(&transport);
    let mut current = group.metadata(&fava);
    wait_metadata(&mut current, "Newer").await;
    let older = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Older late arrival"])],
        100,
    )
    .await;
    transport
        .relay(&group.relays()[0])
        .push(older.clone())
        .await;
    processed(&fava, group.relays()[0].clone(), older.id).await;
    assert_eq!(
        current
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .name
            .as_deref(),
        Some("Newer")
    );
}

#[tokio::test]
async fn metadata_read_starts_immediately_and_last_live_clone_releases_its_request() {
    let transport = MockTransport::new();
    let group = group();
    let relay = transport.relay(&group.relays()[0]);
    relay.stepped(true);
    let fava = fava(&transport);
    let current = group.metadata(&fava);
    assert!(current.snapshot().is_none());
    let mut kept = current.clone();
    drop(current);

    tokio::time::timeout(Duration::from_secs(5), async {
        relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id,
            filters,
        } = relay.next_write().await.finish()
        else {
            panic!("metadata read sends REQ");
        };
        assert_eq!(
            filters[0].kinds,
            Some(BTreeSet::from([KIND_SIMPLE_GROUP_METADATA]))
        );
        let metadata = state(
            &TestAccount::new("metadata-retained"),
            KIND_SIMPLE_GROUP_METADATA,
            "pizza",
            [row(&["name", "Retained"])],
            100,
        )
        .await;
        relay
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: metadata,
            })
            .await;
        wait_metadata(&mut kept, "Retained").await;
        drop(kept);
        let ClientMessage::Close {
            subscription_id: closed,
        } = relay.next_write().await.finish()
        else {
            panic!("dropping the last metadata live closes its request");
        };
        assert_eq!(closed, subscription_id);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn content_subscribe_keeps_each_calls_constraints_and_uses_only_the_handle_relays() {
    let transport = MockTransport::new();
    let group = SimpleGroup::new("pizza", ["wss://one.example", "wss://two.example"]).unwrap();
    let outside = RelayUrl::parse("wss://outside.example").unwrap();
    let author = TestAccount::new("content-author").public_key();
    let fava = fava(&transport);
    let kinds = vec![9, 42];
    let constrained = group
        .content_subscribe(&fava, move |filter| {
            filter
                .kinds(kinds)
                .authors(author)
                .since(Timestamp::from_secs(7))
                .until(Timestamp::from_secs(70))
                .limit(1337)
        })
        .on_relays([outside.clone()])
        .groupable(false);
    let without_constraints = group
        .content_subscribe(&fava, |filter| filter)
        .groupable(false);
    assert!(transport.sent().is_empty());
    assert!(
        group
            .relays()
            .iter()
            .all(|relay| transport.relay(relay).connects() == 0)
    );

    let (completed, mut completions) = mpsc::unbounded_channel();
    let subscriptions: Vec<_> = [constrained, without_constraints]
        .into_iter()
        .map(|builder| {
            let completed = completed.clone();
            builder
                .on_eose(move |_, _| completed.send(()).unwrap())
                .start()
        })
        .collect();
    tokio::time::timeout(Duration::from_secs(5), async {
        for _ in 0..4 {
            completions.recv().await.unwrap();
        }
    })
    .await
    .unwrap();

    let requests = transport.reqs();
    assert_eq!(requests.len(), 4);
    let mut constrained_relays = BTreeSet::new();
    let mut unconstrained_relays = BTreeSet::new();
    for (relay, _, filters) in requests {
        assert_eq!(filters.len(), 1);
        let filter = &filters[0];
        assert_eq!(
            filter.generic_tags[&SingleLetterTag::from_char('h').unwrap()],
            BTreeSet::from(["pizza".into()])
        );
        if filter.kinds.is_some() {
            assert_eq!(filter.kinds, Some(BTreeSet::from([9, 42])));
            assert_eq!(filter.authors, Some(BTreeSet::from([author])));
            assert_eq!(filter.since, Some(Timestamp::from_secs(7)));
            assert_eq!(filter.until, Some(Timestamp::from_secs(70)));
            assert_eq!(filter.limit, Some(1337));
            constrained_relays.insert(relay);
        } else {
            assert!(filter.authors.is_none());
            assert!(filter.since.is_none());
            assert!(filter.until.is_none());
            assert!(filter.limit.is_none());
            unconstrained_relays.insert(relay);
        }
    }
    let selected = group.relays().iter().cloned().collect();
    assert_eq!(constrained_relays, selected);
    assert_eq!(unconstrained_relays, selected);
    assert_eq!(transport.relay(&outside).connects(), 0);
    for subscription in subscriptions {
        subscription.stop();
    }
}

#[tokio::test]
async fn content_subscribe_returns_the_native_lazy_builder_and_stop_releases_its_request() {
    let transport = MockTransport::new();
    let group = group();
    let relay = transport.relay(&group.relays()[0]);
    relay.stepped(true);
    let fava = fava(&transport);
    let builder = group.content_subscribe(&fava, |filter| filter.kinds(9));
    assert_eq!(relay.connects(), 0);
    let subscription = builder.start();
    tokio::time::timeout(Duration::from_secs(5), async {
        relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("starting a group content read issues REQ");
        };
        subscription.stop();
        let ClientMessage::Close {
            subscription_id: closed,
        } = relay.next_write().await.finish()
        else {
            panic!("stopping the native subscription issues CLOSE");
        };
        assert_eq!(closed, subscription_id);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn each_event_request_has_only_the_group_ids_selected_on_that_relay() {
    let transport = MockTransport::new();
    let fava = fava(&transport);
    let red = SimpleGroup::new("red", ["wss://red.example"]).unwrap();
    let blue = SimpleGroup::new("blue", ["wss://blue.example"]).unwrap();
    let shared = SimpleGroup::new("shared", ["wss://red.example", "wss://blue.example"]).unwrap();
    let author = TestAccount::new("event-author").public_key();
    let descriptions = events_in(&fava, [&red, &blue, &shared], |filter| {
        filter.kinds(9).authors(author).limit(20)
    });
    assert!(
        transport.sent().is_empty(),
        "describing a query starts nothing"
    );

    let (finished, mut finishes) = mpsc::unbounded_channel();
    let subscriptions: Vec<_> = descriptions
        .into_iter()
        .map(|(_, builder)| {
            let finished = finished.clone();
            builder
                .on_eose(move |_, relay| finished.send(relay.clone()).unwrap())
                .start()
        })
        .collect();
    tokio::time::timeout(Duration::from_secs(5), async {
        finishes.recv().await.unwrap();
        finishes.recv().await.unwrap();
    })
    .await
    .unwrap();

    let expected = BTreeMap::from([
        (
            red.relays()[0].clone(),
            BTreeSet::from(["red".to_owned(), "shared".to_owned()]),
        ),
        (
            blue.relays()[0].clone(),
            BTreeSet::from(["blue".to_owned(), "shared".to_owned()]),
        ),
    ]);
    let requests = transport.reqs();
    assert_eq!(requests.len(), 2);
    for (relay, _, filters) in requests {
        assert_eq!(filters.len(), 1);
        assert_eq!(filters[0].kinds, Some(BTreeSet::from([9])));
        assert_eq!(filters[0].authors, Some(BTreeSet::from([author])));
        assert_eq!(filters[0].limit, Some(20));
        assert_eq!(
            filters[0].generic_tags[&SingleLetterTag::from_char('h').unwrap()],
            expected[&relay]
        );
    }
    for subscription in subscriptions {
        subscription.stop();
    }
}

#[tokio::test]
async fn group_event_reads_show_intended_publications_only_on_their_relays() {
    let transport = MockTransport::new();
    let group = group();
    let relay_url = group.relays()[0].clone();
    let relay = transport.relay(&relay_url);
    relay.stepped(true);
    let fava = fava(&transport);
    let author = TestAccount::new("chat-author");
    fava.log_in(author.signer());
    let (seen, mut events) = mpsc::unbounded_channel();
    let builder = group.content_subscribe(&fava, |filter| filter.kinds(9));
    let subscription = builder
        .on_change(move |change| {
            for event in &change.added_or_updated {
                seen.send(event.id).unwrap();
            }
        })
        .start();

    tokio::time::timeout(Duration::from_secs(5), async {
        relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("group content reads issue REQ");
        };
        relay.reply(RelayMessage::Eose { subscription_id }).await;
        let fork = SimpleGroup::new("pizza", ["wss://fork.example"]).unwrap();
        let fork_publication = fork
            .publish(
                &fava,
                EventBuilder::new().kind(9).set_content("other community"),
            )
            .start()
            .unwrap();
        let fork_event = fava
            .publication(fork_publication)
            .unwrap()
            .snapshot()
            .record
            .event
            .id;
        let fork_read = fork
            .content_subscribe(&fava, |filter| filter.kinds(9))
            .flat_map(|event| [event.id])
            .start();
        wait_values(&fork_read, BTreeSet::from([fork_event])).await;
        assert!(
            fava.query(simple_group_filter("pizza").kinds(9))
                .only_on_relays([relay_url.clone()])
                .get()
                .is_empty()
        );
        let id = group
            .publish(&fava, EventBuilder::new().kind(9).set_content("hello"))
            .start()
            .unwrap();
        let ClientMessage::Event(event) = relay.next_write().await.finish() else {
            panic!("group publishing issues EVENT");
        };
        // This arrives while the relay's OK is still withheld.
        assert_eq!(events.recv().await.unwrap(), event.id);
        assert_eq!(
            fava.query(simple_group_filter("pizza").kinds(9))
                .only_on_relays([relay_url.clone()])
                .get()
                .iter()
                .map(|event| event.id)
                .collect::<Vec<_>>(),
            vec![event.id]
        );
        assert_eq!(
            fava.query(simple_group_filter("pizza").kinds(9))
                .only_on_relays(fork.relays().to_vec())
                .get()
                .iter()
                .map(|event| event.id)
                .collect::<Vec<_>>(),
            vec![fork_event]
        );
        relay
            .reply(RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            })
            .await;
        let mut publication = fava.publication(id).unwrap();
        while !publication
            .snapshot()
            .record
            .accepted_relays()
            .contains(&relay_url)
        {
            publication.changed().await.unwrap();
        }
        assert_eq!(
            fava.publication(id).unwrap().snapshot().record.event.id,
            event.id
        );
        assert_eq!(
            fava.query(simple_group_filter("pizza").kinds(9))
                .only_on_relays([relay_url.clone()])
                .get()
                .len(),
            1
        );
    })
    .await
    .unwrap();
    subscription.stop();
}

#[tokio::test]
async fn administrators_and_members_retain_the_relay_and_signer_without_nip11() {
    let transport = MockTransport::new();
    let group = SimpleGroup::new("pizza", ["wss://one.example", "wss://two.example"]).unwrap();
    let (one, two) = (TestAccount::new("relay-one"), TestAccount::new("relay-two"));
    let (bob, carol) = (
        TestAccount::new("bob").public_key(),
        TestAccount::new("carol").public_key(),
    );
    let keys = [(&one, bob, "moderator"), (&two, carol, "gardener")];
    for (relay, (signer, user, role)) in group.relays().iter().zip(keys) {
        transport.relay(relay).store([
            state(
                signer,
                KIND_SIMPLE_GROUP_ADMINS,
                "pizza",
                [
                    Tag::custom("p", [user.to_hex(), role.into()]),
                    row(&["p", "unreadable"]),
                ],
                1,
            )
            .await,
            state(
                signer,
                KIND_SIMPLE_GROUP_MEMBERS,
                "pizza",
                [Tag::public_key(user), row(&["p"])],
                1,
            )
            .await,
        ]);
    }
    let fava = fava(&transport);
    let admins = group.admins(&fava);
    let members = group.members(&fava);
    assert!(transport.sent().is_empty());
    for ((relay, query), (signer, user, role)) in admins.into_iter().zip(keys) {
        let started = query.start();
        wait_values(
            &started,
            BTreeSet::from([(
                signer.public_key(),
                SimpleGroupAdmin {
                    pubkey: user,
                    roles: vec![role.into()],
                },
            )]),
        )
        .await;
        assert_eq!(started.requests().snapshot()[0].relay.url(), &relay);
    }
    for ((relay, query), (signer, user, _)) in members.into_iter().zip(keys) {
        let started = query.start();
        wait_values(&started, BTreeSet::from([(signer.public_key(), user)])).await;
        assert_eq!(started.requests().snapshot()[0].relay.url(), &relay);
    }
}

#[tokio::test]
async fn discovery_decodes_groups_on_its_selected_relay() {
    let transport = MockTransport::new();
    let relay = RelayUrl::parse("wss://discovery.example").unwrap();
    let signer = TestAccount::new("relay-state");
    let pizza = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Pizza Lovers"])],
        1,
    )
    .await;
    let pasta = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pasta",
        [row(&["name", "Pasta Lovers"])],
        1,
    )
    .await;
    transport
        .relay(&relay)
        .store([pizza.clone(), pasta.clone()]);
    let fava = fava(&transport);
    let found = simple_groups_on(&fava, relay.clone()).start();
    wait_values(
        &found,
        [pizza, pasta]
            .into_iter()
            .map(|event| {
                (
                    event.pubkey,
                    crate::SimpleGroupMetadata::from_event(&event).unwrap(),
                )
            })
            .collect(),
    )
    .await;
    assert_eq!(found.requests().snapshot()[0].relay.url(), &relay);
}

#[tokio::test]
async fn saved_groups_preserve_attribution_when_authors_come_from_a_nested_query() {
    let transport = MockTransport::new();
    let relay = RelayUrl::parse("wss://saved.example").unwrap();
    let alice = TestAccount::new("saved-alice");
    let bob = TestAccount::new("saved-bob");
    let alice_key_event = alice.note("selected author", 1).await;
    let bob_key_event = bob.note("selected author", 1).await;
    let group = group();
    let alice_list = alice
        .sign(event(
            List::new()
                .add_group(&group)
                .pubkey(alice.public_key())
                .created_at(Timestamp::from_secs(1)),
        ))
        .await;
    let bob_list = bob
        .sign(event(
            List::new()
                .add_group(&group)
                .pubkey(bob.public_key())
                .created_at(Timestamp::from_secs(1)),
        ))
        .await;
    transport.relay(&relay).store([
        alice_key_event.clone(),
        bob_key_event.clone(),
        alice_list,
        bob_list,
    ]);
    let fava = fava(&transport);
    let authors = fava
        .subscribe(Filter::new().ids([alice_key_event.id, bob_key_event.id]))
        .flat_map(|event| [event.pubkey]);
    let saved = simple_groups_saved_by(&fava, authors)
        .only_on_relays([relay.clone()])
        .start();
    wait_values(
        &saved,
        BTreeSet::from([
            (alice.public_key(), group.clone()),
            (bob.public_key(), group.clone()),
        ]),
    )
    .await;

    let updated = alice
        .sign(event(
            List::new()
                .pubkey(alice.public_key())
                .created_at(Timestamp::from_secs(2)),
        ))
        .await;
    transport.relay(&relay).push(updated).await;
    wait_values(&saved, BTreeSet::from([(bob.public_key(), group)])).await;
}
