use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use fava_live::{Input, Live, Value};
use fava_primitives::{
    Coordinate, EventId, FilterSnapshot, Kind, PublicKey, SingleLetterTag, Timestamp,
};

use crate::Values;

/// What a filter reads, live: a [`FilterSnapshot`] per filter.
///
/// Every observation and query takes one. It comes from a [`Filter`], `&Filter`, an array or
/// `Vec` of them, or [`FilterInput::live`].
#[derive(Clone)]
pub struct FilterInput {
    filters: Live<Vec<FilterSnapshot>>,
}
impl FilterInput {
    /// A list of filters computed from other live values, whose number can change: one filter per
    /// joined group, or a feed's heads and pages. One filter is a [`Filter`].
    pub fn live(filters: Live<Vec<FilterSnapshot>>) -> Self {
        Self { filters }
    }
    /// The filters now, changing as the input does. It reads closed once nothing can change.
    pub fn filters(&self) -> Live<Vec<FilterSnapshot>> {
        self.filters.clone()
    }
    fn of<'a>(filters: impl IntoIterator<Item = &'a Filter>) -> Self {
        let lives: Vec<Live<FilterSnapshot>> = filters.into_iter().map(Filter::snapshot).collect();
        let inputs: Vec<Input> = lives.iter().map(Input::from).collect();
        Self::live(Live::derived(inputs, move || {
            lives
                .iter()
                .map(|live| (*live.snapshot()).clone())
                .collect()
        }))
    }
}
impl From<&Filter> for FilterInput {
    fn from(filter: &Filter) -> Self {
        Self::of([filter])
    }
}
impl From<Filter> for FilterInput {
    fn from(filter: Filter) -> Self {
        Self::of([&filter])
    }
}
impl<const N: usize> From<[Filter; N]> for FilterInput {
    fn from(filters: [Filter; N]) -> Self {
        Self::of(&filters)
    }
}
impl From<Vec<Filter>> for FilterInput {
    fn from(filters: Vec<Filter>) -> Self {
        Self::of(&filters)
    }
}

/// One field of a filter and its current values. Each applies [`FilterSnapshot`]'s setter of the
/// same name.
#[derive(Clone)]
enum Field {
    Ids(BTreeSet<EventId>),
    Authors(BTreeSet<PublicKey>),
    Kinds(BTreeSet<Kind>),
    Events(BTreeSet<EventId>),
    Pubkeys(BTreeSet<PublicKey>),
    Hashtags(BTreeSet<String>),
    Identifier(BTreeSet<String>),
    Coordinates(BTreeSet<Coordinate>),
    Tag(SingleLetterTag, BTreeSet<String>),
    Since(Timestamp),
    Until(Timestamp),
    Limit(usize),
}
/// Which filter field a [`Field`] writes. `events`, `pubkeys`, `hashtags`, `identifier` and
/// `coordinates` write the tag fields `e`, `p`, `t`, `d` and `a`, as `custom_tags` does.
#[derive(PartialEq, Eq)]
enum Key {
    Ids,
    Authors,
    Kinds,
    Tag(SingleLetterTag),
    Since,
    Until,
    Limit,
}
impl Field {
    fn key(&self) -> Key {
        match self {
            Self::Ids(_) => Key::Ids,
            Self::Authors(_) => Key::Authors,
            Self::Kinds(_) => Key::Kinds,
            Self::Events(_) => Key::Tag(SingleLetterTag::LOWERCASE_E),
            Self::Pubkeys(_) => Key::Tag(SingleLetterTag::LOWERCASE_P),
            Self::Hashtags(_) => Key::Tag(SingleLetterTag::LOWERCASE_T),
            Self::Identifier(_) => Key::Tag(SingleLetterTag::LOWERCASE_D),
            Self::Coordinates(_) => Key::Tag(SingleLetterTag::LOWERCASE_A),
            Self::Tag(letter, _) => Key::Tag(*letter),
            Self::Since(_) => Key::Since,
            Self::Until(_) => Key::Until,
            Self::Limit(_) => Key::Limit,
        }
    }
    fn apply(&self, filter: FilterSnapshot) -> FilterSnapshot {
        match self {
            Self::Ids(ids) => filter.ids(ids.iter().copied()),
            Self::Authors(authors) => filter.authors(authors.iter().copied()),
            Self::Kinds(kinds) => filter.kinds(kinds.iter().copied()),
            Self::Events(ids) => filter.events(ids.iter().copied()),
            Self::Pubkeys(keys) => filter.pubkeys(keys.iter().copied()),
            Self::Hashtags(tags) => filter.hashtags(tags.iter().cloned()),
            Self::Identifier(values) => {
                filter.custom_tags(SingleLetterTag::LOWERCASE_D, values.iter().cloned())
            }
            Self::Coordinates(coordinates) => filter.coordinates(coordinates),
            Self::Tag(letter, values) => filter.custom_tags(*letter, values.iter().cloned()),
            Self::Since(since) => filter.since(*since),
            Self::Until(until) => filter.until(*until),
            Self::Limit(limit) => filter.limit(*limit),
        }
    }
}

