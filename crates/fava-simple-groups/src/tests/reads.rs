use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::time::Duration;

use fava::{Filter, ValueSubscription};
use fava_primitives::{Event, RelayUrl, SingleLetterTag, Tag, Timestamp};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;
use tokio::sync::mpsc;

use super::{event, fava, group, row};
use crate::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, KIND_SIMPLE_GROUP_METADATA, List,
    SimpleGroup, SimpleGroupAdmin, SimpleGroupPublish, events_in, simple_group_filter,
    simple_groups_on, simple_groups_saved_by,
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
async fn group_event_reads_wait_for_acceptance_and_exclude_same_id_on_other_relays() {
    let transport = MockTransport::new();
    let group = group();
    let relay_url = group.relays()[0].clone();
    let relay = transport.relay(&relay_url);
    relay.stepped(true);
    let fava = fava(&transport);
    let author = TestAccount::new("chat-author");
    fava.log_in(author.signer());
    let (seen, mut events) = mpsc::unbounded_channel();
    let (_, builder) = events_in(&fava, [&group], |filter| filter.kinds(9))
        .pop()
        .unwrap();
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
        let fork_read = fava
            .subscribe(simple_group_filter("pizza").kinds(9))
            .only_on_relays(fork.relays().to_vec())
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
        assert!(
            fava.query(simple_group_filter("pizza").kinds(9))
                .only_on_relays([relay_url.clone()])
                .get()
                .is_empty()
        );
        relay
            .reply(RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            })
            .await;
        assert_eq!(events.recv().await.unwrap(), event.id);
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
