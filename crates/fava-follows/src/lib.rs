//! Live NIP-02 follow sets.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava::{Fava, Filter, Signer, Values};
use fava_event_builder::{Draft, EventBuilder};
use fava_live::{Live, Value};
use fava_nip51::{Error, List};
use fava_primitives::{Event, EventId, Kind, PublicKey, Tag};

/// The keys named by the current kind-3 contact lists of `authors`.
///
/// The contact-list subscription takes no relay settings of its own: routing decides where it
/// asks, so with the outbox router installed it reaches the authors' write relays. fava2 owns
/// selection and replacement of those events; this function only ignores malformed and unrelated
/// tag rows while mapping the selected records into one key set.
///
/// `authors` is anything a [`Filter`]'s `authors` takes: a key, an array, a `Vec` or a set of
/// keys, or a `Live` of keys (a `Live<Option<PublicKey>>`, a `Live<BTreeSet<PublicKey>>`). An empty
/// set matches nothing, so no request goes out for it.
pub fn follows(fava: &Fava, authors: impl Values<PublicKey>) -> Live<BTreeSet<PublicKey>> {
    let filter = Filter::new().kinds(Kind::CONTACT_LIST).authors(authors);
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
    let subscription = fava
        .subscribe(&filter)
        .on_change(move |change| {
            let changed = {
                let mut lists = lists.lock().expect("follow lists poisoned");
                let mut changed = false;
                for id in change.removed {
                    changed |= lists.remove(&id).is_some();
                }
                for event in change.added_or_updated {
                    if let std::collections::btree_map::Entry::Vacant(entry) = lists.entry(event.id)
                    {
                        entry.insert(followed_keys(&event));
                        changed = true;
                    }
                }
                changed
            };
            if changed {
                revision
                    .set(revision.snapshot().wrapping_add(1))
                    .expect("follow output is open");
            }
        })
        .start();
    output.keep_alive(Arc::new(subscription))
}

/// The keys named by `event`'s readable kind-3 `p` rows, in the rows' order, keeping duplicates.
///
/// # Examples
///
/// ```
/// use fava_primitives::Event;
/// use fava_follows::followed_keys;
/// use fava_event_builder::{Draft, EventBuilder};
/// use fava_test_support::TestAccount;
/// use fava_primitives::{Kind, Tag};
///
/// let alice = TestAccount::new("alice").public_key();
/// let list: Event = EventBuilder::new().kind(Kind::CONTACT_LIST)
///     .tag(Tag::public_key(alice))
///     .finalize(TestAccount::new("author").public_key()).unwrap();
///
/// assert_eq!(followed_keys(&list), vec![alice]);
/// ```
///
/// Any other kind names no contact-list rows, so it has no keys to read:
///
/// ```
/// use fava_primitives::Event;
/// use fava_follows::followed_keys;
/// use fava_event_builder::{Draft, EventBuilder};
/// use fava_test_support::TestAccount;
/// use fava_primitives::{Kind, Tag};
///
/// let note: Event = EventBuilder::new().kind(Kind::TEXT_NOTE).set_content("hello")
///     .tag(Tag::public_key(TestAccount::new("alice").public_key()))
///     .finalize(TestAccount::new("author").public_key()).unwrap();
///
/// assert!(followed_keys(&note).is_empty());
/// ```
pub fn followed_keys(event: &Event) -> Vec<PublicKey> {
    if event.kind == Kind::CONTACT_LIST {
        event.tags.iter().filter_map(followed_key).collect()
    } else {
        Vec::new()
    }
}

/// A kind-3 contact list being edited: [`fava_nip51::List`] with the follow edits.
///
/// Following and unfollowing change the public `p` rows at once. Every other row and the content
/// are kept in order, including unreadable `p` rows, hints and duplicate unrelated rows. A key
/// matches a row by [`fava_nip51`]'s one rule: the row is `["p", key]` or starts with those two
/// values, so a hinted row matches. [`FollowList::finalize`] builds the unsigned event; publish it
/// with `Fava::publish`.
///
/// A fresh list is the empty one, [`FollowList::new`]; an existing list is edited from
/// `FollowList::from(&event)`, normally the newest `Fava::query` returns. `created_at` and the other
/// event-builder setters work through [`Draft`].
///
/// # Examples
///
/// ```
/// # #[tokio::main]
/// # async fn main() {
/// use fava_follows::{FollowList, followed_keys};
/// use fava_test_support::TestAccount;
///
/// let alice = TestAccount::new("alice").public_key();
/// let author = TestAccount::new("author");
/// let signer: std::sync::Arc<dyn fava::Signer> = author.signer();
/// let list = FollowList::new().follow(alice).finalize(Some(&signer)).await.unwrap();
/// assert_eq!(followed_keys(&list), vec![alice]);
///
/// let list = FollowList::from(&list).unfollow(alice).finalize(Some(&signer)).await.unwrap();
/// assert!(followed_keys(&list).is_empty());
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct FollowList(List);

