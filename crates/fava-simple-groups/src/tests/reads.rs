use std::collections::BTreeSet;
use std::fmt::Debug;
use std::time::Duration;

use fava::{Backfill, Fava, Filter, ValueSubscription};
use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_live::Live;
use fava_primitives::{Event, EventId, PublicKey, RelayUrl, SingleLetterTag, Tag, Timestamp};
use fava_relay::{ClientMessage, Connection, RelayMessage, ReqProgress, ReqState};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;
use tokio::sync::mpsc;

use super::{event, fava, group, row};
use crate::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_EDIT_METADATA, KIND_SIMPLE_GROUP_MEMBERS,
    KIND_SIMPLE_GROUP_METADATA, List, SimpleGroup, SimpleGroupAdmin, SimpleGroupAdmins,
    SimpleGroupMembers, SimpleGroupMetadata, SimpleGroupPublish, simple_group_filter,
    simple_groups_on, simple_groups_saved_by,
};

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

async fn wait_until<T: Send + Sync + Debug + 'static>(
    live: &mut Live<T>,
    matches: impl Fn(&T) -> bool,
) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !matches(&live.snapshot()) {
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for condition; got {:?}", live.snapshot()));
}

pub(super) async fn state(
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
    wait_until(current, |snapshot| {
        snapshot
            .as_ref()
            .is_some_and(|metadata| metadata.name.as_deref() == Some(name))
    })
    .await;
}

/// Its EOSE runs after the relay's earlier events have gone through all observation callbacks.
pub(super) async fn processed(fava: &Fava, relay: RelayUrl, id: EventId) {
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

// ---------------------------------------------------------------------------
// Pure decoder unit tests (T006)
// ---------------------------------------------------------------------------

#[test]
fn metadata_from_event_preserves_event_identity_and_rejects_invalid_kind_or_d_tag() {
    let relay_key = TestAccount::new("decode-meta-relay").public_key();
    let valid = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_METADATA)
        .add_tags([
            row(&["d", "pizza"]),
            row(&["name", "Pizza Lovers"]),
            row(&["picture", "https://example.com/pic.png"]),
            row(&["banner", "https://example.com/banner.png"]),
            row(&["about", "Best pizza"]),
            row(&["private"]),
            row(&["restricted"]),
            row(&["hidden"]),
            row(&["closed"]),
            row(&["livekit"]),
            row(&["supported_kinds", "9", "bad", "11"]),
            row(&["parent", "food"]),
            row(&["child", "second"]),
            row(&["child", "first"]),
            row(&["x", "unknown"]),
        ])
        .finalize(relay_key)
        .unwrap();
    let decoded = SimpleGroupMetadata::from_event(&valid).unwrap();
    assert_eq!(decoded.event_id, valid.id);
    assert_eq!(decoded.relay_pubkey, relay_key);
    assert_eq!(decoded.id, "pizza");
    assert_eq!(decoded.name.as_deref(), Some("Pizza Lovers"));
    assert_eq!(
        decoded.picture.as_deref(),
        Some("https://example.com/pic.png")
    );
    assert_eq!(
        decoded.banner.as_deref(),
        Some("https://example.com/banner.png")
    );
    assert_eq!(decoded.about.as_deref(), Some("Best pizza"));
    assert!(
        decoded.private
            && decoded.restricted
            && decoded.hidden
            && decoded.closed
            && decoded.livekit
    );
    assert_eq!(decoded.supported_kinds, Some(vec![9, 11]));
    assert_eq!(decoded.parent.as_deref(), Some("food"));
    assert_eq!(decoded.children, vec!["second", "first"]);
    assert_eq!(decoded.tags, valid.tags.as_slice());

    // Wrong kind -> None
    let wrong_kind = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_ADMINS)
        .tag(row(&["d", "pizza"]))
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupMetadata::from_event(&wrong_kind).is_none());

    // Missing d tag -> None
    let missing_d = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_METADATA)
        .tag(row(&["name", "No ID"]))
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupMetadata::from_event(&missing_d).is_none());

    // Empty d tag -> None
    let empty_d = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_METADATA)
        .tag(row(&["d", ""]))
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupMetadata::from_event(&empty_d).is_none());

    // Valueless d tag -> None
    let valueless_d = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_METADATA)
        .tag(row(&["d"]))
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupMetadata::from_event(&valueless_d).is_none());
}

#[test]
fn admins_from_event_decodes_identity_roles_empty_state_and_rejects_invalid_events() {
    let relay_key = TestAccount::new("decode-admins-relay").public_key();
    let alice = TestAccount::new("decode-admins-alice").public_key();
    let bob = TestAccount::new("decode-admins-bob").public_key();
    let carol = TestAccount::new("decode-admins-carol").public_key();

    let populated = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_ADMINS)
        .add_tags([
            row(&["d", "pizza"]),
            row(&["p"]),
            Tag::custom("p", [alice.to_hex(), String::new()]),
            row(&["p", "not-valid-hex", "admin"]),
            Tag::custom(
                "p",
                [
                    bob.to_hex(),
                    String::new(),
                    "moderator".into(),
                    String::new(),
                    "janitor".into(),
                ],
            ),
            row(&["unknown", "kept-ignored"]),
            Tag::custom("p", [carol.to_hex(), "founder".into(), "admin".into()]),
        ])
        .finalize(relay_key)
        .unwrap();
    let decoded = SimpleGroupAdmins::from_event(&populated).unwrap();
    assert_eq!(
        decoded,
        SimpleGroupAdmins {
            event_id: populated.id,
            relay_pubkey: relay_key,
            admins: vec![
                SimpleGroupAdmin {
                    pubkey: alice,
                    roles: vec![],
                },
                SimpleGroupAdmin {
                    pubkey: bob,
                    roles: vec!["moderator".into(), "janitor".into()],
                },
                SimpleGroupAdmin {
                    pubkey: carol,
                    roles: vec!["founder".into(), "admin".into()],
                },
            ],
        }
    );

    // Zero p rows -> Some with empty admins
    let zero_p = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_ADMINS)
        .tag(row(&["d", "pizza"]))
        .finalize(relay_key)
        .unwrap();
    let decoded_empty = SimpleGroupAdmins::from_event(&zero_p).unwrap();
    assert_eq!(decoded_empty.event_id, zero_p.id);
    assert_eq!(decoded_empty.relay_pubkey, relay_key);
    assert!(decoded_empty.admins.is_empty());

    // Only malformed p rows -> Some with empty admins
    let all_malformed = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_ADMINS)
        .add_tags([row(&["d", "pizza"]), row(&["p"]), row(&["p", "bad"])])
        .finalize(relay_key)
        .unwrap();
    let decoded_malformed = SimpleGroupAdmins::from_event(&all_malformed).unwrap();
    assert_eq!(decoded_malformed.event_id, all_malformed.id);
    assert_eq!(decoded_malformed.relay_pubkey, relay_key);
    assert!(decoded_malformed.admins.is_empty());

    // Wrong kind -> None
    let wrong_kind = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_MEMBERS)
        .add_tags([row(&["d", "pizza"]), Tag::public_key(alice)])
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupAdmins::from_event(&wrong_kind).is_none());

    // Missing d tag -> None
    let missing_d = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_ADMINS)
        .tag(Tag::public_key(alice))
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupAdmins::from_event(&missing_d).is_none());

    // Empty d tag -> None
    let empty_d = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_ADMINS)
        .add_tags([row(&["d", ""]), Tag::public_key(alice)])
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupAdmins::from_event(&empty_d).is_none());
}

