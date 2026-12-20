use crate::live_query::{Config, NestedQueries};
use crate::*;
use fava_event_builder::{EventBuilder, reply_filter};
use fava_live::{Live, Value};
use fava_primitives::{
    EventId, FilterSnapshot, KIND_METADATA, KIND_RELAY_LIST, KIND_TEXT_NOTE, PublicKey,
    SingleLetterTag, Tag, Timestamp,
};
use fava_test_support::TestAccount;
use std::collections::BTreeSet;
use std::sync::Arc;

fn folded(input: impl Into<Vec<Filter>>) -> Live<Vec<FilterSnapshot>> {
    crate::filter::fold(&input.into(), &NestedQueries::new(Config::default())).used
}

fn current(input: impl Into<Vec<Filter>>) -> Vec<FilterSnapshot> {
    (*folded(input).snapshot()).clone()
}

#[test]
fn every_setter_takes_plain_and_live_values() {
    let alice = TestAccount::new("fa").public_key();
    let bob = TestAccount::new("fb").public_key();
    let followed = Value::new(BTreeSet::from([alice]));
    let account = Value::new(Some(bob));
    let chosen = KIND_TEXT_NOTE;
    let keys_vec = vec![alice, bob];
    let filter = Filter::new()
        .authors(followed.live())
        .kinds(chosen)
        .since(Timestamp::from_secs(5))
        .limit(50)
        .hashtags("nostr");
    filter.authors([alice]);
    filter.authors(keys_vec);
    filter.authors(account.live());
    filter.authors(Some(alice));
    filter.kinds([chosen, 30023]);
    filter.kinds(BTreeSet::from([chosen]));
    // Plain number literals, in every shape a list takes.
    filter.kinds(1);
    filter.kinds([1, 30023]);
    filter.kinds(vec![1]);
    filter.kinds((1, Value::new(vec![7u16]).live()));
    filter.hashtags(["a", "b"]);
    filter.identifier(vec!["x"]);
    filter.custom_tags(SingleLetterTag::LOWERCASE_A, "geo");
    filter.until(Value::new(Timestamp::from_secs(9)).live());
    let all = current(&filter);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].authors, Some(BTreeSet::from([alice])));
}

#[test]
fn a_setter_replaces_its_field_and_the_input_follows() {
    let alice = TestAccount::new("fc").public_key();
    let bob = TestAccount::new("fd").public_key();
    let followed = Value::new(BTreeSet::from([alice]));
    let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(followed.live());
    let view = folded(&filter);
    let expect = |authors: &[PublicKey], kinds: &[u16]| {
        FilterSnapshot::new()
            .kinds(kinds.iter().copied())
            .authors(authors.iter().copied())
    };
    assert_eq!(*view.snapshot(), vec![expect(&[alice], &[KIND_TEXT_NOTE])]);
    followed.set(BTreeSet::from([alice, bob])).unwrap();
    assert_eq!(
        *view.snapshot(),
        vec![expect(&[alice, bob], &[KIND_TEXT_NOTE])]
    );
    filter.kinds([KIND_TEXT_NOTE, 30023]);
    assert_eq!(
        *view.snapshot(),
        vec![expect(&[alice, bob], &[KIND_TEXT_NOTE, 30023])]
    );
    // A plain value replaces the binding: the earlier live set no longer matters.
    filter.authors([bob]);
    followed.set(BTreeSet::new()).unwrap();
    assert_eq!(
        *view.snapshot(),
        vec![expect(&[bob], &[KIND_TEXT_NOTE, 30023])]
    );
}

#[test]
fn an_empty_set_matches_nothing_and_several_filters_are_one_input() {
    let nobody = Filter::new().authors(Vec::<PublicKey>::new());
    assert!(current(&nobody)[0].matches_nothing());
    let notes = Filter::new().kinds(KIND_TEXT_NOTE);
    let profiles = Filter::new().kinds(KIND_METADATA);
    let both = current([notes.clone(), profiles.clone()]);
    assert_eq!(both.len(), 2);
    profiles.kinds(KIND_RELAY_LIST);
    assert_eq!(
        current(vec![notes, profiles])[1],
        FilterSnapshot::new().kind(KIND_RELAY_LIST)
    );
}

#[test]
fn an_input_of_plain_values_reads_closed_once_the_filter_is_dropped() {
    let kept = Filter::new().kinds(KIND_TEXT_NOTE);
    let by_ref = folded(&kept);
    assert!(!by_ref.is_closed());
    drop(kept);
    assert!(by_ref.is_closed());
    let temporary = folded(Filter::new().kinds(KIND_TEXT_NOTE));
    assert!(temporary.is_closed());
    let followed = Value::new(BTreeSet::<PublicKey>::new());
    let live = folded(Filter::new().authors(followed.live()));
    assert!(!live.is_closed());
}

