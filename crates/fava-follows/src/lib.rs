//! Live NIP-02 follow sets.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava::{FilterInput, ObservationChange, Scoped};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventBuilder};
use nostr::prelude::{EventId, Filter, Kind, PublicKey, Tag};

/// The keys named by the current kind-3 contact lists of `authors`.
///
/// The supplied scope owns the contact-list subscription's relay and cache policy. fava2 owns
/// selection and replacement of those events; this function only ignores malformed and unrelated
/// tag rows while mapping the selected records into one key set.
pub fn follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) -> Live<BTreeSet<PublicKey>> {
    let filters = authors.map(|authors| {
        if authors.is_empty() {
            Vec::new()
        } else {
            vec![
                Filter::new()
                    .kind(Kind::ContactList)
                    .authors(authors.iter().copied()),
            ]
        }
    });
    let lists = Arc::new(Mutex::new(BTreeMap::<EventId, Vec<PublicKey>>::new()));
    let revision = Value::new(0_u64);
    let output_lists = Arc::clone(&lists);
    let output = revision.live().map(move |_| {
        output_lists
            .lock()
            .expect("follow lists poisoned")
            .values()
            .flatten()
            .copied()
            .collect()
    });
    let subscription = scope.subscribe(
        FilterInput::live(filters),
        Arc::new(move |change| {
            let changed = {
                let mut lists = lists.lock().expect("follow lists poisoned");
                match change {
                    ObservationChange::AddedOrUpdated(event) => {
                        if let std::collections::btree_map::Entry::Vacant(entry) =
                            lists.entry(event.id)
                        {
                            entry.insert(followed_keys(&event));
                            true
                        } else {
                            false
                        }
                    }
                    ObservationChange::Removed(id) => lists.remove(&id).is_some(),
                }
            };
            if changed {
                revision
                    .set(revision.snapshot().wrapping_add(1))
                    .expect("follow output is open");
            }
        }),
    );
    output.keep_alive(Arc::new(subscription))
}

/// The keys named by `event`'s readable kind-3 `p` rows, in the rows' order, keeping duplicates.
///
/// # Examples
///
/// ```
/// use fava_primitives::Event;
/// use fava_follows::followed_keys;
/// use fava_primitives::EventBuilder;
/// use fava_test_support::TestAccount;
/// use nostr::prelude::{Kind, Tag};
///
/// let alice = TestAccount::new("alice").public_key();
/// let list: Event = EventBuilder::new(Kind::ContactList, "")
///     .tag(Tag::public_key(alice))
///     .finalize(TestAccount::new("author").public_key());
///
/// assert_eq!(followed_keys(&list), vec![alice]);
/// ```
///
/// Any other kind names no contact-list rows, so it has no keys to read:
///
/// ```
/// use fava_primitives::Event;
/// use fava_follows::followed_keys;
/// use fava_primitives::EventBuilder;
/// use fava_test_support::TestAccount;
/// use nostr::prelude::{Kind, Tag};
///
/// let note: Event = EventBuilder::new(Kind::TextNote, "hello")
///     .tag(Tag::public_key(TestAccount::new("alice").public_key()))
///     .finalize(TestAccount::new("author").public_key());
///
/// assert!(followed_keys(&note).is_empty());
/// ```
pub fn followed_keys(event: &Event) -> Vec<PublicKey> {
    if event.kind == Kind::ContactList {
        event.tags.iter().filter_map(followed_key).collect()
    } else {
        Vec::new()
    }
}