#[test]
fn members_from_event_decodes_identity_empty_state_and_rejects_invalid_events() {
    let relay_key = TestAccount::new("decode-members-relay").public_key();
    let alice = TestAccount::new("decode-members-alice").public_key();
    let bob = TestAccount::new("decode-members-bob").public_key();

    let populated = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_MEMBERS)
        .add_tags([
            row(&["d", "pizza"]),
            row(&["p", "unreadable"]),
            Tag::public_key(bob),
            row(&["p"]),
            Tag::public_key(alice),
            Tag::public_key(bob),
        ])
        .finalize(relay_key)
        .unwrap();
    let decoded = SimpleGroupMembers::from_event(&populated).unwrap();
    assert_eq!(
        decoded,
        SimpleGroupMembers {
            event_id: populated.id,
            relay_pubkey: relay_key,
            members: vec![bob, alice, bob],
        }
    );

    // Zero p rows -> Some with empty members
    let zero_p = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_MEMBERS)
        .tag(row(&["d", "pizza"]))
        .finalize(relay_key)
        .unwrap();
    let decoded_empty = SimpleGroupMembers::from_event(&zero_p).unwrap();
    assert_eq!(decoded_empty.event_id, zero_p.id);
    assert_eq!(decoded_empty.relay_pubkey, relay_key);
    assert!(decoded_empty.members.is_empty());

    // Only malformed p rows -> Some with empty members
    let all_malformed = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_MEMBERS)
        .add_tags([row(&["d", "pizza"]), row(&["p"]), row(&["p", "zzzz"])])
        .finalize(relay_key)
        .unwrap();
    let decoded_malformed = SimpleGroupMembers::from_event(&all_malformed).unwrap();
    assert_eq!(decoded_malformed.event_id, all_malformed.id);
    assert_eq!(decoded_malformed.relay_pubkey, relay_key);
    assert!(decoded_malformed.members.is_empty());

    // Wrong kind -> None
    let wrong_kind = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_ADMINS)
        .add_tags([row(&["d", "pizza"]), Tag::public_key(alice)])
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupMembers::from_event(&wrong_kind).is_none());

    // Missing d tag -> None
    let missing_d = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_MEMBERS)
        .tag(Tag::public_key(alice))
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupMembers::from_event(&missing_d).is_none());

    // Empty d tag -> None
    let empty_d = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_MEMBERS)
        .add_tags([row(&["d", ""]), Tag::public_key(alice)])
        .finalize(relay_key)
        .unwrap();
    assert!(SimpleGroupMembers::from_event(&empty_d).is_none());
}

// ---------------------------------------------------------------------------
// Pre-start laziness & lifetime tests (T007)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn state_reads_are_lazy_until_start_and_last_live_clone_releases_request() {
    let transport = MockTransport::new();
    let group = group();
    let relay = transport.relay(&group.relays()[0]);
    relay.stepped(true);
    let fava = fava(&transport);

    let metadata_queries = group.metadata(&fava);
    let admins_queries = group.admins(&fava);
    let members_queries = group.members(&fava);
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(fava.subscriptions_open(), 0);
    assert_eq!(relay.connects(), 0);
    assert!(transport.sent().is_empty());

    drop((admins_queries, members_queries));
    let (_, query) = metadata_queries.into_iter().next().unwrap();
    let current = query.start().live();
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

