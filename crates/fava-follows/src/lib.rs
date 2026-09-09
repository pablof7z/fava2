//! NIP-02 follow-list query constructors and lossless explicit-base edits.

use fava_events::EventRecord;
use fava_queries::Query;
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, Tag};

/// Describes accepted NIP-02 follow-list events for the supplied authors.
///
/// The returned ordinary event query follows replacement and lifecycle truth
/// from Events. It opens no work until Subscriptions executes it.
pub fn follow_list(authors: Query<PublicKey>) -> Query<Event> {
    Query::events([Filter::new().kind(Kind::ContactList)]).authors([authors])
}

/// Describes keys followed by the supplied authors' accepted follow lists.
///
/// Malformed `p` rows and unrelated tags are ignored; readable rows continue
/// to contribute keys and preserve their accepted-event associations.
pub fn followed_by(authors: Query<PublicKey>) -> Query<PublicKey> {
    follow_list(authors).flat_map(followed_keys)
}

/// Decodes readable NIP-02 follow keys from a contact-list event.
///
/// Malformed `p` rows and unrelated tags are ignored. Events of every other
/// kind return no keys, so ordinary `p` mentions never become follows.
pub fn followed_keys(event: &Event) -> Vec<PublicKey> {
    if event.kind == Kind::ContactList {
        event.tags.iter().filter_map(followed_key).collect()
    } else {
        Vec::new()
    }
}

/// Adds each key to an explicit accepted follow-list base.
///
/// Existing readable `p` entries are compared semantically. Every other tag,
/// including malformed `p` rows, and the original content survive unchanged.
/// The returned builder intentionally has no timestamp; ordinary builder
/// materialization selects it unless the caller explicitly sets one.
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

/// Removes the supplied keys from an explicit accepted follow-list base.
///
/// Only readable matching `p` rows are removed. Unknown tags, malformed rows,
/// ordering among surviving tags and content are retained exactly. The returned
/// builder intentionally leaves timestamp selection to normal materialization.
pub fn unfollow(base: &EventRecord, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder {
    let keys: std::collections::BTreeSet<_> = keys.into_iter().collect();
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
    EventBuilder::new(base.event().kind, base.event().content.clone())
        .tags(base.event().tags.clone())
}

#[cfg(test)]
mod tests {
    use fava_accounts::Accounts;
    use fava_event_store_memory::MemoryEventStore;
    use fava_events::Events;
    use fava_subscriptions::Subscriptions;
    use nostr::prelude::{FinalizeEvent, Keys, Timestamp};

    use super::*;

    fn accepted(
        events: &Events<MemoryEventStore>,
        keys: &Keys,
        builder: EventBuilder,
    ) -> EventRecord {
        events
            .accept(builder.finalize(keys).unwrap(), None)
            .unwrap()
    }

    fn rows(builder: &EventBuilder) -> Vec<Vec<String>> {
        builder
            .tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect()
    }

    #[tokio::test]
    async fn followed_by_evaluates_accepted_lists_and_keeps_record_associations() {
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let author = Keys::generate();
        let followed = Keys::generate().public_key();
        let record = accepted(
            &events,
            &author,
            EventBuilder::new(Kind::ContactList, "contacts")
                .tag(Tag::parse(["p", followed.to_hex().as_str()]).unwrap())
                .tag(Tag::parse(["p", "unreadable"]).unwrap())
                .tag(Tag::parse(["x", "unrelated"]).unwrap()),
        );
        let subscriptions = Subscriptions::new(events);
        let list = follow_list(Query::fixed(author.public_key()));
        assert_eq!(
            list.filters().unwrap(),
            [Filter::new().kind(Kind::ContactList)]
        );
        let subscription = subscriptions
            .subscribe(followed_by(Query::fixed(author.public_key())))
            .unwrap();
        let snapshot = subscription.snapshot();
        let values = snapshot.accepted().values();
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].value(), &followed);
        assert!(
            values[0]
                .associations()
                .iter()
                .filter_map(|association| association.accepted_record())
                .any(|associated| associated.event().id == record.event().id)
        );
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

    #[tokio::test]
    async fn selected_account_live_input_retracts_and_replaces_follow_results() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_follow = Keys::generate().public_key();
        let bob_follow = Keys::generate().public_key();
        accepted(
            &events,
            &alice,
            EventBuilder::new(Kind::ContactList, "alice")
                .tag(Tag::parse(["p", alice_follow.to_hex().as_str()]).unwrap()),
        );
        accepted(
            &events,
            &bob,
            EventBuilder::new(Kind::ContactList, "bob")
                .tag(Tag::parse(["p", bob_follow.to_hex().as_str()]).unwrap()),
        );
        let subscriptions = Subscriptions::new(events);
        let selected = Query::live(accounts.live()).filter_map(|snapshot| snapshot.current());
        let subscription = subscriptions.subscribe(followed_by(selected)).unwrap();
        let mut live = subscription.live();
        assert!(subscription.snapshot().accepted().values().is_empty());

        accounts.add_account(alice.public_key()).unwrap();
        accounts.add_account(bob.public_key()).unwrap();
        accounts.select_account(alice.public_key()).unwrap();
        wait_for_values(&mut live, &subscription, &[alice_follow]).await;
        accounts.select_account(bob.public_key()).unwrap();
        wait_for_values(&mut live, &subscription, &[bob_follow]).await;
    }

    #[test]
    fn lossless_edits_ignore_unreadable_rows_and_preserve_unrelated_material() {
        let kept = Keys::generate().public_key();
        let added = Keys::generate().public_key();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let author = Keys::generate();
        let base = accepted(
            &events,
            &author,
            EventBuilder::new(Kind::ContactList, "keep this content")
                .tag(Tag::parse(["p", kept.to_hex().as_str(), "wss://hint.example"]).unwrap())
                .tag(Tag::parse(["p", "not-a-key", "raw"]).unwrap())
                .tag(Tag::parse(["x", "unrelated", "unchanged"]).unwrap())
                .custom_created_at(Timestamp::from_secs(17)),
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

    async fn wait_for_values(
        live: &mut fava_live::Live<fava_subscriptions::SubscriptionState<PublicKey>>,
        subscription: &fava_subscriptions::Subscription<PublicKey>,
        expected: &[PublicKey],
    ) {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let values = subscription
                    .snapshot()
                    .accepted()
                    .values()
                    .iter()
                    .map(|value| *value.value())
                    .collect::<Vec<_>>();
                if values == expected {
                    return;
                }
                live.changed().await.unwrap();
            }
        })
        .await
        .expect("selected account update reevaluated follows");
    }
}