#[test]
fn a_field_is_the_union_of_its_parts_whatever_their_types() {
    let alice = TestAccount::new("fe").public_key();
    let bob = TestAccount::new("ff").public_key();
    let carol = TestAccount::new("fg").public_key();
    let account = Value::new(Some(alice));
    // A live value and a fixed one, as `[fava.current_pubkey(), pablo]` is written in Rust.
    let filter = Filter::new().authors((account.live(), bob));
    let view = folded(&filter);
    let authors = || view.snapshot()[0].authors.clone().unwrap();
    assert_eq!(authors(), BTreeSet::from([alice, bob]));
    account.set(Some(carol)).unwrap();
    assert_eq!(authors(), BTreeSet::from([carol, bob]));
    account.set(None).unwrap();
    assert_eq!(authors(), BTreeSet::from([bob]));

    // Three types, and arrays and vectors of parts that are lists themselves.
    filter.authors((account.live(), [bob], BTreeSet::from([carol])));
    assert_eq!(authors(), BTreeSet::from([bob, carol]));
    filter.authors(vec![Some(alice), None]);
    assert_eq!(authors(), BTreeSet::from([alice]));
    filter.authors([[alice], [bob]]);
    assert_eq!(authors(), BTreeSet::from([alice, bob]));

    // String fields take the same lists.
    filter.hashtags(("a", vec!["b", "c"]));
    assert_eq!(
        view.snapshot()[0].generic_tags[&SingleLetterTag::LOWERCASE_T],
        BTreeSet::from(["a".to_owned(), "b".to_owned(), "c".to_owned()])
    );

    // An empty set is written out, and matches nothing.
    filter.authors(BTreeSet::<PublicKey>::new());
    assert!(view.snapshot()[0].matches_nothing());
}

#[test]
fn filter_from_snapshot_round_trips_all_fields_and_empty_sets() {
    let alice = TestAccount::new("fs-a").public_key();
    let id = EventId::from_byte_array([9; 32]);
    let full = FilterSnapshot::new()
        .id(id)
        .author(alice)
        .kinds([KIND_TEXT_NOTE, 30023])
        .since(Timestamp::from_secs(10))
        .until(Timestamp::from_secs(20))
        .limit(42)
        .custom_tag(SingleLetterTag::UPPERCASE_A, format!("30023:{alice}:post"))
        .hashtag("nostr");

    let filter = Filter::from(full.clone());
    assert_eq!(snapshot(&filter), full);
    assert_eq!(current(Filter::from(full.clone())), vec![full]);

    // Empty Some(BTreeSet::new()) fields stay non-matching instead of becoming unconstrained.
    let empty_ids = FilterSnapshot::new().ids(std::iter::empty());
    assert!(empty_ids.matches_nothing());
    assert_eq!(snapshot(&Filter::from(empty_ids.clone())), empty_ids);

    let empty_authors = FilterSnapshot::new().authors(std::iter::empty());
    assert!(empty_authors.matches_nothing());
    assert_eq!(
        snapshot(&Filter::from(empty_authors.clone())),
        empty_authors
    );

    let empty_kinds = FilterSnapshot::new().kinds(std::iter::empty());
    assert!(empty_kinds.matches_nothing());
    assert_eq!(snapshot(&Filter::from(empty_kinds.clone())), empty_kinds);

    let empty_tag = FilterSnapshot::new()
        .custom_tags(SingleLetterTag::UPPERCASE_E, std::iter::empty::<String>());
    assert!(empty_tag.matches_nothing());
    assert_eq!(snapshot(&Filter::from(empty_tag.clone())), empty_tag);
}

#[tokio::test]
async fn reply_filter_passes_directly_to_fava_subscribe_and_query() {
    let fava = crate::tests::quiet_fava();
    let alice = TestAccount::new("rf-a");
    let bob = TestAccount::new("rf-b");

    let article = alice
        .sign(
            EventBuilder::new()
                .kind(30023)
                .tag(Tag::identifier("post"))
                .created_at(Timestamp::from_secs(100))
                .finalize(alice.public_key())
                .unwrap(),
        )
        .await;
    let comment = bob
        .sign(
            EventBuilder::reply(&article)
                .set_content("great post")
                .created_at(Timestamp::from_secs(101))
                .finalize(bob.public_key())
                .unwrap(),
        )
        .await;

    let sub = fava
        .subscribe(Filter::from(reply_filter(&article)))
        .use_relays(false)
        .flat_map(|event| [event.id])
        .start();

    fava.publish(Arc::new(comment.clone()))
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();

    let mut ids = sub.live();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if ids.snapshot().contains(&comment.id) {
                break;
            }
            ids.changed().await.expect("subscription stays open");
        }
    })
    .await
    .expect("subscribe(Filter::from(reply_filter(&article))) should receive the comment");

    let queried = fava
        .query(Filter::from(reply_filter(&article)))
        .get()
        .unwrap();
    assert!(queried.iter().any(|seen| seen.id == comment.id));
}