// ---------------------------------------------------------------------------
// One-shot fail-closed stepped-relay tests (T007)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn one_shot_state_reads_distinguish_populated_empty_and_absent_bypassing_stale_cache() {
    let transport = MockTransport::new();
    let group = group();
    let relay_url = group.relays()[0].clone();
    let signer = TestAccount::new("oneshot-relay");
    let alice = TestAccount::new("oneshot-alice").public_key();
    let bob = TestAccount::new("oneshot-bob").public_key();

    // Pre-populate local cache via an initial non-stepped read so we can later prove skip_cache
    // does not mask an absent state on the relay.
    let stale_meta = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Stale"])],
        50,
    )
    .await;
    let stale_admins = state(
        &signer,
        KIND_SIMPLE_GROUP_ADMINS,
        "pizza",
        [Tag::custom("p", [alice.to_hex(), "admin".into()])],
        50,
    )
    .await;
    let stale_members = state(
        &signer,
        KIND_SIMPLE_GROUP_MEMBERS,
        "pizza",
        [Tag::public_key(alice)],
        50,
    )
    .await;
    transport.relay(&relay_url).store([
        stale_meta.clone(),
        stale_admins.clone(),
        stale_members.clone(),
    ]);
    let fava = fava(&transport);
    {
        let meta_sub = group.metadata(&fava).into_iter().next().unwrap().1.start();
        let admins_sub = group.admins(&fava).into_iter().next().unwrap().1.start();
        let members_sub = group.members(&fava).into_iter().next().unwrap().1.start();
        wait_until(&mut meta_sub.live(), |v| v.is_some()).await;
        wait_until(&mut admins_sub.live(), |v| v.is_some()).await;
        wait_until(&mut members_sub.live(), |v| v.is_some()).await;
        meta_sub.stop();
        admins_sub.stop();
        members_sub.stop();
    }
    // Wait for the relay connection to wind down, then switch to stepped mode.
    transport.relay(&relay_url).disconnect();
    let relay = transport.relay(&relay_url);
    relay.stepped(true);

    // 1. Populated + EOSE for metadata, admins, and members
    let fresh_meta = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Fresh"])],
        100,
    )
    .await;
    let fresh_admins = state(
        &signer,
        KIND_SIMPLE_GROUP_ADMINS,
        "pizza",
        [Tag::custom(
            "p",
            [bob.to_hex(), String::new(), "moderator".into()],
        )],
        100,
    )
    .await;
    let fresh_members = state(
        &signer,
        KIND_SIMPLE_GROUP_MEMBERS,
        "pizza",
        [Tag::public_key(bob)],
        100,
    )
    .await;

    let meta_sub = group
        .metadata(&fava)
        .into_iter()
        .next()
        .unwrap()
        .1
        .skip_cache()
        .close_on_eose()
        .groupable(false)
        .start();
    assert!(meta_sub.live().snapshot().is_none());

    tokio::time::timeout(Duration::from_secs(5), async {
        let session = relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected metadata REQ");
        };
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: fresh_meta.clone(),
            })
            .await;
        session
            .reply(RelayMessage::Eose {
                subscription_id: subscription_id.clone(),
            })
            .await;
        let ClientMessage::Close {
            subscription_id: closed,
        } = relay.next_write().await.finish()
        else {
            panic!("close_on_eose writes CLOSE");
        };
        assert_eq!(closed, subscription_id);
        wait_until(&mut meta_sub.backfill(), |b| *b == Backfill::Complete).await;
        let snap = meta_sub.live().snapshot().as_ref().clone().unwrap();
        assert_eq!(snap.event_id, fresh_meta.id);
        assert_eq!(snap.relay_pubkey, signer.public_key());
        assert_eq!(snap.name.as_deref(), Some("Fresh"));
        meta_sub.stop();

        // Populated admins
        let admins_sub = group
            .admins(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        assert!(admins_sub.live().snapshot().is_none());
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected admins REQ");
        };
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: fresh_admins.clone(),
            })
            .await;
        session
            .reply(RelayMessage::Eose {
                subscription_id: subscription_id.clone(),
            })
            .await;
        let ClientMessage::Close { .. } = relay.next_write().await.finish() else {
            panic!("expected CLOSE after admins EOSE");
        };
        wait_until(&mut admins_sub.backfill(), |b| *b == Backfill::Complete).await;
        let snap = admins_sub.live().snapshot().as_ref().clone().unwrap();
        assert_eq!(snap.event_id, fresh_admins.id);
        assert_eq!(snap.relay_pubkey, signer.public_key());
        assert_eq!(
            snap.admins,
            vec![SimpleGroupAdmin {
                pubkey: bob,
                roles: vec!["moderator".into()],
            }]
        );
        admins_sub.stop();

        // Populated members
        let members_sub = group
            .members(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        assert!(members_sub.live().snapshot().is_none());
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected members REQ");
        };
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: fresh_members.clone(),
            })
            .await;
        session
            .reply(RelayMessage::Eose {
                subscription_id: subscription_id.clone(),
            })
            .await;
        let ClientMessage::Close { .. } = relay.next_write().await.finish() else {
            panic!("expected CLOSE after members EOSE");
        };
        wait_until(&mut members_sub.backfill(), |b| *b == Backfill::Complete).await;
        let snap = members_sub.live().snapshot().as_ref().clone().unwrap();
        assert_eq!(snap.event_id, fresh_members.id);
        assert_eq!(snap.relay_pubkey, signer.public_key());
        assert_eq!(snap.members, vec![bob]);
        members_sub.stop();

        // 2. Present empty state event (zero valid p tags) + EOSE -> Backfill::Complete, Some(empty)
        let empty_admins_ev = state(
            &signer,
            KIND_SIMPLE_GROUP_ADMINS,
            "pizza",
            [row(&["p"])],
            200,
        )
        .await;
        let empty_members_ev = state(&signer, KIND_SIMPLE_GROUP_MEMBERS, "pizza", [], 200).await;

        let empty_admins_sub = group
            .admins(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected empty admins REQ");
        };
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: empty_admins_ev.clone(),
            })
            .await;
        session.reply(RelayMessage::Eose { subscription_id }).await;
        let ClientMessage::Close { .. } = relay.next_write().await.finish() else {
            panic!("expected CLOSE after empty admins EOSE");
        };
        wait_until(&mut empty_admins_sub.backfill(), |b| {
            *b == Backfill::Complete
        })
        .await;
        let snap = empty_admins_sub.live().snapshot().as_ref().clone().unwrap();
        assert_eq!(snap.event_id, empty_admins_ev.id);
        assert_eq!(snap.relay_pubkey, signer.public_key());
        assert!(snap.admins.is_empty());
        empty_admins_sub.stop();

        let empty_members_sub = group
            .members(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected empty members REQ");
        };
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: empty_members_ev.clone(),
            })
            .await;
        session.reply(RelayMessage::Eose { subscription_id }).await;
        let ClientMessage::Close { .. } = relay.next_write().await.finish() else {
            panic!("expected CLOSE after empty members EOSE");
        };
        wait_until(&mut empty_members_sub.backfill(), |b| {
            *b == Backfill::Complete
        })
        .await;
        let snap = empty_members_sub
            .live()
            .snapshot()
            .as_ref()
            .clone()
            .unwrap();
        assert_eq!(snap.event_id, empty_members_ev.id);
        assert_eq!(snap.relay_pubkey, signer.public_key());
        assert!(snap.members.is_empty());
        empty_members_sub.stop();

        // 3. Confirmed absent (EOSE with zero events) despite stale local cache -> Backfill::Complete, None
        let absent_meta = group
            .metadata(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected absent metadata REQ");
        };
        session.reply(RelayMessage::Eose { subscription_id }).await;
        let ClientMessage::Close { .. } = relay.next_write().await.finish() else {
            panic!("expected CLOSE after absent metadata EOSE");
        };
        wait_until(&mut absent_meta.backfill(), |b| *b == Backfill::Complete).await;
        assert!(absent_meta.live().snapshot().is_none());
        absent_meta.stop();

        let absent_admins = group
            .admins(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected absent admins REQ");
        };
        session.reply(RelayMessage::Eose { subscription_id }).await;
        let ClientMessage::Close { .. } = relay.next_write().await.finish() else {
            panic!("expected CLOSE after absent admins EOSE");
        };
        wait_until(&mut absent_admins.backfill(), |b| *b == Backfill::Complete).await;
        assert!(absent_admins.live().snapshot().is_none());
        absent_admins.stop();

        let absent_members = group
            .members(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected absent members REQ");
        };
        session.reply(RelayMessage::Eose { subscription_id }).await;
        let ClientMessage::Close { .. } = relay.next_write().await.finish() else {
            panic!("expected CLOSE after absent members EOSE");
        };
        wait_until(&mut absent_members.backfill(), |b| *b == Backfill::Complete).await;
        assert!(absent_members.live().snapshot().is_none());
        absent_members.stop();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn one_shot_state_reads_fail_closed_on_relay_closed_refusal_and_connection_failure() {
    // Part A: Relay CLOSED refusal across metadata, admins, and members
    {
        let transport = MockTransport::new();
        let group = group();
        let relay = transport.relay(&group.relays()[0]);
        relay.stepped(true);
        let fava = fava(&transport);

        let meta_sub = group
            .metadata(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        let admins_sub = group
            .admins(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();
        let members_sub = group
            .members(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .groupable(false)
            .start();

        tokio::time::timeout(Duration::from_secs(5), async {
            let session = relay.next_connect().await.accept();
            for _ in 0..3 {
                let ClientMessage::Req {
                    subscription_id, ..
                } = relay.next_write().await.finish()
                else {
                    panic!("expected REQ");
                };
                session
                    .reply(RelayMessage::Closed {
                        subscription_id,
                        message: "restricted: members only".into(),
                    })
                    .await;
            }

            let mut meta_progress = meta_sub.requests().snapshot()[0].progress.clone();
            let mut admins_progress = admins_sub.requests().snapshot()[0].progress.clone();
            let mut members_progress = members_sub.requests().snapshot()[0].progress.clone();
            let expected_closed = ReqProgress {
                state: ReqState::Closed("restricted: members only".into()),
                eose: false,
            };
            wait_until(&mut meta_progress, |p| *p == expected_closed).await;
            wait_until(&mut admins_progress, |p| *p == expected_closed).await;
            wait_until(&mut members_progress, |p| *p == expected_closed).await;

            assert_eq!(*meta_sub.backfill().snapshot(), Backfill::Pending);
            assert_eq!(*admins_sub.backfill().snapshot(), Backfill::Pending);
            assert_eq!(*members_sub.backfill().snapshot(), Backfill::Pending);
            assert!(meta_sub.live().snapshot().is_none());
            assert!(admins_sub.live().snapshot().is_none());
            assert!(members_sub.live().snapshot().is_none());
        })
        .await
        .unwrap();
        meta_sub.stop();
        admins_sub.stop();
        members_sub.stop();
    }

    // Part B: Unreachable relay / connection failure
    {
        let transport = MockTransport::new();
        let group = group();
        let relay = transport.relay(&group.relays()[0]);
        relay.stepped(true);
        let fava = fava(&transport);

        let sub = group
            .admins(&fava)
            .into_iter()
            .next()
            .unwrap()
            .1
            .skip_cache()
            .close_on_eose()
            .start();
        let req = sub.requests().snapshot()[0].clone();
        let mut connection = req.relay.connection();
        let mut connect_error = req.relay.connect_error();

        tokio::time::timeout(Duration::from_secs(5), async {
            relay.next_connect().await.refuse();
            wait_until(&mut connection, |c| *c == Connection::Retrying).await;
            wait_until(&mut connect_error, |err| err.is_some()).await;
        })
        .await
        .unwrap();

        assert_eq!(*sub.backfill().snapshot(), Backfill::Pending);
        assert_eq!(
            *req.progress.snapshot(),
            ReqProgress {
                state: ReqState::Pending,
                eose: false,
            }
        );
        assert!(sub.live().snapshot().is_none());
        sub.stop();
    }
}

// ---------------------------------------------------------------------------
// Multi-relay isolation, single-newest cross-signer replacement, deletion
// fallback, duplicate relay order & edit_metadata preservation (T009)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn per_relay_state_reads_isolate_relays_select_single_newest_across_signers_and_fallback_on_delete()
 {
    let transport = MockTransport::new();
    let group = SimpleGroup::new("pizza", ["wss://one.example", "wss://two.example"]).unwrap();
    let relay_one = group.relays()[0].clone();
    let relay_two = group.relays()[1].clone();

    let signer_a = TestAccount::new("relay-one-signer-a");
    let signer_b = TestAccount::new("relay-one-signer-b");
    let signer_c = TestAccount::new("relay-one-signer-c");
    let signer_two = TestAccount::new("relay-two-signer");
    let alice = TestAccount::new("iso-alice").public_key();
    let bob = TestAccount::new("iso-bob").public_key();
    let carol = TestAccount::new("iso-carol").public_key();
    let dave = TestAccount::new("iso-dave").public_key();

    // Relay one starts with signer_a at t=100; relay two starts with signer_two at t=200.
    let one_meta_100 = state(
        &signer_a,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "One-100"])],
        100,
    )
    .await;
    let one_admins_100 = state(
        &signer_a,
        KIND_SIMPLE_GROUP_ADMINS,
        "pizza",
        [Tag::custom("p", [alice.to_hex(), "owner".into()])],
        100,
    )
    .await;
    let one_members_100 = state(
        &signer_a,
        KIND_SIMPLE_GROUP_MEMBERS,
        "pizza",
        [Tag::public_key(alice)],
        100,
    )
    .await;
    let two_meta_200 = state(
        &signer_two,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Two-200"])],
        200,
    )
    .await;
    let two_admins_200 = state(
        &signer_two,
        KIND_SIMPLE_GROUP_ADMINS,
        "pizza",
        [Tag::custom("p", [dave.to_hex(), "gardener".into()])],
        200,
    )
    .await;
    let two_members_200 = state(
        &signer_two,
        KIND_SIMPLE_GROUP_MEMBERS,
        "pizza",
        [Tag::public_key(dave)],
        200,
    )
    .await;
    let other_group_meta = state(
        &signer_two,
        KIND_SIMPLE_GROUP_METADATA,
        "pasta",
        [row(&["name", "Other"])],
        900,
    )
    .await;

    transport.relay(&relay_one).store([
        one_meta_100.clone(),
        one_admins_100.clone(),
        one_members_100.clone(),
    ]);
    transport.relay(&relay_two).store([
        two_meta_200.clone(),
        two_admins_200.clone(),
        two_members_200.clone(),
        other_group_meta,
    ]);

    let fava = fava(&transport);
    let meta_reads = group.metadata(&fava);
    let admins_reads = group.admins(&fava);
    let members_reads = group.members(&fava);

    assert_eq!(
        meta_reads
            .iter()
            .map(|(r, _)| r.clone())
            .collect::<Vec<_>>(),
        vec![relay_one.clone(), relay_two.clone()]
    );
    assert_eq!(
        admins_reads
            .iter()
            .map(|(r, _)| r.clone())
            .collect::<Vec<_>>(),
        vec![relay_one.clone(), relay_two.clone()]
    );
    assert_eq!(
        members_reads
            .iter()
            .map(|(r, _)| r.clone())
            .collect::<Vec<_>>(),
        vec![relay_one.clone(), relay_two.clone()]
    );

    let mut meta_subs = meta_reads.into_iter().map(|(_, q)| q.start());
    let meta_one = meta_subs.next().unwrap();
    let meta_two = meta_subs.next().unwrap();

    let mut admin_subs = admins_reads.into_iter().map(|(_, q)| q.start());
    let admins_one = admin_subs.next().unwrap();
    let admins_two = admin_subs.next().unwrap();

    let mut member_subs = members_reads.into_iter().map(|(_, q)| q.start());
    let members_one = member_subs.next().unwrap();
    let members_two = member_subs.next().unwrap();

    // Relay one and relay two see only their own events (relay two's t=200 does not bleed into relay one).
    wait_metadata(&mut meta_one.live(), "One-100").await;
    wait_metadata(&mut meta_two.live(), "Two-200").await;
    wait_until(&mut admins_one.live(), |v| {
        v.as_ref().is_some_and(|a| {
            a.event_id == one_admins_100.id
                && a.relay_pubkey == signer_a.public_key()
                && a.admins.len() == 1
                && a.admins[0].pubkey == alice
        })
    })
    .await;
    wait_until(&mut admins_two.live(), |v| {
        v.as_ref().is_some_and(|a| {
            a.event_id == two_admins_200.id
                && a.relay_pubkey == signer_two.public_key()
                && a.admins.len() == 1
                && a.admins[0].pubkey == dave
        })
    })
    .await;
    wait_until(&mut members_one.live(), |v| {
        v.as_ref().is_some_and(|m| {
            m.event_id == one_members_100.id
                && m.relay_pubkey == signer_a.public_key()
                && m.members == vec![alice]
        })
    })
    .await;
    wait_until(&mut members_two.live(), |v| {
        v.as_ref().is_some_and(|m| {
            m.event_id == two_members_200.id
                && m.relay_pubkey == signer_two.public_key()
                && m.members == vec![dave]
        })
    })
    .await;

    // Cross-signer newer event at t=300 on relay one replaces signer_a completely (no unioning).
    let one_meta_300 = state(
        &signer_b,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "One-300"])],
        300,
    )
    .await;
    let one_admins_300 = state(
        &signer_b,
        KIND_SIMPLE_GROUP_ADMINS,
        "pizza",
        [Tag::custom("p", [bob.to_hex(), "moderator".into()])],
        300,
    )
    .await;
    let one_members_300 = state(
        &signer_b,
        KIND_SIMPLE_GROUP_MEMBERS,
        "pizza",
        [Tag::public_key(bob)],
        300,
    )
    .await;
    transport.relay(&relay_one).push(one_meta_300.clone()).await;
    transport
        .relay(&relay_one)
        .push(one_admins_300.clone())
        .await;
    transport
        .relay(&relay_one)
        .push(one_members_300.clone())
        .await;

    wait_metadata(&mut meta_one.live(), "One-300").await;
    assert_eq!(
        meta_one
            .live()
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .event_id,
        one_meta_300.id
    );
    assert_eq!(
        meta_one
            .live()
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .relay_pubkey,
        signer_b.public_key()
    );
    wait_until(&mut admins_one.live(), |v| {
        v.as_ref().is_some_and(|a| {
            a.event_id == one_admins_300.id
                && a.relay_pubkey == signer_b.public_key()
                && a.admins
                    == vec![SimpleGroupAdmin {
                        pubkey: bob,
                        roles: vec!["moderator".into()],
                    }]
        })
    })
    .await;
    wait_until(&mut members_one.live(), |v| {
        v.as_ref().is_some_and(|m| {
            m.event_id == one_members_300.id
                && m.relay_pubkey == signer_b.public_key()
                && m.members == vec![bob]
        })
    })
    .await;

    // Older late arrival at t=150 from signer_c does NOT displace t=300 on relay one.
    let one_admins_150 = state(
        &signer_c,
        KIND_SIMPLE_GROUP_ADMINS,
        "pizza",
        [Tag::custom("p", [carol.to_hex(), "helper".into()])],
        150,
    )
    .await;
    transport
        .relay(&relay_one)
        .push(one_admins_150.clone())
        .await;
    processed(&fava, relay_one.clone(), one_admins_150.id).await;
    assert_eq!(
        admins_one
            .live()
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .event_id,
        one_admins_300.id
    );

    // Deleting t=300 on relay one falls back to t=150 (signer_c), then deleting t=150 falls back
    // to t=100 (signer_a), then deleting t=100 transitions relay one to None while relay two stays intact.
    fava.publish(
        EventBuilder::new()
            .kind(5)
            .tag(Tag::custom("e", [one_admins_300.id.to_hex()]))
            .created_at(Timestamp::from_secs(400)),
    )
    .with_session(signer_b.signer())
    .only_on_relays([relay_one.clone()])
    .start()
    .unwrap();
    wait_until(&mut admins_one.live(), |v| {
        v.as_ref().is_some_and(|a| {
            a.event_id == one_admins_150.id
                && a.relay_pubkey == signer_c.public_key()
                && a.admins.len() == 1
                && a.admins[0].pubkey == carol
        })
    })
    .await;

    fava.publish(
        EventBuilder::new()
            .kind(5)
            .tag(Tag::custom("e", [one_admins_150.id.to_hex()]))
            .created_at(Timestamp::from_secs(410)),
    )
    .with_session(signer_c.signer())
    .only_on_relays([relay_one.clone()])
    .start()
    .unwrap();
    wait_until(&mut admins_one.live(), |v| {
        v.as_ref().is_some_and(|a| {
            a.event_id == one_admins_100.id && a.relay_pubkey == signer_a.public_key()
        })
    })
    .await;

    fava.publish(
        EventBuilder::new()
            .kind(5)
            .tag(Tag::custom("e", [one_admins_100.id.to_hex()]))
            .created_at(Timestamp::from_secs(420)),
    )
    .with_session(signer_a.signer())
    .only_on_relays([relay_one.clone()])
    .start()
    .unwrap();
    wait_until(&mut admins_one.live(), |v| v.is_none()).await;

    // Relay two remains completely unaffected by relay one's updates and deletions.
    assert_eq!(
        meta_two
            .live()
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .event_id,
        two_meta_200.id
    );
    assert_eq!(
        admins_two
            .live()
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .event_id,
        two_admins_200.id
    );
    assert_eq!(
        members_two
            .live()
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .event_id,
        two_members_200.id
    );

    // Verify wire filters: each relay received requests covering kind 39000/39001/39002 with
    // #d = ["pizza"] and no authors (REQ grouping may combine kinds on the same relay).
    for kind in [
        KIND_SIMPLE_GROUP_METADATA,
        KIND_SIMPLE_GROUP_ADMINS,
        KIND_SIMPLE_GROUP_MEMBERS,
    ] {
        let matching_relays: BTreeSet<RelayUrl> = transport
            .reqs()
            .into_iter()
            .filter_map(|(relay, _, filters)| {
                let matching: Vec<_> = filters
                    .into_iter()
                    .filter(|filter| {
                        filter
                            .kinds
                            .as_ref()
                            .is_some_and(|kinds| kinds.contains(&kind))
                    })
                    .collect();
                if matching.is_empty() {
                    return None;
                }
                for filter in matching {
                    assert_eq!(
                        filter.generic_tags[&SingleLetterTag::LOWERCASE_D],
                        BTreeSet::from(["pizza".into()])
                    );
                    assert!(filter.authors.is_none());
                }
                Some(relay)
            })
            .collect();
        assert_eq!(
            matching_relays,
            BTreeSet::from([relay_one.clone(), relay_two.clone()])
        );
    }
}

