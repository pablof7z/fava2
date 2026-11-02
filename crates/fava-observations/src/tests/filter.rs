use crate::*;
use fava_primitives::{Kind, PublicKey, SingleLetterTag, Timestamp};
use fava_test_support::TestAccount;

fn current(input: impl Into<FilterInput>) -> Vec<FilterSnapshot> {
    (*input.into().filters().snapshot()).clone()
}

#[test]
fn every_setter_takes_plain_and_live_values() {
    let alice = TestAccount::new("fa").public_key();
    let bob = TestAccount::new("fb").public_key();
    let followed = Value::new(BTreeSet::from([alice]));
    let account = Value::new(Some(bob));
    let chosen = Kind::TEXT_NOTE;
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
    filter.kinds([chosen, Kind::from(30023)]);
    filter.kinds(BTreeSet::from([chosen]));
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
    let filter = Filter::new()
        .kinds(Kind::TEXT_NOTE)
        .authors(followed.live());
    let input = FilterInput::from(&filter);
    let view = input.filters();
    let expect = |authors: &[PublicKey], kinds: &[Kind]| {
        FilterSnapshot::new()
            .kinds(kinds.iter().copied())
            .authors(authors.iter().copied())
    };
    assert_eq!(*view.snapshot(), vec![expect(&[alice], &[Kind::TEXT_NOTE])]);
    followed.set(BTreeSet::from([alice, bob])).unwrap();
    assert_eq!(
        *view.snapshot(),
        vec![expect(&[alice, bob], &[Kind::TEXT_NOTE])]
    );
    filter.kinds([Kind::TEXT_NOTE, Kind::from(30023)]);
    assert_eq!(
        *view.snapshot(),
        vec![expect(&[alice, bob], &[Kind::TEXT_NOTE, Kind::from(30023)])]
    );
    // A plain value replaces the binding: the earlier live set no longer matters.
    filter.authors([bob]);
    followed.set(BTreeSet::new()).unwrap();
    assert_eq!(
        *view.snapshot(),
        vec![expect(&[bob], &[Kind::TEXT_NOTE, Kind::from(30023)])]
    );
}

#[test]
fn an_empty_set_matches_nothing_and_several_filters_are_one_input() {
    let nobody = Filter::new().authors(Vec::<PublicKey>::new());
    assert!(current(&nobody)[0].matches_nothing());
    let notes = Filter::new().kinds(Kind::TEXT_NOTE);
    let profiles = Filter::new().kinds(Kind::METADATA);
    let both = current([notes.clone(), profiles.clone()]);
    assert_eq!(both.len(), 2);
    profiles.kinds(Kind::RELAY_LIST);
    assert_eq!(
        current(vec![notes, profiles])[1],
        FilterSnapshot::new().kind(Kind::RELAY_LIST)
    );
}

#[test]
fn an_input_of_plain_values_reads_closed_once_the_filter_is_dropped() {
    let kept = Filter::new().kinds(Kind::TEXT_NOTE);
    let by_ref = FilterInput::from(&kept);
    assert!(!by_ref.filters().is_closed());
    drop(kept);
    assert!(by_ref.filters().is_closed());
    let temporary = FilterInput::from(Filter::new().kinds(Kind::TEXT_NOTE));
    assert!(temporary.filters().is_closed());
    let followed = Value::new(BTreeSet::<PublicKey>::new());
    let live = FilterInput::from(Filter::new().authors(followed.live()));
    assert!(!live.filters().is_closed());
}
