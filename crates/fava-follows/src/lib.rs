//! NIP-02 follow lists as live values, and lossless edits of a list.

use std::collections::BTreeSet;

use fava::{EventRecord, Fava, LiveFilter, SubscribeError, Subscription};
use fava_live::Live;
use fava_publications::PublicationStore;
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, Tag, Tags};

/// The current NIP-02 follow list of each of `authors`, including one the
/// app published but has not signed yet.
pub fn follow_lists<P: PublicationStore>(
    fava: &Fava<P>,
    authors: Live<BTreeSet<PublicKey>>,
) -> Result<Subscription, SubscribeError> {
    fava.subscribe(LiveFilter::from(Filter::new().kind(Kind::ContactList)).authors(authors))
}

/// The keys `authors` follow, following every change of their lists and of
/// `authors`. Malformed `p` rows and unrelated tags are ignored.
pub fn follows<P: PublicationStore>(
    fava: &Fava<P>,
    authors: Live<BTreeSet<PublicKey>>,
) -> Result<Live<BTreeSet<PublicKey>>, SubscribeError> {
    Ok(follow_lists(fava, authors)?.flat_map(|list| {
        let event = list.event();
        keys(event.kind, &event.tags)
    }))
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
pub fn follow(base: &EventRecord, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder {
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
pub fn unfollow(base: &EventRecord, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder {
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

fn edit_builder(base: &EventRecord) -> EventBuilder {
    let event = base.event();
    EventBuilder::new(event.kind, event.content.clone()).tags(event.tags.clone())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use fava::Item;
    use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
    use fava_event_model::{EventRecord, Source, SystemClock};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events::Events;
    use fava_live::Value;
    use fava_publications::{MemoryPublicationStore, Publication, PublicationState, Publications};
    use nostr::prelude::{EventId, FinalizeEvent, Keys, SignEvent, Timestamp, UnsignedEvent};

    use super::*;

    type App = Fava<MemoryPublicationStore>;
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

    struct Online(Keys);

    impl Signer for Online {
        fn public_key(&self) -> PublicKey {
            self.0.public_key()
        }
        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }
        fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
            self.0
                .sign_event(event)
                .map_err(|error| SignerError::new(error.to_string()))
        }
    }

    struct Failing(Keys);

    impl Signer for Failing {
        fn public_key(&self) -> PublicKey {
            self.0.public_key()
        }
        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }
        fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
            Err(SignerError::new("offline signing failed"))
        }
    }

    fn app() -> (App, Accounts, Events) {
        let accounts = Accounts::new();
        let path = std::env::temp_dir().join(format!(
            "fava-follows-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(path, Default::default()).unwrap());
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let fava = Fava::new(accounts.clone(), events.clone(), publications);
        (fava, accounts, events)
    }

    fn accept(events: &Events, event: Event) {
        events
            .accept([event], Source::Local)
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

    async fn wait_publication(
        publication: &Publication<MemoryPublicationStore>,
        condition: impl Fn(&PublicationState) -> bool,
    ) -> PublicationState {
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let state = publication.current().expect("publication remains retained");
                if condition(&state) {
                    return state;
                }
                assert!(publication.changed().await, "publication owner closed");
            }
        })
        .await
        .expect("publication did not reach the expected state")
    }

    async fn next_event(subscription: &mut Subscription, id: EventId) -> EventRecord {
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                match subscription.next().await {
                    Some(Item::Event(record)) if record.event().id == id => return record,
                    Some(Item::Removed(removed)) if removed == id => {
                        panic!("event {id} was removed instead of updated")
                    }
                    Some(_) => {}
                    None => panic!("event observation closed"),
                }
            }
        })
        .await
        .expect("event observation did not report the expected event")
    }

    async fn next_removed(subscription: &mut Subscription, id: EventId) {
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                match subscription.next().await {
                    Some(Item::Removed(removed)) if removed == id => return,
                    Some(Item::Event(record)) if record.event().id == id => {
                        panic!("event {id} was updated instead of removed")
                    }
                    Some(_) => {}
                    None => panic!("event observation closed"),
                }
            }
        })
        .await
        .expect("event observation did not report the expected removal");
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
    async fn offline_replacement_and_deletion_share_one_event_level() {
        let (fava, accounts, events) = app();
        let alice = Keys::generate();
        accounts
            .add_signer(Arc::new(Offline(alice.clone())))
            .unwrap();
        accounts.select_account(alice.public_key()).unwrap();
        let (bob, dave) = (Keys::generate().public_key(), Keys::generate().public_key());
        accept(&events, list(&alice, 1, &[bob]));
        let filter = Filter::new()
            .kind(Kind::ContactList)
            .author(alice.public_key());
        let lists = follow_lists(&fava, Live::fixed(BTreeSet::from([alice.public_key()]))).unwrap();
        let following = follows(&fava, Live::fixed(BTreeSet::from([alice.public_key()]))).unwrap();
        let mut watch = fava.watch(filter.clone()).unwrap();
        let mut subscription = fava.subscribe(filter.clone()).unwrap();
        let current = lists
            .live()
            .snapshot()
            .events
            .values()
            .next()
            .unwrap()
            .clone();

        let replacement = fava.publish(follow(&current, [dave])).unwrap();
        let zero = replacement.current().unwrap().event().clone();
        assert!(
            !zero.verify_signature(),
            "builder admission starts at zero signature"
        );
        for observed in [
            next_event(&mut watch, zero.id).await,
            next_event(&mut subscription, zero.id).await,
        ] {
            assert!(!observed.event().verify_signature());
            assert_eq!(observed.event().id, zero.id);
        }
        wait_until(&following, &[bob, dave]).await;
        assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 1);
        assert_eq!(
            fava.query(std::slice::from_ref(&filter)).unwrap()[0]
                .event()
                .id,
            zero.id
        );

        accounts
            .replace_signer(Arc::new(Online(alice.clone())))
            .unwrap();
        let signed = wait_publication(&replacement, |state| state.event().verify_signature()).await;
        assert_eq!(signed.event().id, zero.id);
        assert_eq!(signed.event().content, zero.content);
        assert_eq!(signed.event().tags, zero.tags);
        for observed in [
            next_event(&mut watch, zero.id).await,
            next_event(&mut subscription, zero.id).await,
        ] {
            assert!(observed.event().verify_signature());
            assert_eq!(observed.event().id, zero.id);
        }
        wait_until(&following, &[bob, dave]).await;
        assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 1);
        assert_eq!(
            fava.query(std::slice::from_ref(&filter)).unwrap()[0]
                .event()
                .id,
            zero.id
        );

        accounts
            .replace_signer(Arc::new(Failing(alice.clone())))
            .unwrap();
        let deletion = fava
            .publish(
                EventBuilder::new(Kind::EventDeletion, "")
                    .tag(Tag::event(zero.id))
                    .custom_created_at(Timestamp::from_secs(3)),
            )
            .unwrap();
        let failed = wait_publication(&deletion, |state| state.error().is_some()).await;
        assert!(!failed.event().verify_signature());
        next_removed(&mut watch, zero.id).await;
        next_removed(&mut subscription, zero.id).await;
        wait_until(&following, &[]).await;
        assert!(
            fava.query(std::slice::from_ref(&filter))
                .unwrap()
                .is_empty()
        );
        assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 0);

        deletion.stop().unwrap();
        assert!(
            deletion.changed().await,
            "stop commits a retained owner edge"
        );
        assert!(deletion.current().unwrap().is_terminal());
        wait_until(&following, &[]).await;
        assert!(watch.live().snapshot().events.is_empty());
        assert!(subscription.live().snapshot().events.is_empty());
        assert!(
            fava.query(std::slice::from_ref(&filter))
                .unwrap()
                .is_empty()
        );
        assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 0);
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
        let base = EventRecord::new(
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
        );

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
