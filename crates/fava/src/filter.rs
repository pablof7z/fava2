use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use fava_live::{Input, Live, Value};
use fava_primitives::{
    Coordinate, EventId, FilterSnapshot, Kind, PublicKey, SingleLetterTag, Timestamp,
};

use crate::live_query::{LiveQuery, NestedQueries};
use crate::values::Values;

impl From<&Filter> for Vec<Filter> {
    fn from(filter: &Filter) -> Self {
        vec![filter.clone()]
    }
}
impl From<Filter> for Vec<Filter> {
    fn from(filter: Filter) -> Self {
        vec![filter]
    }
}

/// The filters folded into one live list of one-instant filters, one per handle, as one
/// operation reads them: each [`LiveQuery`] field is started through `nested`.
pub(crate) fn fold(filters: &[Filter], nested: &Arc<NestedQueries>) -> Live<Vec<FilterSnapshot>> {
    let lives: Vec<Live<FilterSnapshot>> =
        filters.iter().map(|filter| filter.under(nested)).collect();
    let inputs: Vec<Input> = lives.iter().map(Input::from).collect();
    Live::derived(inputs, move || {
        lives
            .iter()
            .map(|live| (*live.snapshot()).clone())
            .collect()
    })
}

/// What `filter` holds now, as a one-instant [`FilterSnapshot`]. It reads and opens nothing: a
/// field that holds a [`LiveQuery`] reads as the empty set.
pub fn snapshot(filter: &Filter) -> FilterSnapshot {
    (*filter.plain().snapshot()).clone()
}

/// What a filter field holds: a live set, or a query the operation that reads the filter starts.
/// Setters take [`Values`]; nothing outside `fava` names this type.
#[doc(hidden)]
pub enum FieldValue<V> {
    Live(Live<BTreeSet<V>>),
    Query(LiveQuery<V>),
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
#[derive(Clone, Copy, PartialEq, Eq)]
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

type StartField = Arc<dyn Fn(&Arc<NestedQueries>) -> Live<Field> + Send + Sync>;

/// One field set on a filter.
#[derive(Clone)]
struct Slot {
    key: Key,
    /// The field as a plain read sees it: a query reads as the empty set.
    plain: Live<Field>,
    /// The field as an operation reads it, starting its query through the operation's
    /// [`NestedQueries`]. `None` when the field is just `plain`.
    start: Option<StartField>,
}
impl Slot {
    fn new<V>(
        value: FieldValue<V>,
        wrap: impl Fn(BTreeSet<V>) -> Field + Clone + Send + Sync + 'static,
    ) -> Self
    where
        V: Ord + Clone + Send + Sync + 'static,
    {
        match value {
            FieldValue::Live(live) => {
                let plain = live.map(move |values| wrap(values.clone()));
                Self {
                    key: plain.snapshot().key(),
                    plain,
                    start: None,
                }
            }
            FieldValue::Query(query) => {
                let plain = Live::fixed(wrap(BTreeSet::new()));
                Self {
                    key: plain.snapshot().key(),
                    plain,
                    start: Some(Arc::new(move |nested| {
                        let wrap = wrap.clone();
                        nested
                            .values(&query)
                            .map(move |values| wrap(values.clone()))
                    })),
                }
            }
        }
    }
    fn started(&self, nested: &Arc<NestedQueries>) -> Live<Field> {
        match &self.start {
            Some(start) => start(nested),
            None => self.plain.clone(),
        }
    }
}

struct Fields {
    /// One entry per field set. Replacing an entry rebinds that field.
    list: Value<Vec<Slot>>,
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
/// # use fava::Filter;
/// # use fava_primitives::{Kind, PublicKey};
/// # use fava_live::Live;
/// # use std::collections::BTreeSet;
/// # fn demo(followed: Live<BTreeSet<PublicKey>>, carol: PublicKey) {
/// let filter = Filter::new().kinds(Kind::TEXT_NOTE).authors(followed);
/// let subscribed: Vec<Filter> = (&filter).into(); // what a subscription reads
///
/// filter.kinds([Kind::TEXT_NOTE, Kind::from(30023)]); // the subscription now reads both kinds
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
            self.set(Slot::new(values.into_field(), Field::$field))
        }
    )*};
}
macro_rules! set_scalars {
    ($($(#[$doc:meta])* $name:ident: $value:ty => $field:ident),* $(,)?) => {$(
        $(#[$doc])*
        pub fn $name(&self, value: impl Into<Live<$value>>) -> Self {
            let plain = value.into().map(|value| Field::$field(*value));
            self.set(Slot {
                key: plain.snapshot().key(),
                plain,
                start: None,
            })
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
        self.set(Slot::new(values.into_field(), move |values| {
            Field::Tag(letter, values)
        }))
    }

    fn set(&self, slot: Slot) -> Self {
        let _setting = self.fields.setting.lock().expect("filter setters poisoned");
        let mut list = (*self.fields.list.snapshot()).clone();
        match list.iter().position(|held| held.key == slot.key) {
            Some(index) => list[index] = slot,
            None => list.push(slot),
        }
        self.fields
            .list
            .set(list)
            .expect("a filter's fields are open while a handle exists");
        self.clone()
    }

    /// The fields folded into a [`FilterSnapshot`] by its own setters, a query field reading as
    /// the empty set.
    fn plain(&self) -> Live<FilterSnapshot> {
        self.folded(|slot| slot.plain.clone(), None)
    }

    /// This filter as one operation reads it: a [`LiveQuery`] field is started through `nested`,
    /// and the result follows the handle's rebinds.
    fn under(&self, nested: &Arc<NestedQueries>) -> Live<FilterSnapshot> {
        let started = Arc::clone(nested);
        self.folded(move |slot| slot.started(&started), Some(Arc::clone(nested)))
    }

    fn folded(
        &self,
        pick: impl Fn(&Slot) -> Live<Field> + Send + Sync + 'static,
        sweeping: Option<Arc<NestedQueries>>,
    ) -> Live<FilterSnapshot> {
        self.fields
            .list
            .live()
            .map(move |slots| {
                let fields = slots.iter().map(&pick).collect::<Vec<Live<Field>>>();
                // A query the list no longer holds stops now, not when another one starts.
                if let Some(nested) = &sweeping {
                    nested.sweep();
                }
                fields
            })
            .all()
            .map(|fields| {
                fields
                    .iter()
                    .fold(FilterSnapshot::new(), |filter, field| field.apply(filter))
            })
    }
}