#[tokio::test]
async fn metadata_keeps_the_generic_current_version_when_an_older_same_signer_event_arrives_later()
{
    let transport = MockTransport::new();
    let group = group();
    let relay = group.relays()[0].clone();
    let signer = TestAccount::new("metadata-shared-signer");
    let newest = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Newer"])],
        200,
    )
    .await;
    transport.relay(&relay).store([newest]);
    let fava = fava(&transport);
    let mut current = group
        .metadata(&fava)
        .into_iter()
        .next()
        .unwrap()
        .1
        .start()
        .live();
    wait_metadata(&mut current, "Newer").await;
    let older = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [row(&["name", "Older late arrival"])],
        100,
    )
    .await;
    transport.relay(&relay).push(older.clone()).await;
    processed(&fava, relay, older.id).await;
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

#[test]
fn duplicate_relay_urls_preserve_supplied_order_across_all_state_reads() {
    let transport = MockTransport::new();
    let fava = fava(&transport);
    let group = SimpleGroup::new(
        "pizza",
        ["wss://b.example", "wss://a.example", "wss://b.example"],
    )
    .unwrap();
    let expected = ["wss://b.example", "wss://a.example", "wss://b.example"];

    let meta_urls: Vec<_> = group
        .metadata(&fava)
        .into_iter()
        .map(|(r, _)| r.as_str().to_owned())
        .collect();
    let admin_urls: Vec<_> = group
        .admins(&fava)
        .into_iter()
        .map(|(r, _)| r.as_str().to_owned())
        .collect();
    let member_urls: Vec<_> = group
        .members(&fava)
        .into_iter()
        .map(|(r, _)| r.as_str().to_owned())
        .collect();

    assert_eq!(meta_urls, expected);
    assert_eq!(admin_urls, expected);
    assert_eq!(member_urls, expected);
}

