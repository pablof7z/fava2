//! Functions from an event to the values it names, in the shape `flat_map` takes:
//! `fava.subscribe(filter).flat_map(event_ids)`.

use crate::{Coordinate, Event, EventId, PublicKey, Tag};

/// The event's own id.
pub fn ids(event: &Event) -> [EventId; 1] {
    [event.id]
}

/// The event's author.
pub fn authors(event: &Event) -> [PublicKey; 1] {
    [event.pubkey]
}

/// The ids of its `e` tags whose value is hex.
pub fn event_ids(event: &Event) -> Vec<EventId> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "e")
        .filter_map(|tag| EventId::from_hex(tag.content()?).ok())
        .collect()
}

/// The keys of its `p` tags whose value is hex, whatever the event's kind. For the people a
/// contact list follows, `fava_follows::followed_keys` is the read: it takes kind 3 only and
/// refuses keys not written as lowercase hex.
pub fn public_keys(event: &Event) -> Vec<PublicKey> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "p")
        .filter_map(|tag| PublicKey::from_hex(tag.content()?).ok())
        .collect()
}

/// The coordinates of its `a` tags.
pub fn coordinates(event: &Event) -> Vec<Coordinate> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "a")
        .filter_map(|tag| tag.content()?.parse().ok())
        .collect()
}

/// The values of its `t` tags.
pub fn hashtags(event: &Event) -> Vec<String> {
    event
        .tags
        .iter()
        .filter(|tag| tag.kind() == "t")
        .filter_map(Tag::content)
        .map(str::to_owned)
        .collect()
}

/// The value of its first `d` tag.
pub fn identifier(event: &Event) -> Option<String> {
    let tag = event.tags.iter().find(|tag| tag.kind() == "d")?;
    tag.content().map(str::to_owned)
}
