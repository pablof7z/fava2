use std::collections::BTreeSet;
use std::time::Duration;

use fava::{Filter, ValueSubscription};
use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_feed::Feed;
use fava_follows::{FavaFollows, FollowList};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, PublicKey, RelayUrl, SingleLetterTag, Tag, Timestamp};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

use super::reads::{processed, state};
use super::{event, fava, row};
use crate::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, KIND_SIMPLE_GROUP_METADATA, List,
    SimpleGroup, SimpleGroupQueries, simple_groups_admined_by, simple_groups_membered_by,
    simple_groups_saved_by,
};

async fn until<T: Send + Sync + 'static>(mut live: Live<T>, matches: impl Fn(&T) -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if matches(&live.snapshot()) {
                break;
            }
            live.changed().await.expect("composition stays open");
        }
    })
    .await
    .expect("composition did not reach the expected value");
}

async fn values<T>(subscription: &ValueSubscription<T>, expected: BTreeSet<T>)
where
    T: Ord + Clone + Send + Sync + std::fmt::Debug + 'static,
{
    until(subscription.live(), |actual| *actual == expected).await;
}

async fn bookmarks(author: &TestAccount, groups: &[&SimpleGroup], at: u64) -> Event {
    let list = groups
        .iter()
        .fold(List::new(), |list, group| list.add_group(group));
    author
        .sign(event(
            list.pubkey(author.public_key())
                .created_at(Timestamp::from_secs(at)),
        ))
        .await
}

async fn follows(author: &TestAccount, people: &[PublicKey], at: u64) -> Event {
    let list = people
        .iter()
        .fold(FollowList::new(), |list, person| list.follow(*person));
    author
        .sign(event(
            list.pubkey(author.public_key())
                .created_at(Timestamp::from_secs(at)),
        ))
        .await
}

async fn post(author: &TestAccount, groups: &[&str], text: &str, at: u64) -> Event {
    author
        .sign(event(
            EventBuilder::new()
                .kind(9)
                .pubkey(author.public_key())
                .created_at(Timestamp::from_secs(at))
                .set_content(text)
                .add_tags(groups.iter().map(|id| Tag::custom("h", [*id]))),
        ))
        .await
}

fn ids(events: &[std::sync::Arc<Event>]) -> BTreeSet<EventId> {
    events.iter().map(|event| event.id).collect()
}

#[tokio::test]
async fn state_selectors_match_live_people_p_rows_without_requiring_a_state_event_change() {
    let transport = MockTransport::new();
    let host = RelayUrl::parse("wss://roles.example").unwrap();
    let signer = TestAccount::new("relations-host");
    let (x, y, z) = (
        TestAccount::new("relations-x").public_key(),
        TestAccount::new("relations-y").public_key(),
        TestAccount::new("relations-z").public_key(),
    );
    for kind in [KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS] {
        transport.relay(&host).store([
            state(
                &signer,
                kind,
                "pizza",
                [
                    Tag::public_key(x),
                    Tag::public_key(y),
                    Tag::public_key(z),
                    row(&["p", "unreadable"]),
                ],
                1,
            )
            .await,
            state(&signer, kind, "", [Tag::public_key(x)], 1).await,
        ]);
    }
    let fava = fava(&transport);
    let people = Value::new(BTreeSet::from([x]));
    let admins = simple_groups_admined_by(&fava, people.live(), [host.clone()]).start();
    let members = simple_groups_membered_by(&fava, people.live(), [host.clone()]).start();
    let group = SimpleGroup::new("pizza", [host.as_str()]).unwrap();
    values(&admins, BTreeSet::from([(x, group.clone())])).await;
    values(&members, BTreeSet::from([(x, group.clone())])).await;
    people.set(BTreeSet::from([y])).unwrap();
    values(&admins, BTreeSet::from([(y, group.clone())])).await;
    values(&members, BTreeSet::from([(y, group.clone())])).await;

    let from_plain_key = simple_groups_admined_by(&fava, z, [host.clone()]).start();
    values(&from_plain_key, BTreeSet::from([(z, group)])).await;
    let empty = simple_groups_membered_by(&fava, [x], []).start();
    assert!(empty.live().snapshot().is_empty());
    let p_tag = SingleLetterTag::LOWERCASE_P;
    for (relay, _, filters) in transport.reqs() {
        assert_eq!(relay, host);
        assert!(filters.iter().all(|filter| filter.authors.is_none()));
        assert!(
            filters.iter().all(|filter| {
                filter
                    .generic_tags
                    .get(&p_tag)
                    .is_some_and(|keys| !keys.is_empty())
            }),
            "every host state REQ must push #p down to the wire: {filters:?}"
        );
    }

    // Empty people set sends zero wire REQs to group hosts until populated.
    let quiet_transport = MockTransport::new();
    let quiet_fava = super::fava(&quiet_transport);
    let empty_people: Value<BTreeSet<PublicKey>> = Value::new(BTreeSet::new());
    let empty_admins =
        simple_groups_admined_by(&quiet_fava, empty_people.live(), [host.clone()]).start();
    let empty_members =
        simple_groups_membered_by(&quiet_fava, empty_people.live(), [host.clone()]).start();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(
        quiet_transport.reqs().is_empty(),
        "empty people set must emit zero host REQs"
    );
    drop((empty_admins, empty_members));
}

