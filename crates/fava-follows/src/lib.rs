//! Live NIP-02 follow sets.
#![doc = include_str!("../README.md")]

use std::sync::Arc;

use fava::{Fava, Filter, LiveQuery, Signer, Values};
use fava_event_builder::{Draft, EventBuilder};
use fava_nip51::{Error, List};
use fava_primitives::{Event, KIND_CONTACT_LIST, PublicKey, Tag};

/// The keys named by the current kind-3 contact lists of `authors`: the contact lists'
/// subscription [`flat_map`](fava::SubscribeBuilder::flat_map)ped by [`followed_keys`].
///
/// Put it in a filter field and that filter's subscription runs it with its own session and
/// relay settings; [`start`](LiveQuery::start) it to read the set. `follows` chains no relay
/// settings, so routing decides where it asks: with the outbox router installed it reaches the
/// authors' write relays.
///
/// `authors` is anything a [`Filter`]'s `authors` takes: a key, an array, a `Vec` or a set of
/// keys, or a `Live` of keys (a `Live<Option<PublicKey>>`, a `Live<BTreeSet<PublicKey>>`). An empty
/// set matches nothing, so no request goes out for it.
pub fn follows(fava: &Fava, authors: impl Values<PublicKey>) -> LiveQuery<PublicKey> {
    fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(authors))
        .flat_map(followed_keys)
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
/// use fava_primitives::{KIND_CONTACT_LIST, Tag};
///
/// let alice = TestAccount::new("alice").public_key();
/// let list: Event = EventBuilder::new().kind(KIND_CONTACT_LIST)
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
/// use fava_primitives::{KIND_TEXT_NOTE, Tag};
///
/// let note: Event = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello")
///     .tag(Tag::public_key(TestAccount::new("alice").public_key()))
///     .finalize(TestAccount::new("author").public_key()).unwrap();
///
/// assert!(followed_keys(&note).is_empty());
/// ```
pub fn followed_keys(event: &Event) -> Vec<PublicKey> {
    if event.kind == KIND_CONTACT_LIST {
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

    fn draft_ref(&self) -> &EventBuilder {
        self.0.draft_ref()
    }
}

/// The list to edit from an existing contact list: its content and every tag, with the author,
/// creation time, id and signature unset.
impl From<&Event> for FollowList {
    fn from(event: &Event) -> Self {
        Self(List::from(event).kind(KIND_CONTACT_LIST))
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
        Self(List::new().kind(KIND_CONTACT_LIST))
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

    use fava_primitives::{RelayUrl, Timestamp};
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
    use fava_test_support::TestAccount;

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

    struct NoTransport;

    impl Transport for NoTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            Box::pin(async { Err(TransportError::new("no test connection")) })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Err(TransportError::new("no test document")) })
        }
    }

    /// `follows` reads kind 3 through `followed_keys`: only contact lists, only readable rows. The
    /// query machinery (nesting, settings, replacement, teardown) is `fava`'s to test.
    #[tokio::test]
    async fn follows_reads_the_keys_of_kind_3_lists_only() {
        let fava = Fava::new(
            MemoryStore::default(),
            Arc::new(fava_event_store::EventStore::new(
                fava_event_store_memory::MemoryStoreBackend::new(
                    std::num::NonZeroUsize::new(1000).unwrap(),
                ),
            )),
            fava_relay_pools::FavaRelayPools::builder(Arc::new(NoTransport)),
            [],
        )
        .unwrap();
        let alice = TestAccount::new("alice");
        let (bob, carol) = (
            TestAccount::new("bob").public_key(),
            TestAccount::new("carol").public_key(),
        );
        let build = |kind: u16, at: u64, tags: Vec<Tag>| {
            EventBuilder::new()
                .kind(kind)
                .add_tags(tags)
                .created_at(Timestamp::from_secs(at))
                .finalize(alice.public_key())
                .unwrap()
        };
        let contacts = build(
            KIND_CONTACT_LIST,
            1,
            vec![Tag::public_key(bob), Tag::parse(["p", "not-hex"]).unwrap()],
        );
        let mutes = build(10000, 1, vec![Tag::public_key(carol)]);
        for event in [contacts, mutes] {
            fava.publish(Arc::new(alice.sign(event).await))
                .start()
                .unwrap();
        }

        let following = follows(&fava, alice.public_key()).start();
        let live = following.live();
        tokio::time::timeout(Duration::from_secs(3), async {
            while *live.snapshot() != BTreeSet::from([bob]) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the contact list's key joins the set");
    }

    mod editing {
        use std::sync::Arc;

        use fava::Signer;
        use fava_event_builder::{Draft, EventBuilder};
        use fava_primitives::{
            Event, KIND_CONTACT_LIST, KIND_TEXT_NOTE, PublicKey, Tag, Timestamp,
        };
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
                .kind(KIND_CONTACT_LIST)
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
                .kind(KIND_TEXT_NOTE)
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

            assert_eq!(built.kind, KIND_CONTACT_LIST);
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
                .kind(KIND_TEXT_NOTE)
                .finalize(signer().public_key())
                .unwrap();

            assert_eq!(
                finalize(FollowList::from(&note)).await.kind,
                KIND_CONTACT_LIST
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
