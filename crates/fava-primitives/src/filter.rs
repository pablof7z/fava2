use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use serde::de::{self, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};

use crate::{Coordinate, Event, EventId, PublicKey, SingleLetterTag, Timestamp};

/// One NIP-01 subscription filter, serialized to and deserialized from the wire and matched
/// against events.
///
/// A field that is `None` does not constrain. `generic_tags` maps a tag letter to the values
/// of which an event must have at least one.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FilterSnapshot {
    /// Accepted event ids.
    pub ids: Option<BTreeSet<EventId>>,
    /// Accepted authors.
    pub authors: Option<BTreeSet<PublicKey>>,
    /// Accepted kinds.
    pub kinds: Option<BTreeSet<u16>>,
    /// Earliest `created_at`, inclusive.
    pub since: Option<Timestamp>,
    /// Latest `created_at`, inclusive.
    pub until: Option<Timestamp>,
    /// Maximum number of events a relay returns.
    pub limit: Option<usize>,
    /// Single-letter tag constraints, written `#<letter>`.
    pub generic_tags: BTreeMap<SingleLetterTag, BTreeSet<String>>,
}

impl FilterSnapshot {
    /// A filter that matches every event.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an accepted id.
    #[must_use]
    pub fn id(self, id: EventId) -> Self {
        self.ids([id])
    }

    /// Adds accepted ids.
    #[must_use]
    pub fn ids(mut self, ids: impl IntoIterator<Item = EventId>) -> Self {
        self.ids.get_or_insert_with(BTreeSet::new).extend(ids);
        self
    }

    /// Adds an accepted author.
    #[must_use]
    pub fn author(self, author: PublicKey) -> Self {
        self.authors([author])
    }

    /// Adds accepted authors.
    #[must_use]
    pub fn authors(mut self, authors: impl IntoIterator<Item = PublicKey>) -> Self {
        self.authors
            .get_or_insert_with(BTreeSet::new)
            .extend(authors);
        self
    }

    /// Adds an accepted kind.
    #[must_use]
    pub fn kind(self, kind: u16) -> Self {
        self.kinds([kind])
    }

    /// Adds accepted kinds.
    #[must_use]
    pub fn kinds(mut self, kinds: impl IntoIterator<Item = u16>) -> Self {
        self.kinds.get_or_insert_with(BTreeSet::new).extend(kinds);
        self
    }

    /// Requires an `e` tag with this event id.
    #[must_use]
    pub fn event(self, id: EventId) -> Self {
        self.events([id])
    }

    /// Requires an `e` tag with one of these event ids.
    #[must_use]
    pub fn events(self, ids: impl IntoIterator<Item = EventId>) -> Self {
        self.custom_tags(
            SingleLetterTag::LOWERCASE_E,
            ids.into_iter().map(|id| id.to_hex()),
        )
    }

    /// Requires a `p` tag with this public key.
    #[must_use]
    pub fn pubkey(self, public_key: PublicKey) -> Self {
        self.pubkeys([public_key])
    }

    /// Requires a `p` tag with one of these public keys.
    #[must_use]
    pub fn pubkeys(self, public_keys: impl IntoIterator<Item = PublicKey>) -> Self {
        self.custom_tags(
            SingleLetterTag::LOWERCASE_P,
            public_keys.into_iter().map(|key| key.to_hex()),
        )
    }

    /// Requires a `t` tag with this value.
    #[must_use]
    pub fn hashtag(self, hashtag: impl Into<String>) -> Self {
        self.custom_tag(SingleLetterTag::LOWERCASE_T, hashtag)
    }

    /// Requires a `t` tag with one of these values.
    #[must_use]
    pub fn hashtags<S: Into<String>>(self, hashtags: impl IntoIterator<Item = S>) -> Self {
        self.custom_tags(SingleLetterTag::LOWERCASE_T, hashtags)
    }

    /// Requires a `d` tag with this value.
    #[must_use]
    pub fn identifier(self, identifier: impl Into<String>) -> Self {
        self.custom_tag(SingleLetterTag::LOWERCASE_D, identifier)
    }