#[tokio::test]
async fn follows_composes_or_lists_and_feeds_with_attribution_unknown_metadata_and_new_hosts() {
    let transport = MockTransport::new();
    let discovery = RelayUrl::parse("wss://discovery.example").unwrap();
    let red_host = RelayUrl::parse("wss://red.example").unwrap();
    let blue_host = RelayUrl::parse("wss://blue.example").unwrap();
    let late_host = RelayUrl::parse("wss://late.example").unwrap();
    let owner = TestAccount::new("composition-owner");
    let other_owner = TestAccount::new("composition-other-owner");
    let alice = TestAccount::new("composition-alice");
    let bob = TestAccount::new("composition-bob");
    let outsider = TestAccount::new("composition-outsider");
    let host = TestAccount::new("composition-host");
    let author = TestAccount::new("composition-post-author");
    let saved = SimpleGroup::new("saved-only", [red_host.as_str()]).unwrap();
    let admined = SimpleGroup::new("admin-only", [blue_host.as_str()]).unwrap();
    let membered = SimpleGroup::new("member-only", [blue_host.as_str()]).unwrap();
    let overlap = SimpleGroup::new("overlap", [red_host.as_str()]).unwrap();
    let late = SimpleGroup::new("late", [late_host.as_str()]).unwrap();
    transport.relay(&discovery).store([
        bookmarks(&alice, &[&saved, &overlap], 1).await,
        bookmarks(&bob, &[&overlap], 1).await,
        follows(&other_owner, &[alice.public_key()], 1).await,
    ]);
    for (relay, kind, group, named) in [
        (
            &blue_host,
            KIND_SIMPLE_GROUP_ADMINS,
            &admined,
            vec![alice.public_key(), outsider.public_key()],
        ),
        (
            &blue_host,
            KIND_SIMPLE_GROUP_MEMBERS,
            &membered,
            vec![bob.public_key(), outsider.public_key()],
        ),
        (
            &red_host,
            KIND_SIMPLE_GROUP_ADMINS,
            &overlap,
            vec![alice.public_key(), bob.public_key()],
        ),
        (
            &red_host,
            KIND_SIMPLE_GROUP_MEMBERS,
            &overlap,
            vec![alice.public_key(), bob.public_key()],
        ),
    ] {
        transport.relay(relay).store([state(
            &host,
            kind,
            group.id(),
            named.into_iter().map(Tag::public_key),
            1,
        )
        .await]);
    }
    let shared_post = post(&author, &[saved.id(), overlap.id()], "shared", 10).await;
    let overlap_post = post(&author, &[overlap.id()], "overlap", 11).await;
    let admin_post = post(&author, &[admined.id()], "admin", 12).await;
    let member_post = post(&author, &[membered.id()], "member", 13).await;
    let late_post = post(&author, &[late.id()], "late", 14).await;
    let wrong_fork = post(&author, &[saved.id()], "different host", 15).await;
    let saved_metadata = state(
        &host,
        KIND_SIMPLE_GROUP_METADATA,
        saved.id(),
        [row(&["name", "Saved room"])],
        20,
    )
    .await;
    let saved_metadata_id = saved_metadata.id;
    transport
        .relay(&red_host)
        .store([shared_post.clone(), overlap_post.clone(), saved_metadata]);
    transport.relay(&blue_host).store([
        admin_post.clone(),
        member_post.clone(),
        wrong_fork.clone(),
    ]);
    transport.relay(&late_host).store([late_post.clone()]);

    let fava = fava(&transport);
    fava.log_in(owner.signer());
    let people = fava.follows(fava.current_pubkey());
    let bookmarked = simple_groups_saved_by(&fava, people.clone());
    let admins =
        simple_groups_admined_by(&fava, people.clone(), [red_host.clone(), blue_host.clone()]);
    let members = simple_groups_membered_by(&fava, people, [red_host.clone(), blue_host.clone()]);
    let listed = bookmarked.clone().union(admins.clone());
    let list = listed
        .with_metadata(&fava)
        .on_relays([discovery.clone()])
        .start();
    let related = bookmarked
        .union(admins)
        .union(members)
        .on_relays([discovery.clone()]);
    let relations = related.clone().start();
    let feed = Feed::new(related.content_subscriptions(&fava, |filter| filter.kinds(9).limit(50)));
    let events = feed.events();
    let relays = feed.relays();
    assert!(events.snapshot().is_empty());
    assert!(list.live().snapshot().is_empty());
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(
        transport
            .reqs()
            .into_iter()
            .all(|(relay, _, _)| relay == discovery),
        "no host REQs may fire before follows becomes non-empty"
    );

    transport
        .relay(&discovery)
        .push(follows(&owner, &[alice.public_key(), bob.public_key()], 1).await)
        .await;
    values(
        &relations,
        BTreeSet::from([
            (alice.public_key(), saved.clone()),
            (alice.public_key(), overlap.clone()),
            (bob.public_key(), overlap.clone()),
            (alice.public_key(), admined.clone()),
            (bob.public_key(), membered.clone()),
        ]),
    )
    .await;
    until(list.live(), |rows| {
        rows.len() == 4
            && rows.iter().any(|(person, group, metadata)| {
                *person == alice.public_key()
                    && group == &saved
                    && metadata.as_ref().is_some_and(|value| {
                        value.event_id == saved_metadata_id
                            && value.relay_pubkey == host.public_key()
                            && value.name.as_deref() == Some("Saved room")
                    })
            })
            && rows
                .iter()
                .filter(|(_, _, metadata)| metadata.is_none())
                .count()
                == 3
    })
    .await;
    until(events.clone(), |events| {
        ids(events)
            == BTreeSet::from([
                shared_post.id,
                overlap_post.id,
                admin_post.id,
                member_post.id,
            ])
    })
    .await;
    assert!(
        events
            .snapshot()
            .iter()
            .all(|event| event.pubkey == author.public_key()),
        "follows selects groups; an unfollowed content author is still admitted"
    );
    assert!(!ids(&events.snapshot()).contains(&wrong_fork.id));

    // Alice leaves the follows list. Bob still contributes overlap, so its source remains.
    transport
        .relay(&discovery)
        .push(follows(&owner, &[bob.public_key()], 2).await)
        .await;
    values(
        &relations,
        BTreeSet::from([
            (bob.public_key(), overlap.clone()),
            (bob.public_key(), membered.clone()),
        ]),
    )
    .await;
    until(events.clone(), |events| {
        ids(events) == BTreeSet::from([shared_post.id, overlap_post.id, member_post.id])
    })
    .await;
    until(list.live(), |rows| {
        rows.len() == 1
            && rows
                .iter()
                .all(|(person, group, _)| *person == bob.public_key() && group == &overlap)
    })
    .await;

    // A bookmark on a previously unknown host joins the same live feed and existing relay view.
    transport
        .relay(&discovery)
        .push(bookmarks(&bob, &[&overlap, &late], 2).await)
        .await;
    until(events.clone(), |events| {
        ids(events)
            == BTreeSet::from([
                shared_post.id,
                overlap_post.id,
                member_post.id,
                late_post.id,
            ])
    })
    .await;
    until(relays, |rows| rows.iter().any(|row| row.relay == late_host)).await;
    until(list.live(), |rows| {
        rows.iter().any(|(person, group, metadata)| {
            *person == bob.public_key() && group == &late && metadata.is_none()
        })
    })
    .await;

    transport
        .relay(&discovery)
        .push(bookmarks(&bob, &[&overlap], 3).await)
        .await;
    until(events.clone(), |events| {
        ids(events) == BTreeSet::from([shared_post.id, overlap_post.id, member_post.id])
    })
    .await;
    transport
        .relay(&discovery)
        .push(follows(&owner, &[], 3).await)
        .await;
    values(&relations, BTreeSet::new()).await;
    until(events.clone(), |events| events.is_empty()).await;
    until(list.live(), |rows| rows.is_empty()).await;
    assert!(
        !fava
            .query(Filter::new().ids(admin_post.id))
            .get()
            .unwrap()
            .is_empty()
    );

    // Changing the active account drives the same follows -> groups graph.
    fava.log_in(other_owner.signer());
    until(events.clone(), |events| {
        ids(events) == BTreeSet::from([shared_post.id, overlap_post.id, admin_post.id])
    })
    .await;

    let h = SingleLetterTag::from_char('h').unwrap();
    let p = SingleLetterTag::LOWERCASE_P;
    let mut saw_host_state_req = false;
    for (relay, _, filters) in transport.reqs() {
        for filter in filters {
            if let Some(groups) = filter.generic_tags.get(&h) {
                assert!(filter.authors.is_none());
                let allowed = if relay == red_host {
                    BTreeSet::from([saved.id().to_owned(), overlap.id().to_owned()])
                } else if relay == blue_host {
                    BTreeSet::from([admined.id().to_owned(), membered.id().to_owned()])
                } else {
                    assert_eq!(relay, late_host);
                    BTreeSet::from([late.id().to_owned()])
                };
                assert!(groups.is_subset(&allowed));
                assert_eq!(filter.limit, Some(50));
            }
            if filter.kinds.as_ref().is_some_and(|kinds| {
                kinds.contains(&KIND_SIMPLE_GROUP_ADMINS)
                    || kinds.contains(&KIND_SIMPLE_GROUP_MEMBERS)
            }) {
                saw_host_state_req = true;
                assert!(relay == red_host || relay == blue_host);
                let pushed = filter
                    .generic_tags
                    .get(&p)
                    .expect("host admin/member REQ must carry #p");
                assert!(!pushed.is_empty());
                assert!(!pushed.contains(&outsider.public_key().to_hex()));
            }
            if filter
                .kinds
                .as_ref()
                .is_some_and(|kinds| kinds.contains(&3) || kinds.contains(&10009))
            {
                assert_eq!(relay, discovery, "a child host must not rescope discovery");
            }
        }
    }
    assert!(saw_host_state_req);
    // A relay processing barrier also shows that the upstream discovery still works after
    // sources have been removed and later recreated.
    processed(&fava, discovery, owner.note("barrier", 30).await.id).await;
}