impl Default for FollowList {
    fn default() -> Self {
        Self::new()
    }
}

impl Draft for FollowList {
    fn draft(&mut self) -> &mut EventBuilder {
        self.0.draft()
    }
}

/// The list to edit from an existing contact list: its content and every tag, with the author,
/// creation time, id and signature unset.
impl From<&Event> for FollowList {
    fn from(event: &Event) -> Self {
        Self(List::from(event).kind(Kind::CONTACT_LIST))
    }
}

impl From<Event> for FollowList {
    fn from(event: Event) -> Self {
        Self::from(&event)
    }
}

impl FollowList {
    /// An empty contact list.
    pub fn new() -> Self {
        Self(List::new().kind(Kind::CONTACT_LIST))
    }

    /// Appends `["p", key]` at the end unless the list already has a row for `key`.
    pub fn follow(self, key: PublicKey) -> Self {
        Self(self.0.add_item(Tag::public_key(key), false))
    }

    /// Removes every `p` row for `key`, hinted ones included.
    pub fn unfollow(self, key: PublicKey) -> Self {
        Self(self.0.remove_item(Tag::public_key(key), false))
    }

    /// Builds the unsigned kind-3 event, authored by the signer's public key (a `pubkey` set on
    /// the list wins). Pass the logged-in signer as it comes; kind 3 is never encrypted, so the
    /// signer only gives the author.
    pub async fn finalize(&self, signer: Option<&Arc<dyn Signer>>) -> Result<Event, Error> {
        self.0.finalize(signer).await
    }
}

