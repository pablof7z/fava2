use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use fava_live::{Input, Live, Value};
use fava_primitives::{Coordinate, EventId, FilterSnapshot, PublicKey, SingleLetterTag, Timestamp};

use crate::live_query::{FilterLease, LiveQuery, NestedQueries, pieces_for_filter};
use crate::meet::{self, Moving, Piece};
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
impl From<FilterSnapshot> for Filter {
    fn from(snapshot: FilterSnapshot) -> Self {
        let filter = Filter::new();
        if let Some(ids) = snapshot.ids {
            filter.ids(ids);
        }
        if let Some(authors) = snapshot.authors {
            filter.authors(authors);
        }
        if let Some(kinds) = snapshot.kinds {
            filter.kinds(kinds);
        }
        if let Some(since) = snapshot.since {
            filter.since(since);
        }
        if let Some(until) = snapshot.until {
            filter.until(until);
        }
        if let Some(limit) = snapshot.limit {
            filter.limit(limit);
        }
        for (letter, values) in snapshot.generic_tags {
            filter.custom_tags(letter, values);
        }
        filter
    }
}

/// The filters folded into one live list of one-instant filters, one per handle, as one
/// operation reads them: each [`LiveQuery`] field is started through `nested`.
pub(crate) struct Folded {
    /// The filters the operation's observation reads. Where two or more inputs that can change
    /// meet, they change only when every query under them is current.
    pub(crate) used: Live<Vec<FilterSnapshot>>,
    /// Whether every query under the filters is current.
    pub(crate) whole: Live<bool>,
}

pub(crate) fn fold(filters: &[Filter], nested: &Arc<NestedQueries>) -> Folded {
    let unders: Vec<Under> = filters.iter().map(|filter| filter.under(nested)).collect();
    let whole = meet::all_true(unders.iter().map(|under| under.whole.clone()).collect());
    let inputs: Vec<Input> = unders
        .iter()
        .flat_map(|under| {
            [
                Input::from(&under.snapshot),
                Input::from(&under.whole),
                Input::from(&under.moving),
            ]
        })
        .collect();
    let unders = Arc::new(unders);
    let used = meet::gated(
        inputs,
        {
            let unders = Arc::clone(&unders);
            move || {
                let mut moving = Moving::default();
                for under in unders.iter() {
                    moving.add(&under.moving.snapshot());
                }
                moving.count()
            }
        },
        {
            let whole = whole.clone();
            move || *whole.snapshot()
        },
        move || {
            unders
                .iter()
                .map(|under| (*under.snapshot.snapshot()).clone())
                .collect()
        },
    );
    Folded { used, whole }
}

/// One filter as an operation reads it.
struct Under {
    snapshot: Live<FilterSnapshot>,
    /// Whether every query under the filter is current.
    whole: Live<bool>,
    /// How many of the filter's inputs can change.
    moving: Live<Moving>,
}

/// What `filter` holds now, as a one-instant [`FilterSnapshot`]. It reads and opens nothing: a
/// field that holds a [`LiveQuery`] reads as the empty set.
pub fn snapshot(filter: &Filter) -> FilterSnapshot {
    (*filter.plain().snapshot()).clone()
}

/// What a filter field holds: a list of parts, and the field's set is their union. Setters take
/// [`Values`]; nothing outside `fava` names this type.
#[doc(hidden)]
pub struct FieldValue<V>(pub(crate) Vec<Part<V>>);

/// A live set, or a query the operation that reads the filter starts.
pub(crate) enum Part<V> {
    Live(Live<BTreeSet<V>>),
    Query(LiveQuery<V>),
}
impl<V> Clone for Part<V> {
    fn clone(&self) -> Self {
        match self {
            Self::Live(live) => Self::Live(live.clone()),
            Self::Query(query) => Self::Query(query.clone()),
        }
    }
}