#[tokio::test]
async fn edit_metadata_preserves_raw_tags_from_per_relay_metadata_snapshot() {
    let transport = MockTransport::new();
    let group = group();
    let relay = group.relays()[0].clone();
    let signer = TestAccount::new("edit-meta-relay");
    let ev = state(
        &signer,
        KIND_SIMPLE_GROUP_METADATA,
        "pizza",
        [
            row(&["name", "Original"]),
            row(&["child", "second"]),
            row(&["custom", "preserve-me"]),
            row(&["child", "first"]),
            row(&["private"]),
        ],
        100,
    )
    .await;
    transport.relay(&relay).store([ev.clone()]);
    let fava = fava(&transport);
    let sub = group.metadata(&fava).into_iter().next().unwrap().1.start();
    wait_metadata(&mut sub.live(), "Original").await;
    let snapshot = sub.live().snapshot().as_ref().clone().unwrap();
    assert_eq!(snapshot.event_id, ev.id);
    assert_eq!(snapshot.relay_pubkey, signer.public_key());

    let edited = event(
        group
            .edit_metadata(Some(&snapshot))
            .name(Some("Renamed".into()))
            .private(false),
    );
    assert_eq!(edited.kind, KIND_SIMPLE_GROUP_EDIT_METADATA);
    assert_eq!(
        edited.tags.as_slice(),
        [
            row(&["h", "pizza"]),
            row(&["child", "second"]),
            row(&["custom", "preserve-me"]),
            row(&["child", "first"]),
            row(&["name", "Renamed"]),
            row(&["public"]),
        ]
    );
    sub.stop();
}

// ---------------------------------------------------------------------------
// Ongoing live state monitoring with availability & last-known separation (T017)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn ongoing_live_state_read_separates_catchup_updates_closed_and_reconnect_from_last_known() {
    let transport = MockTransport::new();
    let group = group();
    let relay = transport.relay(&group.relays()[0]);
    relay.stepped(true);
    let fava = fava(&transport);

    let signer = TestAccount::new("live-relay");
    let alice = TestAccount::new("live-alice").public_key();
    let bob = TestAccount::new("live-bob").public_key();

    let (_, query) = group.members(&fava).into_iter().next().unwrap();
    let sub = query.groupable(false).start();
    let mut live = sub.live();
    let req = sub.requests().snapshot()[0].clone();
    let mut progress = req.progress.clone();
    let mut connection = req.relay.connection();
    let mut connect_error = req.relay.connect_error();

    tokio::time::timeout(Duration::from_secs(10), async {
        // 1. Pre-EOSE catch-up: live() is None and progress.eose is false.
        let session = relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected ongoing members REQ");
        };
        wait_until(&mut connection, |c| *c == Connection::Connected).await;
        wait_until(&mut progress, |p| {
            *p == ReqProgress {
                state: ReqState::Active,
                eose: false,
            }
        })
        .await;
        assert!(live.snapshot().is_none());

        // 2. Initial populated snapshot + EOSE.
        let ev1 = state(
            &signer,
            KIND_SIMPLE_GROUP_MEMBERS,
            "pizza",
            [Tag::public_key(alice)],
            100,
        )
        .await;
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: ev1.clone(),
            })
            .await;
        session
            .reply(RelayMessage::Eose {
                subscription_id: subscription_id.clone(),
            })
            .await;
        wait_until(&mut progress, |p| {
            *p == ReqProgress {
                state: ReqState::Active,
                eose: true,
            }
        })
        .await;
        wait_until(&mut live, |v| {
            v.as_ref()
                .is_some_and(|m| m.event_id == ev1.id && m.members == vec![alice])
        })
        .await;

        // 3. Post-EOSE live updates: addition -> removal -> clearing to present empty snapshot.
        let ev2 = state(
            &signer,
            KIND_SIMPLE_GROUP_MEMBERS,
            "pizza",
            [Tag::public_key(alice), Tag::public_key(bob)],
            200,
        )
        .await;
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: ev2.clone(),
            })
            .await;
        wait_until(&mut live, |v| {
            v.as_ref()
                .is_some_and(|m| m.event_id == ev2.id && m.members == vec![alice, bob])
        })
        .await;

        let ev3 = state(
            &signer,
            KIND_SIMPLE_GROUP_MEMBERS,
            "pizza",
            [Tag::public_key(bob)],
            300,
        )
        .await;
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: ev3.clone(),
            })
            .await;
        wait_until(&mut live, |v| {
            v.as_ref()
                .is_some_and(|m| m.event_id == ev3.id && m.members == vec![bob])
        })
        .await;

        let ev4_empty = state(&signer, KIND_SIMPLE_GROUP_MEMBERS, "pizza", [], 400).await;
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: ev4_empty.clone(),
            })
            .await;
        wait_until(&mut live, |v| {
            v.as_ref().is_some_and(|m| {
                m.event_id == ev4_empty.id
                    && m.relay_pubkey == signer.public_key()
                    && m.members.is_empty()
            })
        })
        .await;

        // 4. Deletion of the current event transitions live() to None while progress stays Active + EOSE.
        let deletion = signer
            .sign(event(
                EventBuilder::new()
                    .kind(5)
                    .pubkey(signer.public_key())
                    .tag(Tag::custom("e", [ev4_empty.id.to_hex()]))
                    .created_at(Timestamp::from_secs(450)),
            ))
            .await;
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: deletion,
            })
            .await;
        wait_until(&mut live, |v| v.is_none()).await;
        assert_eq!(
            *progress.snapshot(),
            ReqProgress {
                state: ReqState::Active,
                eose: true,
            }
        );

        // 5. Deliver a fresh snapshot, then relay sends CLOSED <reason>:
        // progress reflects Closed(reason) while live() retains the prior snapshot as last known.
        let ev5 = state(
            &signer,
            KIND_SIMPLE_GROUP_MEMBERS,
            "pizza",
            [Tag::public_key(alice)],
            500,
        )
        .await;
        session
            .reply(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: ev5.clone(),
            })
            .await;
        wait_until(&mut live, |v| {
            v.as_ref()
                .is_some_and(|m| m.event_id == ev5.id && m.members == vec![alice])
        })
        .await;

        session
            .reply(RelayMessage::Closed {
                subscription_id: subscription_id.clone(),
                message: "restricted: roster hidden".into(),
            })
            .await;
        wait_until(&mut progress, |p| {
            *p == ReqProgress {
                state: ReqState::Closed("restricted: roster hidden".into()),
                eose: false,
            }
        })
        .await;
        assert_eq!(live.snapshot().as_ref().as_ref().unwrap().event_id, ev5.id);

        // 6. Disconnect and reconnect: eose stays/resets false, failed dial enters Retrying with
        // connect_error while prior snapshot remains readable as last known; successful reconnect
        // re-enters catch-up and then completes EOSE.
        session.disconnect();
        wait_until(&mut progress, |p| {
            *p == ReqProgress {
                state: ReqState::Pending,
                eose: false,
            }
        })
        .await;
        assert_eq!(live.snapshot().as_ref().as_ref().unwrap().event_id, ev5.id);

        // Refuse first reconnect attempt -> Connection::Retrying + connect_error = Some
        relay.next_connect().await.refuse();
        wait_until(&mut connection, |c| *c == Connection::Retrying).await;
        wait_until(&mut connect_error, |err| err.is_some()).await;
        assert_eq!(live.snapshot().as_ref().as_ref().unwrap().event_id, ev5.id);

        // Prompt immediate retry, accept reconnect -> catch-up ({ Active, eose: false }) -> EOSE ({ Active, eose: true })
        req.relay.check_connection();
        let session2 = relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id: sub_id_2,
            ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected rewritten REQ on reconnect");
        };
        wait_until(&mut connection, |c| *c == Connection::Connected).await;
        wait_until(&mut progress, |p| {
            *p == ReqProgress {
                state: ReqState::Active,
                eose: false,
            }
        })
        .await;
        assert_eq!(live.snapshot().as_ref().as_ref().unwrap().event_id, ev5.id);

        session2
            .reply(RelayMessage::Eose {
                subscription_id: sub_id_2,
            })
            .await;
        wait_until(&mut progress, |p| {
            *p == ReqProgress {
                state: ReqState::Active,
                eose: true,
            }
        })
        .await;
        assert_eq!(live.snapshot().as_ref().as_ref().unwrap().event_id, ev5.id);
    })
    .await
    .unwrap();
    sub.stop();
}

