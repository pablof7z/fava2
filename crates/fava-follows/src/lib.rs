//! NIP-02 follow lists as live values, and lossless edits of a list.

use std::collections::BTreeSet;

use fava::{Fava, LiveFilter, Match, SubscribeError, Subscription};
use fava_event_store::EventStore;
use fava_live::Live;
use fava_publications::PublicationStore;
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, Tag, Tags};

/// The current NIP-02 follow list of each of `authors`, including one the
/// app published but has not signed yet.
pub fn follow_lists<P: PublicationStore, S: EventStore>(
    fava: &Fava<P, S>,
    authors: Live<BTreeSet<PublicKey>>,
) -> Result<Subscription, SubscribeError> {
    fava.subscribe(LiveFilter::from(Filter::new().kind(Kind::ContactList)).authors(authors))
}

/// The keys `authors` follow, following every change of their lists and of
/// `authors`. Malformed `p` rows and unrelated tags are ignored.
pub fn follows<P: PublicationStore, S: EventStore>(
    fava: &Fava<P, S>,
    authors: Live<BTreeSet<PublicKey>>,
) -> Result<Live<BTreeSet<PublicKey>>, SubscribeError> {
    Ok(follow_lists(fava, authors)?.flat_map(|list| keys(list.kind(), list.tags())))
}

/// Decodes readable NIP-02 follow keys from a contact-list event.
///
/// Malformed `p` rows and unrelated tags are ignored. Events of every other
/// kind return no keys, so ordinary `p` mentions never become follows.
pub fn followed_keys(event: &Event) -> Vec<PublicKey> {
    keys(event.kind, &event.tags)
}

fn keys(kind: Kind, tags: &Tags) -> Vec<PublicKey> {
    if kind == Kind::ContactList {
        tags.iter().filter_map(followed_key).collect()
    } else {
        Vec::new()
    }
}