struct Fields {
    /// One entry per field set. Replacing an entry rebinds that field.
    list: Value<Vec<Live<Field>>>,
    /// Serializes setters.
    setting: Mutex<()>,
}

/// A filter the app can change later: every field holds a [`Live`] of its value.
///
/// A setter takes `&self`, replaces that field and returns a clone of the handle, so building a
/// filter and changing it later are the same call. Clones share one filter, and a subscription
/// built from the filter follows its changes:
///
/// ```
/// # use fava_observations::{Filter, FilterInput};
/// # use fava_primitives::{Kind, PublicKey};
/// # use fava_live::Live;
/// # use std::collections::BTreeSet;
/// # fn demo(followed: Live<BTreeSet<PublicKey>>, carol: PublicKey) {
/// let filter = Filter::new().kinds(Kind::TEXT_NOTE).authors(followed);
/// let input = FilterInput::from(&filter); // what a subscription reads
///
/// filter.kinds([Kind::TEXT_NOTE, Kind::from(30023)]); // the input now holds both kinds
/// filter.authors([carol]); // a plain value replaces the binding
/// # }
/// ```
///
/// A setter's value is a plain value (a [`Live`] that never changes) or a `Live` it follows; see
/// [`Values`]. A setter replaces what its field held, an earlier binding included. An empty set
/// matches nothing. `events` and `custom_tags(e, ..)` write the same field.
#[derive(Clone)]
pub struct Filter {
    fields: Arc<Fields>,
}
impl Default for Filter {
    fn default() -> Self {
        Self::new()
    }
}
macro_rules! set_fields {
    ($($(#[$doc:meta])* $name:ident: $value:ty => $field:ident),* $(,)?) => {$(
        $(#[$doc])*
        pub fn $name(&self, values: impl Values<$value>) -> Self {
            self.set(values.into_live().map(|values| Field::$field(values.clone())))
        }
    )*};
}
macro_rules! set_scalars {
    ($($(#[$doc:meta])* $name:ident: $value:ty => $field:ident),* $(,)?) => {$(
        $(#[$doc])*
        pub fn $name(&self, value: impl Into<Live<$value>>) -> Self {
            self.set(value.into().map(|value| Field::$field(*value)))
        }
    )*};
}
impl Filter {
    /// A filter that matches every event.
    pub fn new() -> Self {
        Self {
            fields: Arc::new(Fields {
                list: Value::new(Vec::new()),
                setting: Mutex::new(()),
            }),
        }
    }

    set_fields! {
        /// Accepted event ids.
        ids: EventId => Ids,
        /// Accepted authors.
        authors: PublicKey => Authors,
        /// Accepted kinds.
        kinds: Kind => Kinds,
        /// Requires an `e` tag with one of these event ids.
        events: EventId => Events,
        /// Requires a `p` tag with one of these public keys.
        pubkeys: PublicKey => Pubkeys,
        /// Requires a `t` tag with one of these values.
        hashtags: String => Hashtags,
        /// Requires a `d` tag with one of these values.
        identifier: String => Identifier,
        /// Requires an `a` tag naming one of these coordinates.
        coordinates: Coordinate => Coordinates,
    }
    set_scalars! {
        /// Earliest `created_at`.
        since: Timestamp => Since,
        /// Latest `created_at`.
        until: Timestamp => Until,
        /// Number of events a relay returns, and the cache's backfill bound.
        limit: usize => Limit,
    }

    /// Requires a tag `letter` with one of these values.
    pub fn custom_tags(&self, letter: SingleLetterTag, values: impl Values<String>) -> Self {
        self.set(
            values
                .into_live()
                .map(move |values| Field::Tag(letter, values.clone())),
        )
    }

    fn set(&self, field: Live<Field>) -> Self {
        let _setting = self.fields.setting.lock().expect("filter setters poisoned");
        let key = field.snapshot().key();
        let mut list = (*self.fields.list.snapshot()).clone();
        match list.iter().position(|held| held.snapshot().key() == key) {
            Some(index) => list[index] = field,
            None => list.push(field),
        }
        self.fields
            .list
            .set(list)
            .expect("a filter's fields are open while a handle exists");
        self.clone()
    }

    /// The fields folded into a [`FilterSnapshot`] by its own setters.
    fn snapshot(&self) -> Live<FilterSnapshot> {
        self.fields.list.live().all().map(|fields| {
            fields
                .iter()
                .fold(FilterSnapshot::new(), |filter, field| field.apply(filter))
        })
    }
}
