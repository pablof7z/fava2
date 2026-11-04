use crate::routing::Routing;
use crate::selection::Generation;
use fava_event_builder::{Draft, EventBuilder};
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
        routing.matching(&event, &PreparedEvent::new(&event), &contexts, None)[&7],
        expected
    );
    routing.remove(7);
    let contexts = routing.pending(event.id, &BTreeSet::new());
    assert!(
        routing
            .matching(&event, &PreparedEvent::new(&event), &contexts, None)
            .is_empty()
    );
}
