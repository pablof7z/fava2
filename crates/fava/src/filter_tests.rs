use crate::live_query::{Config, NestedQueries};
use crate::*;
use fava_live::{Live, Value};
use fava_primitives::{
    FilterSnapshot, KIND_METADATA, KIND_RELAY_LIST, KIND_TEXT_NOTE, PublicKey, SingleLetterTag,
    Timestamp,
};
use fava_test_support::TestAccount;
use std::collections::BTreeSet;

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