/// The key named by one readable kind-3 `p` row, shared by `follows` and `followed_keys`. The
/// key is lowercase hex, as NIP-01 writes it, which is the text `FollowList` compares.
fn followed_key(tag: &Tag) -> Option<PublicKey> {
    let row = tag.as_slice();
    (row.first().is_some_and(|name| name == "p"))
        .then(|| row.get(1))
        .flatten()
        .and_then(|key| PublicKey::from_hex(key).ok())
        .filter(|key| row[1] == key.to_hex())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use fava_live::Value;
    use fava_primitives::{FilterSnapshot, RelayUrl, Timestamp};
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::{
        BoxFuture, ClientMessage, RelayMessage, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_router_app::AppRouter;
    use fava_routing::Routers;
    use fava_test_support::TestAccount;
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

    struct TestWriter(mpsc::UnboundedSender<ClientMessage>);

    impl TransportWriter for TestWriter {
        fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(message);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    async fn list(author: &TestAccount, created_at: u64, keys: &[PublicKey]) -> Event {
        let event = EventBuilder::new()
            .kind(Kind::CONTACT_LIST)
            .add_tags(keys.iter().map(|key| {
                Tag::parse(["p".to_owned(), key.to_hex()]).expect("a public key is a p tag")
            }))
            .created_at(Timestamp::from_secs(created_at))
            .finalize(author.public_key())
            .unwrap();
        author.sign(event).await
    }

    #[tokio::test]
    async fn follows_moves_viewers_and_requests_nothing_for_an_empty_set() {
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
        fava.routing()
            .install(Routers::new().with(AppRouter::new([relay])));
        let first_viewer = TestAccount::new("first-viewer");
        let second_viewer = TestAccount::new("second-viewer");
        let first_follow = TestAccount::new("first-follow").public_key();
        let second_follow = TestAccount::new("second-follow").public_key();
        let viewers = Value::new(BTreeSet::from([first_viewer.public_key()]));
        let following = follows(&fava, viewers.live());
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
                ClientMessage::Req {
                    subscription_id,
                    filters,
                } => (subscription_id, filters),
                message => panic!("expected contact-list request, got {message:?}"),
            };
        assert_eq!(
            filters,
            vec![
                FilterSnapshot::new()
                    .kind(Kind::CONTACT_LIST)
                    .author(first_viewer.public_key())
            ]
        );

        incoming
            .send(Ok(RelayMessage::Event {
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

        // Relay message lifecycle (CLOSE of the superseded REQ) is fava-relay's; only the filters
        // `follows` hands over are asserted.
        let second_subscription_id = loop {
            if let ClientMessage::Req {
                subscription_id,
                filters,
            } = tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                assert_eq!(
                    filters,
                    vec![
                        FilterSnapshot::new()
                            .kind(Kind::CONTACT_LIST)
                            .author(second_viewer.public_key())
                    ]
                );
                break subscription_id;
            }
        };

        incoming
            .send(Ok(RelayMessage::Event {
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
        // An empty author set requests zero filters: no REQ goes out for it.
        tokio::task::yield_now().await;
        while let Ok(message) = outbound.try_recv() {
            assert!(
                !matches!(message, ClientMessage::Req { .. }),
                "an empty author set sent {message:?}"
            );
        }
    }

    /// Protocols A29: a newer kind 3 for the same author, made in another app and arriving from a
    /// relay, replaces the older list and moves the follow set. The author is a plain key.
    #[tokio::test]
    async fn a_newer_list_from_a_relay_moves_the_follow_set() {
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
        fava.routing()
            .install(Routers::new().with(AppRouter::new([relay])));
        let alice = TestAccount::new("alice");
        let inside = TestAccount::new("inside").public_key();
        let outside = TestAccount::new("outside").public_key();
        let following = follows(&fava, alice.public_key());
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
        let subscription_id = match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            message => panic!("expected contact-list request, got {message:?}"),
        };

        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: list(&alice, 1, &[inside]).await,
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([inside]));

        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id,
                event: list(&alice, 2, &[inside, outside]).await,
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changed.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([inside, outside]));
    }

    mod editing {
        use std::sync::Arc;

        use fava::Signer;
        use fava_event_builder::{Draft, EventBuilder};
        use fava_primitives::{Event, Kind, PublicKey, Tag, Timestamp};
        use fava_test_support::TestAccount;

        use super::super::{FollowList, followed_keys};

        fn signer() -> Arc<dyn Signer> {
            TestAccount::new("author").signer()
        }

        async fn finalize(list: FollowList) -> Event {
            list.finalize(Some(&signer())).await.unwrap()
        }

        fn base(tags: impl IntoIterator<Item = Tag>, content: &str) -> Event {
            EventBuilder::new()
                .kind(Kind::CONTACT_LIST)
                .set_content(content)
                .add_tags(tags)
                .finalize(signer().public_key())
                .unwrap()
        }

        fn rows(event: &Event) -> Vec<Tag> {
            event.tags.iter().cloned().collect()
        }

        fn row(values: &[&str]) -> Tag {
            Tag::parse(values.iter().map(|value| (*value).to_owned())).unwrap()
        }

        fn hinted(key: &PublicKey) -> Tag {
            row(&["p", &key.to_hex(), "wss://relay.example"])
        }

        #[test]
        fn followed_keys_reads_readable_p_rows_in_order_with_duplicates() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let event = base(
                [
                    Tag::public_key(alice),
                    row(&["p", "not-hex"]),
                    row(&["x", "chocolate is nice!"]),
                    Tag::public_key(bob),
                    Tag::public_key(alice),
                ],
                "hello",
            );

            assert_eq!(followed_keys(&event), vec![alice, bob, alice]);
        }

        #[test]
        fn followed_keys_ignores_uppercase_hex_rows() {
            let alice = TestAccount::new("alice").public_key();
            let event = base([row(&["p", &alice.to_hex().to_uppercase()])], "");

            assert!(followed_keys(&event).is_empty());
        }

        #[test]
        fn followed_keys_ignores_a_non_contact_list_kind() {
            let alice = TestAccount::new("alice").public_key();
            let note = EventBuilder::new()
                .kind(Kind::TEXT_NOTE)
                .set_content("hi")
                .tag(Tag::public_key(alice))
                .finalize(signer().public_key())
                .unwrap();

            assert!(followed_keys(&note).is_empty());
        }

        #[tokio::test]
        async fn a_new_list_is_a_kind3_list_authored_by_the_signer() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();

            let built = finalize(FollowList::new().follow(alice).follow(bob)).await;

            assert_eq!(built.kind, Kind::CONTACT_LIST);
            assert_eq!(built.pubkey, signer().public_key());
            assert_eq!(built.content, "");
            assert_eq!(
                rows(&built),
                vec![Tag::public_key(alice), Tag::public_key(bob)]
            );
        }

        #[tokio::test]
        async fn a_list_from_another_kind_becomes_kind3() {
            let note = EventBuilder::new()
                .kind(Kind::TEXT_NOTE)
                .finalize(signer().public_key())
                .unwrap();

            assert_eq!(
                finalize(FollowList::from(&note)).await.kind,
                Kind::CONTACT_LIST
            );
        }

        #[tokio::test]
        async fn follow_leaves_an_already_present_key_untouched() {
            let alice = TestAccount::new("alice").public_key();
            let event = base([hinted(&alice)], "hello");

            let built = finalize(FollowList::from(&event).follow(alice)).await;

            assert_eq!(rows(&built), vec![hinted(&alice)]);
            assert_eq!(built.content, "hello");
        }

        #[tokio::test]
        async fn follow_appends_only_the_absent_keys_once_each_at_the_end() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let event = base([Tag::public_key(alice)], "hello");

            let built = finalize(
                FollowList::from(&event)
                    .follow(alice)
                    .follow(bob)
                    .follow(bob),
            )
            .await;

            assert_eq!(
                rows(&built),
                vec![Tag::public_key(alice), Tag::public_key(bob)]
            );
        }

        #[tokio::test]
        async fn follow_keeps_unreadable_hinted_and_duplicate_unrelated_rows_and_content() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let tags = vec![
                row(&["p", "not-hex"]),
                hinted(&alice),
                row(&["x", "chocolate is nice!"]),
                row(&["x", "chocolate is nice!"]),
            ];
            let event = base(tags.clone(), "I like fruit");

            let built = finalize(FollowList::from(&event).follow(bob)).await;

            let mut expected = tags;
            expected.push(Tag::public_key(bob));
            assert_eq!(rows(&built), expected);
            assert_eq!(built.content, "I like fruit");
        }

        #[tokio::test]
        async fn unfollow_removes_every_row_for_the_key_and_keeps_the_rest() {
            let alice = TestAccount::new("alice").public_key();
            let bob = TestAccount::new("bob").public_key();
            let event = base(
                [
                    row(&["p", "not-hex"]),
                    Tag::public_key(alice),
                    row(&["x", "chocolate is nice!"]),
                    hinted(&alice),
                    Tag::public_key(bob),
                ],
                "I like fruit",
            );

            let built = finalize(FollowList::from(&event).unfollow(alice)).await;

            assert_eq!(
                rows(&built),
                vec![
                    row(&["p", "not-hex"]),
                    row(&["x", "chocolate is nice!"]),
                    Tag::public_key(bob),
                ]
            );
            assert_eq!(built.content, "I like fruit");
        }

        #[tokio::test]
        async fn unfollowing_the_last_key_keeps_unrelated_rows_and_order() {
            let alice = TestAccount::new("alice").public_key();
            let event = base(
                [row(&["x", "chocolate is nice!"]), Tag::public_key(alice)],
                "I like fruit",
            );

            let built = finalize(FollowList::from(&event).unfollow(alice)).await;

            assert!(followed_keys(&built).is_empty());
            assert_eq!(rows(&built), vec![row(&["x", "chocolate is nice!"])]);
        }

        #[tokio::test]
        async fn a_list_takes_the_event_builder_setters() {
            let built = finalize(FollowList::new().created_at(Timestamp::from_secs(7))).await;

            assert_eq!(built.created_at, Timestamp::from_secs(7));
        }

        #[tokio::test]
        async fn a_bare_p_row_does_not_stop_a_follow() {
            let alice = TestAccount::new("alice").public_key();
            let event = base([row(&["p"])], "");

            let built = finalize(FollowList::from(&event).follow(alice)).await;

            assert_eq!(rows(&built), vec![row(&["p"]), Tag::public_key(alice)]);
        }
    }
}
