use crate::routing::Routing;
use crate::selection::Generation;
use fava_event_builder::EventBuilder;
use fava_primitives::{
    EventId, FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, PreparedEvent, SingleLetterTag, Tag,
    Timestamp,
};
use fava_test_support::TestAccount;
use std::collections::BTreeSet;
use std::sync::Arc;

#[tokio::test]
async fn indexed_candidates_match_a_full_scan_for_alternatives_and_empty_fields() {
    let keys = TestAccount::new("k1");
    let other = TestAccount::new("k2");
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("matching")
        .add_tags([Tag::hashtag("rust"), Tag::hashtag("nostr")])
        .created_at(Timestamp::from_secs(10))
        .finalize(keys.public_key())
        .unwrap();
    let event = keys.sign(event).await;
    let mut empty_fields = FilterSnapshot::new();
    empty_fields.ids = Some(BTreeSet::new());
    empty_fields.authors = Some(BTreeSet::new());
    empty_fields.kinds = Some(BTreeSet::new());
    let mut impossible = FilterSnapshot::new();
    impossible
        .generic_tags
        .insert(SingleLetterTag::from_char('t').unwrap(), BTreeSet::new());
    let filters = [
        FilterSnapshot::new(),
        FilterSnapshot::new().ids([event.id, EventId::from_byte_array([0; 32])]),
        FilterSnapshot::new()
            .authors([other.public_key(), keys.public_key()])
            .hashtag("rust"),
        FilterSnapshot::new().kinds([KIND_METADATA, KIND_TEXT_NOTE]),
        FilterSnapshot::new().hashtags(["absent", "nostr"]),
        FilterSnapshot::new().hashtag("absent"),
        FilterSnapshot::new()
            .author(keys.public_key())
            .until(Timestamp::from_secs(9)),
        FilterSnapshot::new()
            .author(keys.public_key())
            .since(Timestamp::from_secs(11)),
        FilterSnapshot::new().kind(KIND_METADATA),
        empty_fields,
        impossible,
    ];
    let expected: Vec<_> = filters
        .iter()
        .enumerate()
        .filter_map(|(slot, filter)| {
            fava_primitives::matches_filter(&event, filter).then_some(slot)
        })
        .collect();
    let mut routing = Routing::default();
    routing.insert(
        7,
        Generation::default(),
        &filters.into_iter().map(Arc::new).collect::<Vec<_>>(),
        None,
    );
    let contexts = routing.pending(event.id, &BTreeSet::new());
    assert_eq!(
        routing.matching(&PreparedEvent::new(&event), &contexts, None)[&7],
        expected
    );
    routing.remove(7);
    let contexts = routing.pending(event.id, &BTreeSet::new());
    assert!(
        routing
            .matching(&PreparedEvent::new(&event), &contexts, None)
            .is_empty()
    );
}

#[tokio::test]
async fn per_view_epoch_preserves_completed_work_across_insert_and_remove() {
    let keys = TestAccount::new("epoch-k1");
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("hello")
        .add_tags([Tag::hashtag("rust")])
        .created_at(Timestamp::from_secs(10))
        .finalize(keys.public_key())
        .unwrap();
    let event = keys.sign(event).await;
    let relay_a = fava_primitives::RelayUrl::parse("wss://a.example").unwrap();
    let relay_b = fava_primitives::RelayUrl::parse("wss://b.example").unwrap();
    let relays_ab = BTreeSet::from([relay_a.clone(), relay_b.clone()]);
    let scope_a = BTreeSet::from([relay_a.clone()]);
    let scope_b = BTreeSet::from([relay_b.clone()]);

    let mut routing = Routing::default();
    let matching_filter = vec![Arc::new(FilterSnapshot::new().hashtag("rust"))];
    let non_matching_filter = vec![Arc::new(FilterSnapshot::new().kind(KIND_METADATA))];

    // Register 200 views in scope A (1 matching, 199 non-matching) and 1 view in scope B.
    routing.insert(1, Generation::default(), &matching_filter, Some(&scope_a));
    for id in 2..=200 {
        routing.insert(
            id,
            Generation::default(),
            &non_matching_filter,
            Some(&scope_a),
        );
    }
    routing.insert(300, Generation::default(), &matching_filter, Some(&scope_b));

    let pending = routing.pending(event.id, &relays_ab);
    assert_eq!(pending.len(), 2);
    let mask = routing.tag_mask(&pending);
    assert!(mask.contains(SingleLetterTag::LOWERCASE_T));
    let prepared = PreparedEvent::new_for_mask(&event, mask);
    let matched = routing.matching(&prepared, &pending, None);
    assert_eq!(matched.keys().copied().collect::<Vec<_>>(), vec![1, 300]);
    routing.complete(event.id, &pending);

    // Repeating the same event does zero work in either context.
    assert!(routing.pending(event.id, &relays_ab).is_empty());

    // Removing a view in scope A does NOT invalidate completed epochs in scope A or scope B.
    routing.remove(2);
    assert!(routing.pending(event.id, &relays_ab).is_empty());

    // Inserting a new view 201 in scope A bumps ONLY scope A's epoch:
    // scope B stays completed, and in scope A ONLY view 201 is evaluated (view 1 is skipped).
    let epoch_before = routing.view_epoch(1).unwrap();
    routing.insert(201, Generation::default(), &matching_filter, Some(&scope_a));
    assert!(routing.view_epoch(201).unwrap() > epoch_before);

    let pending_after_insert = routing.pending(event.id, &relays_ab);
    assert_eq!(pending_after_insert.len(), 1);
    let matched_after_insert = routing.matching(&prepared, &pending_after_insert, None);
    assert_eq!(
        matched_after_insert.keys().copied().collect::<Vec<_>>(),
        vec![201]
    );
    routing.complete(event.id, &pending_after_insert);
    assert!(routing.pending(event.id, &relays_ab).is_empty());
}