/// One field of a filter and its current values. Each applies [`FilterSnapshot`]'s setter of the
/// same name.
#[derive(Clone)]
enum Field {
    Ids(BTreeSet<EventId>),
    Authors(BTreeSet<PublicKey>),
    Kinds(BTreeSet<u16>),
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

/// A field as an operation reads it.
struct Started {
    field: Live<Field>,
    /// Whether every query under the field is current.
    current: Live<bool>,
    /// How many of the field's parts can change.
    moving: Moving,
    /// Active per-operation leases for nested queries started by this slot.
    _leases: Vec<FilterLease>,
}

type StartField = Arc<dyn Fn(&Arc<NestedQueries>) -> Started + Send + Sync>;

/// One field set on a filter.
#[derive(Clone)]
struct Slot {
    key: Key,
    /// The field as a plain read sees it: a query reads as the empty set.
    plain: Live<Field>,
    /// How many of the plain parts can change.
    plain_moving: Moving,
    /// The field as an operation reads it, starting its queries through the operation's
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
        let (mut lives, mut queries) = (Vec::new(), Vec::new());
        for part in value.0 {
            match part {
                Part::Live(live) => lives.push(live),
                Part::Query(query) => queries.push(Part::Query(query)),
            }
        }
        let plain_pieces =
            meet::fold_closed(lives.into_iter().map(Piece::plain).collect::<Vec<_>>());
        let plain_moving = meet::moving(&plain_pieces);
        let plain = meet::union(&plain_pieces).map({
            let wrap = wrap.clone();
            move |values| wrap(values.clone())
        });
        let start: Option<StartField> = (!queries.is_empty()).then(|| {
            Arc::new(move |nested: &Arc<NestedQueries>| {
                let mut all = plain_pieces.clone();
                let (query_pieces, leases) = pieces_for_filter(queries.clone(), nested);
                all.extend(query_pieces);
                let all = meet::fold_closed(all);
                let wrap = wrap.clone();
                Started {
                    field: meet::union(&all).map(move |values| wrap(values.clone())),
                    current: meet::all_current(&all),
                    moving: meet::moving(&all),
                    _leases: leases,
                }
            }) as StartField
        });
        Self {
            key: plain.snapshot().key(),
            plain,
            plain_moving,
            start,
        }
    }
    fn started(&self, nested: &Arc<NestedQueries>) -> Started {
        match &self.start {
            Some(start) => start(nested),
            None => Started {
                field: self.plain.clone(),
                current: Live::fixed(true),
                moving: self.plain_moving.clone(),
                _leases: Vec::new(),
            },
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
/// # use fava_primitives::{KIND_TEXT_NOTE, PublicKey};
/// # use fava_live::Live;
/// # use std::collections::BTreeSet;
/// # fn demo(followed: Live<BTreeSet<PublicKey>>, carol: PublicKey) {
/// let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(followed);
/// let subscribed: Vec<Filter> = (&filter).into(); // what a subscription reads
///
/// filter.kinds([KIND_TEXT_NOTE, 30023]); // the subscription now reads both kinds
/// filter.authors([carol]); // a plain value replaces the binding
/// # }
/// ```
///
/// A setter's value is a plain value (a [`Live`] that never changes) or a `Live` it follows; see
/// [`Values`]. A setter replaces what its field held, an earlier binding included. An empty set
/// matches nothing. `events` and `custom_tags(e, ..)` write the same field.
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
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
            let moving = if plain.is_closed() {
                Moving::default()
            } else {
                Moving::one_set()
            };
            self.set(Slot {
                key: plain.snapshot().key(),
                plain,
                plain_moving: moving,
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
        kinds: u16 => Kinds,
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
        snapshot_of(
            self.fields
                .list
                .live()
                .map(|slots| slots.iter().map(|slot| slot.plain.clone()).collect()),
        )
    }

    /// This filter as one operation reads it: a [`LiveQuery`] field is started through `nested`,
    /// and the result follows the handle's rebinds.
    fn under(&self, nested: &Arc<NestedQueries>) -> Under {
        let started = Arc::clone(nested);
        let slots: Live<Vec<Started>> = self.fields.list.live().map(move |slots| {
            let fields = slots.iter().map(|slot| slot.started(&started)).collect();
            // A query the list no longer holds stops now, not when another one starts.
            started.sweep();
            fields
        });
        let snapshot = snapshot_of(
            slots.map(|slots| slots.iter().map(|started| started.field.clone()).collect()),
        );
        let whole = slots
            .map(|slots| {
                slots
                    .iter()
                    .map(|started| started.current.clone())
                    .collect::<Vec<Live<bool>>>()
            })
            .all()
            .map(|currents| currents.iter().all(|current| **current));
        let moving = slots.map(|slots| {
            let mut moving = Moving::default();
            for started in slots.iter() {
                moving.add(&started.moving);
            }
            moving
        });
        Under {
            snapshot,
            whole,
            moving,
        }
    }
}

fn snapshot_of(fields: Live<Vec<Live<Field>>>) -> Live<FilterSnapshot> {
    fields.all().map(|fields| {
        fields
            .iter()
            .fold(FilterSnapshot::new(), |filter, field| field.apply(filter))
    })
}