// ---------------------------------------------------------------------------
// Content, attribution, discovery & saved-groups tests
// ---------------------------------------------------------------------------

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
                .unwrap()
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
                .unwrap()
                .iter()
                .map(|event| event.id)
                .collect::<Vec<_>>(),
            vec![event.id]
        );
        assert_eq!(
            fava.query(simple_group_filter("pizza").kinds(9))
                .only_on_relays(fork.relays().to_vec())
                .get()
                .unwrap()
                .iter()
                .map(|event| event.id)
                .collect::<Vec<_>>(),
            vec![fork_event]
        );
        relay
            .reply(RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: String::new(),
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
                .unwrap()
                .len(),
            1
        );
    })
    .await
    .unwrap();
    subscription.stop();
}

#[tokio::test]
async fn administrators_and_members_retain_the_relay_event_id_and_signer_without_nip11() {
    let transport = MockTransport::new();
    let group = SimpleGroup::new("pizza", ["wss://one.example", "wss://two.example"]).unwrap();
    let (one, two) = (TestAccount::new("relay-one"), TestAccount::new("relay-two"));
    let (bob, carol) = (
        TestAccount::new("bob").public_key(),
        TestAccount::new("carol").public_key(),
    );
    let keys = [(&one, bob, "moderator"), (&two, carol, "gardener")];
    let mut expected_admin_ids = Vec::new();
    let mut expected_member_ids = Vec::new();
    for (relay, (signer, user, role)) in group.relays().iter().zip(keys) {
        let admin_ev = state(
            signer,
            KIND_SIMPLE_GROUP_ADMINS,
            "pizza",
            [
                Tag::custom("p", [user.to_hex(), role.into()]),
                row(&["p", "unreadable"]),
            ],
            1,
        )
        .await;
        let member_ev = state(
            signer,
            KIND_SIMPLE_GROUP_MEMBERS,
            "pizza",
            [Tag::public_key(user), row(&["p"])],
            1,
        )
        .await;
        expected_admin_ids.push(admin_ev.id);
        expected_member_ids.push(member_ev.id);
        transport.relay(relay).store([admin_ev, member_ev]);
    }
    let fava = fava(&transport);
    let admins = group.admins(&fava);
    let members = group.members(&fava);
    assert!(transport.sent().is_empty());
    for (((relay, query), (signer, user, role)), ev_id) in
        admins.into_iter().zip(keys).zip(expected_admin_ids)
    {
        let started = query.start();
        let expected = Some(SimpleGroupAdmins {
            event_id: ev_id,
            relay_pubkey: signer.public_key(),
            admins: vec![SimpleGroupAdmin {
                pubkey: user,
                roles: vec![role.into()],
            }],
        });
        wait_until(&mut started.live(), |v| *v == expected).await;
        assert_eq!(started.requests().snapshot()[0].relay.url(), &relay);
    }
    for (((relay, query), (signer, user, _)), ev_id) in
        members.into_iter().zip(keys).zip(expected_member_ids)
    {
        let started = query.start();
        let expected = Some(SimpleGroupMembers {
            event_id: ev_id,
            relay_pubkey: signer.public_key(),
            members: vec![user],
        });
        wait_until(&mut started.live(), |v| *v == expected).await;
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
    let expected: BTreeSet<(PublicKey, SimpleGroupMetadata)> = [pizza.clone(), pasta.clone()]
        .into_iter()
        .map(|event| {
            let metadata = SimpleGroupMetadata::from_event(&event).unwrap();
            assert_eq!(metadata.event_id, event.id);
            assert_eq!(metadata.relay_pubkey, event.pubkey);
            (event.pubkey, metadata)
        })
        .collect();
    wait_values(&found, expected).await;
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

#[tokio::test]
async fn administrator_roles_ignore_empty_strings_and_preserve_order() {
    let transport = MockTransport::new();
    let group = group();
    let signer = TestAccount::new("roles-signer");
    let alice = TestAccount::new("roles-alice").public_key();
    let bob = TestAccount::new("roles-bob").public_key();
    let carol = TestAccount::new("roles-carol").public_key();
    let admins_ev = state(
        &signer,
        KIND_SIMPLE_GROUP_ADMINS,
        "pizza",
        [
            Tag::custom("p", [alice.to_hex(), String::new()]),
            Tag::custom(
                "p",
                [
                    bob.to_hex(),
                    String::new(),
                    "moderator".into(),
                    String::new(),
                ],
            ),
            Tag::custom("p", [carol.to_hex(), "admin".into(), "moderator".into()]),
        ],
        1,
    )
    .await;
    transport
        .relay(&group.relays()[0])
        .store([admins_ev.clone()]);
    let fava = fava(&transport);
    let (_, query) = group.admins(&fava).into_iter().next().unwrap();
    let started = query.start();
    let expected = Some(SimpleGroupAdmins {
        event_id: admins_ev.id,
        relay_pubkey: signer.public_key(),
        admins: vec![
            SimpleGroupAdmin {
                pubkey: alice,
                roles: vec![],
            },
            SimpleGroupAdmin {
                pubkey: bob,
                roles: vec!["moderator".into()],
            },
            SimpleGroupAdmin {
                pubkey: carol,
                roles: vec!["admin".into(), "moderator".into()],
            },
        ],
    });
    wait_until(&mut started.live(), |v| *v == expected).await;
}

// ---------------------------------------------------------------------------
// UniFFI projection unit tests (T028)
// ---------------------------------------------------------------------------

#[cfg(feature = "uniffi")]
mod uniffi_projection_tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::time::Duration;

    use fava::{Backfill, Session};
    use fava_event_builder::EventBuilder;
    use fava_primitives::{RelayUrl, Tag};
    use fava_relay::uniffi::{LiveConnectError, LiveConnection, LiveReqProgress};
    use fava_relay::{ClientMessage, Connection, RelayMessage, ReqProgress, ReqState};
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;
    use tokio::sync::Notify;

    use super::{fava, row, state};
    use crate::uniffi::{
        uniffi_admins_from_event, uniffi_members_from_event, uniffi_metadata_from_event,
    };
    use crate::{
        KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, KIND_SIMPLE_GROUP_METADATA,
        SimpleGroup, SimpleGroupAdmin,
    };

    struct Wakes(Notify);

    impl Wakes {
        fn new() -> Arc<Self> {
            Arc::new(Self(Notify::new()))
        }

        async fn next(&self) {
            tokio::time::timeout(Duration::from_secs(5), self.0.notified())
                .await
                .expect("LiveListener woken in time");
        }
    }

    impl fava_uniffi::LiveListener for Wakes {
        fn changed<'life0, 'async_trait>(
            &'life0 self,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.0.notify_one();
            })
        }
    }

    #[test]
    fn uniffi_snapshot_decoders_and_accessors_project_all_fields() {
        let relay_key = TestAccount::new("uniffi-dec-relay").public_key();
        let alice = TestAccount::new("uniffi-dec-alice").public_key();
        let bob = TestAccount::new("uniffi-dec-bob").public_key();

        let meta_event = Arc::new(
            EventBuilder::new()
                .kind(KIND_SIMPLE_GROUP_METADATA)
                .add_tags([
                    row(&["d", "pizza"]),
                    row(&["name", "Pizza"]),
                    row(&["picture", "https://example.com/pic.png"]),
                    row(&["banner", "https://example.com/banner.png"]),
                    row(&["about", "Slices"]),
                    row(&["private"]),
                    row(&["restricted"]),
                    row(&["hidden"]),
                    row(&["closed"]),
                    row(&["livekit"]),
                    row(&["supported_kinds", "9", "11"]),
                    row(&["parent", "food"]),
                    row(&["child", "crust"]),
                    row(&["x", "custom"]),
                ])
                .finalize(relay_key)
                .unwrap(),
        );
        let meta = uniffi_metadata_from_event(&meta_event).expect("metadata decodes");
        assert_eq!(meta.uniffi_event_id(), meta_event.id);
        assert_eq!(meta.uniffi_relay_pubkey(), relay_key);
        assert_eq!(meta.uniffi_id(), "pizza");
        assert_eq!(meta.uniffi_name().as_deref(), Some("Pizza"));
        assert_eq!(
            meta.uniffi_picture().as_deref(),
            Some("https://example.com/pic.png")
        );
        assert_eq!(
            meta.uniffi_banner().as_deref(),
            Some("https://example.com/banner.png")
        );
        assert_eq!(meta.uniffi_about().as_deref(), Some("Slices"));
        assert!(meta.uniffi_is_private());
        assert!(meta.uniffi_is_restricted());
        assert!(meta.uniffi_is_hidden());
        assert!(meta.uniffi_is_closed());
        assert!(meta.uniffi_is_livekit());
        assert_eq!(meta.uniffi_supported_kinds(), Some(vec![9, 11]));
        assert_eq!(meta.uniffi_parent().as_deref(), Some("food"));
        assert_eq!(meta.uniffi_children(), vec!["crust"]);
        assert!(
            meta.uniffi_tags()
                .contains(&vec!["x".into(), "custom".into()])
        );

        let admins_event = Arc::new(
            EventBuilder::new()
                .kind(KIND_SIMPLE_GROUP_ADMINS)
                .add_tags([
                    row(&["d", "pizza"]),
                    Tag::custom("p", [alice.to_hex(), String::new(), "mod".into()]),
                ])
                .finalize(relay_key)
                .unwrap(),
        );
        let admins = uniffi_admins_from_event(&admins_event).expect("admins decode");
        assert_eq!(admins.uniffi_event_id(), admins_event.id);
        assert_eq!(admins.uniffi_relay_pubkey(), relay_key);
        assert_eq!(
            admins.uniffi_admins(),
            vec![SimpleGroupAdmin {
                pubkey: alice,
                roles: vec!["mod".into()],
            }]
        );
        assert!(uniffi_metadata_from_event(&admins_event).is_none());

        let members_event = Arc::new(
            EventBuilder::new()
                .kind(KIND_SIMPLE_GROUP_MEMBERS)
                .add_tags([row(&["d", "pizza"]), Tag::public_key(bob)])
                .finalize(relay_key)
                .unwrap(),
        );
        let members = uniffi_members_from_event(&members_event).expect("members decode");
        assert_eq!(members.uniffi_event_id(), members_event.id);
        assert_eq!(members.uniffi_relay_pubkey(), relay_key);
        assert_eq!(members.uniffi_members(), vec![bob]);
        assert!(uniffi_admins_from_event(&members_event).is_none());
        assert!(uniffi_members_from_event(&meta_event).is_none());
    }

    #[tokio::test]
    async fn uniffi_per_relay_queries_are_lazy_chain_options_and_push_wakes() {
        let transport = MockTransport::new();
        let relay_a = RelayUrl::parse("wss://a.example").unwrap();
        let relay_b = RelayUrl::parse("wss://b.example").unwrap();
        let mock_a = transport.relay(&relay_a);
        let mock_b = transport.relay(&relay_b);
        mock_a.stepped(true);
        mock_b.stepped(true);

        let fava = Arc::new(fava(&transport));
        let group = SimpleGroup::uniffi_new(
            "pizza".into(),
            vec![relay_a.as_str().into(), relay_b.as_str().into()],
        )
        .unwrap();
        assert_eq!(group.uniffi_id(), "pizza");
        assert_eq!(
            group.uniffi_relays(),
            vec![relay_a.clone(), relay_b.clone()]
        );

        let meta_queries = group.uniffi_metadata(&fava);
        let admin_queries = group.uniffi_admins(&fava);
        let member_queries = group.uniffi_members(&fava);
        assert_eq!(meta_queries.len(), 2);
        assert_eq!(admin_queries.len(), 2);
        assert_eq!(member_queries.len(), 2);
        assert_eq!(meta_queries[0].uniffi_relay(), relay_a);
        assert_eq!(meta_queries[1].uniffi_relay(), relay_b);
        assert_eq!(admin_queries[0].uniffi_relay(), relay_a);
        assert_eq!(member_queries[0].uniffi_relay(), relay_a);

        // Chaining options leaves queries lazy and returns cloned copies without starting anything.
        let reader = Arc::new(Session::ReadOnly(
            TestAccount::new("uniffi-reader").public_key(),
        ));
        let configured_meta = meta_queries[0]
            .uniffi_skip_cache()
            .uniffi_close_on_eose()
            .uniffi_use_relays(true)
            .uniffi_with_session(&reader)
            .uniffi_accepted_staleness(Duration::from_secs(30))
            .uniffi_without_accepted_staleness()
            .uniffi_groupable(false);
        let offline_admins = admin_queries[1]
            .uniffi_use_relays(false)
            .uniffi_close_on_eose();
        let configured_members = member_queries[1]
            .uniffi_skip_cache()
            .uniffi_groupable(false);

        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(fava.subscriptions_open(), 0);
        assert_eq!(mock_a.connects(), 0);
        assert_eq!(mock_b.connects(), 0);

        // use_relays(false) + close_on_eose() completes immediately as Backfill::NoRelays.
        let offline_sub = offline_admins.uniffi_start();
        assert_eq!(offline_sub.uniffi_relay(), relay_b);
        assert_eq!(offline_sub.uniffi_backfill().snapshot(), Backfill::NoRelays);
        assert!(offline_sub.uniffi_requests().snapshot().is_empty());
        assert!(offline_sub.uniffi_live().snapshot().is_none());
        offline_sub.uniffi_stop();

        // Start one-shot metadata read on relay_a and observe via LiveListener push wakes.
        let meta_sub = configured_meta.uniffi_start();
        assert_eq!(meta_sub.uniffi_relay(), relay_a);
        let live_meta = meta_sub.uniffi_live();
        let live_requests = meta_sub.uniffi_requests();
        let live_backfill = meta_sub.uniffi_backfill();
        assert!(live_meta.snapshot().is_none());
        assert_eq!(live_backfill.snapshot(), Backfill::Pending);

        let initial_reqs = live_requests.snapshot();
        assert_eq!(initial_reqs.len(), 1);
        assert_eq!(initial_reqs[0].relay.url(), &relay_a);
        let live_conn = LiveConnection::new(initial_reqs[0].relay.connection());
        let live_err = LiveConnectError::new(initial_reqs[0].relay.connect_error());
        let live_progress = LiveReqProgress::new(initial_reqs[0].progress.clone());
        assert!(live_err.snapshot().is_none());

        let meta_wakes = Wakes::new();
        let req_wakes = Wakes::new();
        let backfill_wakes = Wakes::new();
        let conn_wakes = Wakes::new();
        let progress_wakes = Wakes::new();
        let _meta_listening = live_meta.listen(meta_wakes.clone());
        let _req_listening = live_requests.listen(req_wakes.clone());
        let _backfill_listening = live_backfill.listen(backfill_wakes.clone());
        let _conn_listening = live_conn.listen(conn_wakes.clone());
        let _progress_listening = live_progress.listen(progress_wakes.clone());

        let signer = TestAccount::new("uniffi-relay-signer");
        let alice = TestAccount::new("uniffi-alice").public_key();
        let meta_ev = state(
            &signer,
            KIND_SIMPLE_GROUP_METADATA,
            "pizza",
            [row(&["name", "UniFFI Pizza"]), row(&["private"])],
            100,
        )
        .await;
        let members_ev = state(
            &signer,
            KIND_SIMPLE_GROUP_MEMBERS,
            "pizza",
            [Tag::public_key(alice)],
            100,
        )
        .await;

        tokio::time::timeout(Duration::from_secs(10), async {
            let session = mock_a.next_connect().await.accept();
            while live_conn.snapshot() != Connection::Connected {
                conn_wakes.next().await;
            }
            assert!(live_err.snapshot().is_none());

            let ClientMessage::Req {
                subscription_id, ..
            } = mock_a.next_write().await.finish()
            else {
                panic!("expected metadata REQ");
            };
            while live_progress.snapshot().state != ReqState::Active {
                progress_wakes.next().await;
            }

            session
                .reply(RelayMessage::Event {
                    subscription_id: subscription_id.clone(),
                    event: meta_ev.clone(),
                })
                .await;
            while live_meta.snapshot().is_none() {
                meta_wakes.next().await;
            }
            let snap = live_meta.snapshot().unwrap();
            assert_eq!(snap.uniffi_event_id(), meta_ev.id);
            assert_eq!(snap.uniffi_relay_pubkey(), signer.public_key());
            assert_eq!(snap.uniffi_name().as_deref(), Some("UniFFI Pizza"));
            assert!(snap.uniffi_is_private());

            session
                .reply(RelayMessage::Eose {
                    subscription_id: subscription_id.clone(),
                })
                .await;
            let ClientMessage::Close {
                subscription_id: closed,
            } = mock_a.next_write().await.finish()
            else {
                panic!("expected CLOSE after metadata EOSE");
            };
            assert_eq!(closed, subscription_id);

            while live_backfill.snapshot() != Backfill::Complete {
                backfill_wakes.next().await;
            }
            while !live_requests.snapshot().is_empty() {
                req_wakes.next().await;
            }
            assert_eq!(
                live_progress.snapshot(),
                ReqProgress {
                    state: ReqState::Active,
                    eose: true,
                }
            );
            meta_sub.uniffi_stop();

            // Start ongoing members subscription on relay_b, test CLOSED + close() + stop().
            let members_sub = configured_members.uniffi_start();
            assert_eq!(members_sub.uniffi_relay(), relay_b);
            let live_members = members_sub.uniffi_live();
            let live_member_reqs = members_sub.uniffi_requests();
            assert_eq!(live_member_reqs.snapshot()[0].relay.url(), &relay_b);
            let live_member_progress =
                LiveReqProgress::new(live_member_reqs.snapshot()[0].progress.clone());
            let member_wakes = Wakes::new();
            let member_req_wakes = Wakes::new();
            let member_progress_wakes = Wakes::new();
            let _m1 = live_members.listen(member_wakes.clone());
            let _m2 = live_member_reqs.listen(member_req_wakes.clone());
            let _m3 = live_member_progress.listen(member_progress_wakes.clone());

            let session_b = mock_b.next_connect().await.accept();
            let ClientMessage::Req {
                subscription_id: members_sub_id,
                ..
            } = mock_b.next_write().await.finish()
            else {
                panic!("expected members REQ");
            };
            session_b
                .reply(RelayMessage::Event {
                    subscription_id: members_sub_id.clone(),
                    event: members_ev.clone(),
                })
                .await;
            while live_members.snapshot().is_none() {
                member_wakes.next().await;
            }
            assert_eq!(
                live_members.snapshot().unwrap().uniffi_members(),
                vec![alice]
            );

            session_b
                .reply(RelayMessage::Closed {
                    subscription_id: members_sub_id,
                    message: "restricted: members only".into(),
                })
                .await;
            while !matches!(live_member_progress.snapshot().state, ReqState::Closed(_)) {
                member_progress_wakes.next().await;
            }
            assert_eq!(
                live_member_progress.snapshot().state,
                ReqState::Closed("restricted: members only".into())
            );
            // Prior snapshot remains retained after CLOSED.
            assert_eq!(
                live_members.snapshot().unwrap().uniffi_members(),
                vec![alice]
            );

            // close() drops relay demand while keeping local observation alive; stop() ends both.
            members_sub.uniffi_close();
            while !live_member_reqs.snapshot().is_empty() {
                member_req_wakes.next().await;
            }
            assert_eq!(
                live_members.snapshot().unwrap().uniffi_members(),
                vec![alice]
            );
            members_sub.uniffi_stop();
        })
        .await
        .expect("uniffi stepped relay test completed in time");
    }

    #[tokio::test]
    async fn uniffi_surfaces_relay_connect_error_and_retrying_on_dial_failure() {
        let transport = MockTransport::new();
        let unreachable = RelayUrl::parse("wss://unreachable-uniffi.example").unwrap();
        let mock = transport.relay(&unreachable);
        mock.stepped(true);

        let fava = Arc::new(fava(&transport));
        let group =
            SimpleGroup::uniffi_new("pizza".into(), vec![unreachable.as_str().into()]).unwrap();
        let sub = group.uniffi_admins(&fava)[0]
            .uniffi_skip_cache()
            .uniffi_close_on_eose()
            .uniffi_start();
        let reqs = sub.uniffi_requests().snapshot();
        assert_eq!(reqs.len(), 1);
        let live_conn = LiveConnection::new(reqs[0].relay.connection());
        let live_err = LiveConnectError::new(reqs[0].relay.connect_error());
        let conn_wakes = Wakes::new();
        let err_wakes = Wakes::new();
        let _c = live_conn.listen(conn_wakes.clone());
        let _e = live_err.listen(err_wakes.clone());

        mock.next_connect().await.refuse();
        while live_err.snapshot().is_none() {
            err_wakes.next().await;
        }
        assert!(!live_err.snapshot().unwrap().to_string().is_empty());
        while live_conn.snapshot() != Connection::Retrying {
            conn_wakes.next().await;
        }
        assert_eq!(sub.uniffi_backfill().snapshot(), Backfill::Pending);
        sub.uniffi_stop();
    }
}