    /// Requires an `a` tag naming this coordinate.
    #[must_use]
    pub fn coordinate(self, coordinate: &Coordinate) -> Self {
        self.custom_tag(SingleLetterTag::LOWERCASE_A, coordinate.to_string())
    }

    /// Requires an `a` tag naming one of these coordinates.
    #[must_use]
    pub fn coordinates<'a>(self, coordinates: impl IntoIterator<Item = &'a Coordinate>) -> Self {
        self.custom_tags(
            SingleLetterTag::LOWERCASE_A,
            coordinates.into_iter().map(Coordinate::to_string),
        )
    }

    /// Sets the earliest `created_at`.
    #[must_use]
    pub fn since(mut self, since: Timestamp) -> Self {
        self.since = Some(since);
        self
    }

    /// Sets the latest `created_at`.
    #[must_use]
    pub fn until(mut self, until: Timestamp) -> Self {
        self.until = Some(until);
        self
    }

    /// Sets the number of events a relay returns.
    #[must_use]
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Requires a tag `letter` with this value.
    #[must_use]
    pub fn custom_tag(self, letter: SingleLetterTag, value: impl Into<String>) -> Self {
        self.custom_tags(letter, [value])
    }

    /// Requires a tag `letter` with one of these values.
    #[must_use]
    pub fn custom_tags<S: Into<String>>(
        mut self,
        letter: SingleLetterTag,
        values: impl IntoIterator<Item = S>,
    ) -> Self {
        self.generic_tags
            .entry(letter)
            .or_default()
            .extend(values.into_iter().map(Into::into));
        self
    }

    /// Whether the filter can match no event: `ids`, `authors`, `kinds` or a tag's values is
    /// present and empty.
    pub fn matches_nothing(&self) -> bool {
        self.ids.as_ref().is_some_and(BTreeSet::is_empty)
            || self.authors.as_ref().is_some_and(BTreeSet::is_empty)
            || self.kinds.as_ref().is_some_and(BTreeSet::is_empty)
            || self.generic_tags.values().any(BTreeSet::is_empty)
    }

    /// Whether the filter has no constraint at all.
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

impl From<FilterSnapshot> for Vec<FilterSnapshot> {
    fn from(filter: FilterSnapshot) -> Self {
        vec![filter]
    }
}

impl Serialize for FilterSnapshot {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        if let Some(ids) = &self.ids {
            map.serialize_entry("ids", ids)?;
        }
        if let Some(authors) = &self.authors {
            map.serialize_entry("authors", authors)?;
        }
        if let Some(kinds) = &self.kinds {
            map.serialize_entry("kinds", kinds)?;
        }
        if let Some(since) = &self.since {
            map.serialize_entry("since", since)?;
        }
        if let Some(until) = &self.until {
            map.serialize_entry("until", until)?;
        }
        if let Some(limit) = &self.limit {
            map.serialize_entry("limit", limit)?;
        }
        for (letter, values) in &self.generic_tags {
            map.serialize_entry(&format!("#{letter}"), values)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for FilterSnapshot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FilterVisitor;

        impl<'de> Visitor<'de> for FilterVisitor {
            type Value = FilterSnapshot;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a NIP-01 filter object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut ids = None;
                let mut authors = None;
                let mut kinds = None;
                let mut since = None;
                let mut until = None;
                let mut limit = None;
                let mut generic_tags = BTreeMap::new();

                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    match key.as_ref() {
                        "ids" => {
                            if ids.is_some() {
                                return Err(de::Error::duplicate_field("ids"));
                            }
                            ids = Some(map.next_value::<BTreeSet<EventId>>()?);
                        }
                        "authors" => {
                            if authors.is_some() {
                                return Err(de::Error::duplicate_field("authors"));
                            }
                            authors = Some(map.next_value::<BTreeSet<PublicKey>>()?);
                        }
                        "kinds" => {
                            if kinds.is_some() {
                                return Err(de::Error::duplicate_field("kinds"));
                            }
                            kinds = Some(map.next_value::<BTreeSet<u16>>()?);
                        }
                        "since" => {
                            if since.is_some() {
                                return Err(de::Error::duplicate_field("since"));
                            }
                            since = Some(map.next_value::<Timestamp>()?);
                        }
                        "until" => {
                            if until.is_some() {
                                return Err(de::Error::duplicate_field("until"));
                            }
                            until = Some(map.next_value::<Timestamp>()?);
                        }
                        "limit" => {
                            if limit.is_some() {
                                return Err(de::Error::duplicate_field("limit"));
                            }
                            limit = Some(map.next_value::<usize>()?);
                        }
                        other => {
                            if let Some(suffix) = other.strip_prefix('#') {
                                let letter = SingleLetterTag::from_str(suffix).map_err(|_| {
                                    de::Error::custom(format!("invalid tag filter key `{other}`"))
                                })?;
                                if generic_tags.contains_key(&letter) {
                                    return Err(de::Error::custom(format!(
                                        "duplicate field `{other}`"
                                    )));
                                }
                                let values = map.next_value::<BTreeSet<String>>()?;
                                generic_tags.insert(letter, values);
                            } else {
                                let _ = map.next_value::<IgnoredAny>()?;
                            }
                        }
                    }
                }

                Ok(FilterSnapshot {
                    ids,
                    authors,
                    kinds,
                    since,
                    until,
                    limit,
                    generic_tags,
                })
            }
        }

        deserializer.deserialize_map(FilterVisitor)
    }
}