/// Adds each key to a follow list, signed or not.
///
/// Existing readable `p` entries are compared semantically. Every other tag,
/// including malformed `p` rows, and the original content survive unchanged.
/// The returned builder has no timestamp; publishing sets it.
pub fn follow(base: &Match, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder {
    let mut builder = edit_builder(base);
    for key in keys {
        if builder
            .tags
            .iter()
            .any(|tag| followed_key(tag) == Some(key))
        {
            continue;
        }
        builder = builder.tag(key_tag(key));
    }
    builder
}

/// Removes the supplied keys from a follow list, signed or not.
///
/// Only readable matching `p` rows are removed. Unknown tags, malformed rows,
/// ordering among surviving tags and content are retained exactly. The returned
/// builder has no timestamp; publishing sets it.
pub fn unfollow(base: &Match, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder {
    let keys: BTreeSet<_> = keys.into_iter().collect();
    let mut builder = edit_builder(base);
    builder.tags = builder
        .tags
        .into_iter()
        .filter(|tag| !followed_key(tag).is_some_and(|key| keys.contains(&key)))
        .collect();
    builder
}

fn followed_key(tag: &Tag) -> Option<PublicKey> {
    let row = tag.as_slice();
    (row.first().is_some_and(|name| name == "p"))
        .then(|| row.get(1))
        .flatten()
        .and_then(|key| PublicKey::from_hex(key).ok())
}

fn key_tag(key: PublicKey) -> Tag {
    Tag::parse(["p".to_owned(), key.to_hex()]).expect("a public key forms a valid p tag")
}

fn edit_builder(base: &Match) -> EventBuilder {
    EventBuilder::new(base.kind(), base.content().to_owned()).tags(base.tags().clone())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
    use fava_event_model::{Delivery, EventRecord, Source};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events::Events;
    use fava_live::Value;
    use fava_publications::{MemoryPublicationStore, Publications};
    use nostr::prelude::{FinalizeEvent, Keys, Timestamp, UnsignedEvent};

    use super::*;

    type App = Fava<MemoryPublicationStore, SqliteEventStore>;
    static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

    struct Offline(Keys);

    impl Signer for Offline {
        fn public_key(&self) -> PublicKey {
            self.0.public_key()
        }
        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Unavailable
        }
        fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
            Err(SignerError::new("offline"))
        }
    }

    fn app() -> (App, Accounts, Events<SqliteEventStore>) {
        let accounts = Accounts::new();
        let path = std::env::temp_dir().join(format!(
            "fava-follows-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        let events = Events::new(SqliteEventStore::create(path, Default::default()).unwrap());
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let fava = Fava::new(accounts.clone(), events.clone(), publications);
        (fava, accounts, events)
    }

    fn accept(events: &Events<SqliteEventStore>, event: Event) {
        events
            .accept(&[Delivery {
                event: Arc::new(event),
                source: Source::Local,
                searches: Default::default(),
            }])
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
    }

    fn list(keys: &Keys, time: u64, follows: &[PublicKey]) -> Event {
        EventBuilder::new(Kind::ContactList, "contacts")
            .tags(follows.iter().map(|key| key_tag(*key)))
            .tag(Tag::parse(["p", "unreadable"]).unwrap())
            .custom_created_at(Timestamp::from_secs(time))
            .finalize(keys)
            .unwrap()
    }

    async fn wait_until(follows: &Live<BTreeSet<PublicKey>>, expected: &[PublicKey]) {
        let expected: BTreeSet<_> = expected.iter().copied().collect();
        tokio::time::timeout(Duration::from_secs(1), async {
            while *follows.snapshot() != expected {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the follow set did not follow the change");
    }

    #[tokio::test]
    async fn following_and_unfollowing_change_the_set() {
        let (fava, _, events) = app();
        let alice = Keys::generate();
        let (bob, carol) = (Keys::generate().public_key(), Keys::generate().public_key());
        accept(&events, list(&alice, 1, &[bob]));
        let following = follows(&fava, Live::fixed(BTreeSet::from([alice.public_key()]))).unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([bob]));

        accept(&events, list(&alice, 2, &[bob, carol]));
        wait_until(&following, &[bob, carol]).await;
        accept(&events, list(&alice, 3, &[carol]));
        wait_until(&following, &[carol]).await;
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn switching_authors_switches_the_set() {
        let (fava, _, events) = app();
        let (alice, bob) = (Keys::generate(), Keys::generate());
        let (alice_follow, bob_follow) =
            (Keys::generate().public_key(), Keys::generate().public_key());
        accept(&events, list(&alice, 1, &[alice_follow]));
        accept(&events, list(&bob, 1, &[bob_follow]));
        let selected = Value::new(BTreeSet::from([alice.public_key()]));
        let following = follows(&fava, selected.live()).unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([alice_follow]));
        selected.set(BTreeSet::from([bob.public_key()])).unwrap();
        assert_eq!(*following.snapshot(), BTreeSet::from([bob_follow]));
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn following_while_offline_shows_at_once() {
        let (fava, accounts, events) = app();
        let alice = Keys::generate();
        accounts
            .add_signer(Arc::new(Offline(alice.clone())))
            .unwrap();
        accounts.select_account(alice.public_key()).unwrap();
        let (bob, dave) = (Keys::generate().public_key(), Keys::generate().public_key());
        accept(&events, list(&alice, 1, &[bob]));
        let lists = follow_lists(&fava, Live::fixed(BTreeSet::from([alice.public_key()]))).unwrap();
        let following = follows(&fava, Live::fixed(BTreeSet::from([alice.public_key()]))).unwrap();
        let current = lists
            .live()
            .snapshot()
            .events
            .values()
            .next()
            .unwrap()
            .clone();

        fava.publish(follow(&current, [dave])).unwrap();
        wait_until(&following, &[bob, dave]).await;
        fava.shutdown().await;
    }

    #[test]
    fn followed_keys_only_decodes_contact_lists() {
        let signer = Keys::generate();
        let followed = Keys::generate().public_key();
        let contact_list = EventBuilder::new(Kind::ContactList, "contacts")
            .tag(Tag::parse(["p", followed.to_hex().as_str()]).unwrap())
            .tag(Tag::parse(["p", "unreadable"]).unwrap())
            .finalize(&signer)
            .unwrap();
        let mention = EventBuilder::new(Kind::TextNote, "mention")
            .tag(Tag::parse(["p", followed.to_hex().as_str()]).unwrap())
            .finalize(&signer)
            .unwrap();

        assert_eq!(followed_keys(&contact_list), vec![followed]);
        assert!(followed_keys(&mention).is_empty());
    }

    fn rows(builder: &EventBuilder) -> Vec<Vec<String>> {
        builder
            .tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect()
    }

    #[test]
    fn lossless_edits_ignore_unreadable_rows_and_preserve_unrelated_material() {
        let kept = Keys::generate().public_key();
        let added = Keys::generate().public_key();
        let base = Match::Signed(EventRecord::new(
            Arc::new(
                EventBuilder::new(Kind::ContactList, "keep this content")
                    .tag(Tag::parse(["p", kept.to_hex().as_str(), "wss://hint.example"]).unwrap())
                    .tag(Tag::parse(["p", "not-a-key", "raw"]).unwrap())
                    .tag(Tag::parse(["x", "unrelated", "unchanged"]).unwrap())
                    .custom_created_at(Timestamp::from_secs(17))
                    .finalize(&Keys::generate())
                    .unwrap(),
            ),
            [Source::Local],
        ));

        let followed = follow(&base, [kept, added]);
        assert_eq!(followed.content, "keep this content");
        assert_eq!(followed.created_at, None);
        assert_eq!(
            rows(&followed),
            vec![
                vec![
                    "p".to_owned(),
                    kept.to_hex(),
                    "wss://hint.example".to_owned()
                ],
                vec!["p".to_owned(), "not-a-key".to_owned(), "raw".to_owned()],
                vec![
                    "x".to_owned(),
                    "unrelated".to_owned(),
                    "unchanged".to_owned()
                ],
                vec!["p".to_owned(), added.to_hex()],
            ]
        );

        let unfollowed = unfollow(&base, [kept]);
        assert_eq!(unfollowed.content, "keep this content");
        assert_eq!(unfollowed.created_at, None);
        assert_eq!(
            rows(&unfollowed),
            vec![
                vec!["p".to_owned(), "not-a-key".to_owned(), "raw".to_owned()],
                vec![
                    "x".to_owned(),
                    "unrelated".to_owned(),
                    "unchanged".to_owned()
                ],
            ]
        );
    }
}
