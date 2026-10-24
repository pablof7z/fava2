use crate::routing::Routing;
use fava_event_model::{Event, PreparedEvent};
use nostr::prelude::{
    EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, SingleLetterTag, Tag, Timestamp,
};
use std::collections::BTreeSet;
use std::sync::Arc;

#[test]
fn indexed_candidates_match_a_full_scan_for_alternatives_and_empty_fields() {
    let keys = Keys::generate();
    let other = Keys::generate();
    let event: Event = EventBuilder::new(Kind::TextNote, "matching")
        .tags([Tag::hashtag("rust"), Tag::hashtag("nostr")])
        .custom_created_at(Timestamp::from_secs(10))
        .finalize(&keys)
        .unwrap()
        .into();
    let mut empty_fields = Filter::new();
    empty_fields.ids = Some(BTreeSet::new());
    empty_fields.authors = Some(BTreeSet::new());
    empty_fields.kinds = Some(BTreeSet::new());
    let mut impossible = Filter::new();
    impossible
        .generic_tags
        .insert(SingleLetterTag::from_char('t').unwrap(), BTreeSet::new());
    let filters = [
        Filter::new(),
        Filter::new().ids([event.id, EventId::from_byte_array([0; 32])]),
        Filter::new()
            .authors([other.public_key(), keys.public_key()])
            .hashtag("rust"),
        Filter::new().kinds([Kind::Metadata, Kind::TextNote]),
        Filter::new().hashtags(["absent", "nostr"]),
        Filter::new().hashtag("absent"),
        Filter::new()
            .author(keys.public_key())
            .until(Timestamp::from_secs(9)),
        Filter::new()
            .author(keys.public_key())
            .since(Timestamp::from_secs(11)),
        Filter::new().kind(Kind::Metadata),
        empty_fields,
        impossible,
    ];
    let expected: Vec<_> = filters
        .iter()
        .enumerate()
        .filter_map(|(slot, filter)| {
            fava_event_model::matches_filter(&event, filter).then_some(slot)
        })
        .collect();
    let mut routing = Routing::default();
    routing.insert(
        7,
        1,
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