/// Returns whether an event matches one NIP-01 filter, ignoring its limit.
pub fn matches_filter(event: &Event, filter: &FilterSnapshot) -> bool {
    if filter.generic_tags.is_empty() {
        matches_fields(event, filter)
    } else {
        PreparedEvent::new(event).matches(filter)
    }
}

/// Borrows an event and prepares its searchable tag values once for repeated filter matching.
pub struct PreparedEvent<'a> {
    event: &'a Event,
    tags: BTreeMap<SingleLetterTag, BTreeSet<&'a str>>,
}

impl<'a> PreparedEvent<'a> {
    /// Prepares the event's single-letter tag names and first values.
    pub fn new(event: &'a Event) -> Self {
        let mut tags = BTreeMap::<SingleLetterTag, BTreeSet<&str>>::new();
        for tag in event.tags.iter() {
            if let (Some(letter), Some(content)) = (tag.single_letter_tag(), tag.content()) {
                tags.entry(letter).or_default().insert(content);
            }
        }
        Self { event, tags }
    }

    /// The borrowed event.
    pub fn event(&self) -> &'a Event {
        self.event
    }

    /// Returns searchable tag names and values for candidate lookup.
    pub fn tag_values(&self) -> impl Iterator<Item = (SingleLetterTag, &'a str)> + '_ {
        self.tags
            .iter()
            .flat_map(|(letter, values)| values.iter().map(move |value| (*letter, *value)))
    }

    /// Matches one NIP-01 filter using the prepared tags, ignoring the filter's limit.
    pub fn matches(&self, filter: &FilterSnapshot) -> bool {
        matches_fields(self.event, filter)
            && filter.generic_tags.iter().all(|(letter, values)| {
                self.tags.get(letter).is_some_and(|contents| {
                    values.iter().any(|value| contents.contains(value.as_str()))
                })
            })
    }
}

fn matches_fields(event: &Event, filter: &FilterSnapshot) -> bool {
    filter
        .ids
        .as_ref()
        .is_none_or(|ids| ids.contains(&event.id))
        && filter
            .authors
            .as_ref()
            .is_none_or(|authors| authors.contains(&event.pubkey))
        && filter
            .kinds
            .as_ref()
            .is_none_or(|kinds| kinds.contains(&event.kind))
        && filter.since.is_none_or(|since| event.created_at >= since)
        && filter.until.is_none_or(|until| event.created_at <= until)
}