/// Builds the kind-3 contact list naming `keys`, derived from `base` if given.
///
/// With no base, this starts a fresh list with no content. With one, it preserves the base
/// event's content and every one of its tags in order — including unreadable `p` rows, hint
/// fields and duplicate unrelated rows — and appends each of `keys` absent from the base's
/// readable keys, once each, at the end. The caller finalizes the returned builder, setting
/// `created_at` first if it wants a time other than now.
///
/// # Examples
///
/// ```
/// use fava_primitives::Event;
/// use fava_follows::{followed_keys, follow};
/// use fava_test_support::TestAccount;
///
/// let alice = TestAccount::new("alice").public_key();
/// let author = TestAccount::new("author").public_key();
/// let built: Event = follow(None, [alice]).finalize(author);
///
/// assert_eq!(followed_keys(&built), vec![alice]);
/// ```
pub fn follow(base: Option<&Event>, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder {
    let (content, tags) = base
        .map(|event| {
            (
                event.content.clone(),
                event.tags.iter().cloned().collect::<Vec<_>>(),
            )
        })
        .unwrap_or_default();
    let mut known: BTreeSet<PublicKey> = tags.iter().filter_map(followed_key).collect();
    let appended = keys
        .into_iter()
        .filter(|key| known.insert(*key))
        .map(Tag::public_key);
    EventBuilder::new(Kind::ContactList, content).tags(tags.into_iter().chain(appended))
}

/// Builds the kind-3 contact list removing `keys` from `base`'s readable `p` rows.
///
/// Every other row — unreadable `p` rows, hints and unrelated rows — and the base's content are
/// preserved in order, including when removing the last key empties the list.
///
/// # Examples
///
/// ```
/// use fava_primitives::Event;
/// use fava_follows::{followed_keys, follow, unfollow};
/// use fava_test_support::TestAccount;
///
/// let alice = TestAccount::new("alice").public_key();
/// let author = TestAccount::new("author").public_key();
/// let base: Event = follow(None, [alice]).finalize(author);
/// let built: Event = unfollow(&base, [alice]).finalize(author);
///
/// assert!(followed_keys(&built).is_empty());
/// ```
pub fn unfollow(base: &Event, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder {
    let removed: BTreeSet<PublicKey> = keys.into_iter().collect();
    let tags = base
        .tags
        .iter()
        .filter(|tag| followed_key(tag).is_none_or(|key| !removed.contains(&key)))
        .cloned();
    EventBuilder::new(Kind::ContactList, base.content.clone()).tags(tags)
}

/// The key named by one readable kind-3 `p` row, shared by `follows`, `followed_keys` and the
/// editing helpers above.
fn followed_key(tag: &Tag) -> Option<PublicKey> {
    let row = tag.as_slice();
    (row.first().is_some_and(|name| name == "p"))
        .then(|| row.get(1))
        .flatten()
        .and_then(|key| PublicKey::from_hex(key).ok())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use fava::{Fava, Scope, Sources, Update};
    use fava_live::Value;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_test_support::TestAccount;
    use nostr::prelude::{RelayUrl, Timestamp};
    use serde_json::Value as JsonValue;
    use tokio::sync::{mpsc, oneshot};

    use super::*;

    #[derive(Clone, Default)]
    struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

    impl PublicationStore for MemoryStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    #[derive(Clone)]
    struct TestTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("test connection refused"))
            })
        }

        fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    async fn list(author: &TestAccount, created_at: u64, keys: &[PublicKey]) -> Event {
        let event = EventBuilder::new(Kind::ContactList, "")
            .tags(keys.iter().map(|key| {
                Tag::parse(["p".to_owned(), key.to_hex()]).expect("a public key is a p tag")
            }))
            .created_at(Timestamp::from_secs(created_at))
            .finalize(author.public_key());
        author.sign(event).await
    }

    #[tokio::test]
    async fn follows_moves_viewers_and_releases_the_empty_request() {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryStore::default(),
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let scope = fava.scoped(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                ..Default::default()
            },
            ..Default::default()
        });
        let first_viewer = TestAccount::new("first-viewer");
        let second_viewer = TestAccount::new("second-viewer");
        let first_follow = TestAccount::new("first-follow").public_key();
        let second_follow = TestAccount::new("second-follow").public_key();
        let viewers = Value::new(BTreeSet::from([first_viewer.public_key()]));
        let following = follows(&scope, viewers.live());
        let mut changed = following.changes();

        let connection = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (writes, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            connection
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                })
                .is_ok()
        );
        let (first_subscription_id, filters) =
            match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Req {
                    subscription_id,
                    filters,
                } => (subscription_id, filters),
                frame => panic!("expected contact-list request, got {frame:?}"),
            };
        assert_eq!(
            filters,
            vec![
                Filter::new()
                    .kind(Kind::ContactList)
                    .author(first_viewer.public_key())
            ]
        );

        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: first_subscription_id.clone(),
                event: list(&first_viewer, 1, &[first_follow]).await,
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([first_follow]));

        viewers
            .set(BTreeSet::from([second_viewer.public_key()]))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(following.snapshot().is_empty());

        let mut second_subscription_id = None;
        let mut first_was_closed = false;
        for _ in 0..2 {
            match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Req {
                    subscription_id,
                    filters,
                } => {
                    assert!(second_subscription_id.is_none());
                    assert_eq!(
                        filters,
                        vec![
                            Filter::new()
                                .kind(Kind::ContactList)
                                .author(second_viewer.public_key())
                        ]
                    );
                    second_subscription_id = Some(subscription_id);
                }
                OutboundFrame::Close { subscription_id } => {
                    assert_eq!(subscription_id, first_subscription_id);
                    first_was_closed = true;
                }
                frame => panic!("expected a contact-list transition, got {frame:?}"),
            }
        }
        assert!(first_was_closed);
        let second_subscription_id = second_subscription_id.unwrap();

        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: second_subscription_id.clone(),
                event: list(&second_viewer, 2, &[second_follow]).await,
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([second_follow]));

        viewers.set(BTreeSet::new()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(following.snapshot().is_empty());
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap(),
            OutboundFrame::Close {
                subscription_id: second_subscription_id,
            }
        );
        tokio::task::yield_now().await;
        assert!(matches!(
            outbound.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty
                | tokio::sync::mpsc::error::TryRecvError::Disconnected)
        ));
    }

    mod editing {
        use fava_primitives::{Event, EventBuilder};
        use fava_test_support::TestAccount;
        use nostr::prelude::{Kind, Tag};

        use super::super::{follow, followed_keys, unfollow};

        fn finalize(builder: EventBuilder) -> Event {
            builder.finalize(TestAccount::new("author").public_key())
        }

        fn list(tags: impl IntoIterator<Item = Tag>, content: &str) -> Event {
            finalize(EventBuilder::new(Kind::ContactList, content).tags(tags))
        }

        fn malformed(row: &str) -> Tag {
            Tag::parse(["p".to_owned(), row.to_owned()]).unwrap()
        }

        fn hinted(key: &nostr::prelude::PublicKey) -> Tag {
            Tag::parse([
                "p".to_owned(),
                key.to_hex(),
                "wss://relay.example".to_owned(),
            ])
            .unwrap()
        }

        fn unknown(value: &str) -> Tag {
            Tag::parse(["x".to_owned(), value.to_owned()]).unwrap()
        }

        #[test]
        fn followed_keys_reads_readable_p_rows_in_order_with_duplicates() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let event = list(
                [
                    Tag::public_key(alice),
                    malformed("not-hex"),
                    unknown("chocolate is nice!"),
                    Tag::public_key(bob),
                    Tag::public_key(alice),
                ],
                "hello",
            );

            assert_eq!(followed_keys(&event), vec![alice, bob, alice]);
        }

        #[test]
        fn followed_keys_ignores_a_non_contact_list_kind() {
            let alice = TestAccount::new("alice").public_key();
            let note =
                finalize(EventBuilder::new(Kind::TextNote, "hi").tag(Tag::public_key(alice)));

            assert!(followed_keys(&note).is_empty());
        }

        #[test]
        fn follow_with_no_base_starts_a_fresh_kind3_list() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();

            let built = finalize(follow(None, [alice, bob]));

            assert_eq!(built.kind, Kind::ContactList);
            assert_eq!(built.content, "");
            assert_eq!(
                built.tags.iter().cloned().collect::<Vec<_>>(),
                vec![Tag::public_key(alice), Tag::public_key(bob)]
            );
        }

        #[test]
        fn follow_leaves_an_already_present_key_untouched() {
            let alice = TestAccount::new("alice").public_key();
            let base = list([Tag::public_key(alice)], "hello");

            let built = finalize(follow(Some(&base), [alice]));

            assert_eq!(
                built.tags.iter().cloned().collect::<Vec<_>>(),
                vec![Tag::public_key(alice)]
            );
            assert_eq!(built.content, "hello");
        }

        #[test]
        fn follow_appends_only_the_absent_keys_once_each_at_the_end() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let base = list([Tag::public_key(alice)], "hello");

            let built = finalize(follow(Some(&base), [alice, bob, bob]));

            assert_eq!(
                built.tags.iter().cloned().collect::<Vec<_>>(),
                vec![Tag::public_key(alice), Tag::public_key(bob)]
            );
        }

        #[test]
        fn follow_preserves_malformed_hinted_and_duplicate_unknown_rows_and_content() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let base_tags = vec![
                malformed("not-hex"),
                hinted(&alice),
                unknown("chocolate is nice!"),
                unknown("chocolate is nice!"),
            ];
            let base = list(base_tags.clone(), "I like fruit");

            let built = finalize(follow(Some(&base), [bob]));

            let mut expected = base_tags;
            expected.push(Tag::public_key(bob));
            assert_eq!(built.tags.iter().cloned().collect::<Vec<_>>(), expected);
            assert_eq!(built.content, "I like fruit");
        }

        #[test]
        fn unfollow_removes_only_readable_matching_rows() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let base = list(
                [
                    malformed("not-hex"),
                    Tag::public_key(alice),
                    unknown("chocolate is nice!"),
                    Tag::public_key(bob),
                ],
                "I like fruit",
            );

            let built = finalize(unfollow(&base, [alice]));

            assert_eq!(
                built.tags.iter().cloned().collect::<Vec<_>>(),
                vec![
                    malformed("not-hex"),
                    unknown("chocolate is nice!"),
                    Tag::public_key(bob),
                ]
            );
            assert_eq!(built.content, "I like fruit");
        }

        #[test]
        fn unfollow_removing_the_last_key_keeps_unrelated_rows_and_order() {
            let alice = TestAccount::new("alice").public_key();
            let base = list(
                [unknown("chocolate is nice!"), Tag::public_key(alice)],
                "I like fruit",
            );

            let built = finalize(unfollow(&base, [alice]));

            assert!(followed_keys(&built).is_empty());
            assert_eq!(
                built.tags.iter().cloned().collect::<Vec<_>>(),
                vec![unknown("chocolate is nice!")]
            );
        }
    }
}
