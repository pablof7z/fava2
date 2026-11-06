//! Queries in a session (`docs/specs/e2e-apps.md`, A103): a `LiveQuery` of keys, event ids or
//! text, the started set it gives, and the Rust function by name that maps an event to the set's
//! values. `fava` makes `LiveQuery` generic over the value; a session holds the three types a
//! filter field takes from a tag.

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use fava::{By, LiveQuery, RelayRequest, Seen, ValueSubscription};
use fava_live::{Changes, Live};
use fava_primitives::{Event, EventId, PublicKey};
use serde_json::json;

use crate::value::{LiveView, Native, Value};

/// A Rust function from an event to values, named in a session by its path
/// (`public_keys`, `followed_keys`). Each holds a plain `fn`, so it runs on the event worker.
#[derive(Clone)]
pub enum Mapping {
    /// Values for a `PublicKey` field (`authors`, `#p`).
    Keys(Reader<PublicKey>),
    /// Values for an `EventId` field (`ids`, `#e`).
    Ids(Reader<EventId>),
    /// Values for a text field (`#d`, `#t`, `#<letter>`).
    Texts(Reader<String>),
}

/// A function from an event to the values it names.
pub type Reader<T> = Arc<dyn Fn(&Event) -> Vec<T> + Send + Sync>;

impl Mapping {
    /// The function `f`, whatever collection of keys it gives.
    pub fn keys<I: IntoIterator<Item = PublicKey> + 'static>(f: fn(&Event) -> I) -> Self {
        Self::Keys(Arc::new(move |event| f(event).into_iter().collect()))
    }

    /// The function `f`, whatever collection of event ids it gives.
    pub fn ids<I: IntoIterator<Item = EventId> + 'static>(f: fn(&Event) -> I) -> Self {
        Self::Ids(Arc::new(move |event| f(event).into_iter().collect()))
    }

    /// The function `f`, whatever collection of text it gives.
    pub fn texts<I: IntoIterator<Item = String> + 'static>(f: fn(&Event) -> I) -> Self {
        Self::Texts(Arc::new(move |event| f(event).into_iter().collect()))
    }
}

/// A query of one of the value types a session holds.
#[derive(Clone)]
pub enum Query {
    Keys(LiveQuery<PublicKey>),
    Ids(LiveQuery<EventId>),
    Texts(LiveQuery<String>),
}

impl Query {
    /// The query as a `LiveQuery<T>`, when it is one.
    pub(crate) fn get<T: Send + Sync + 'static>(&self) -> Option<LiveQuery<T>> {
        let held: &dyn Any = match self {
            Self::Keys(query) => query,
            Self::Ids(query) => query,
            Self::Texts(query) => query,
        };
        held.downcast_ref::<LiveQuery<T>>().cloned()
    }

    pub(crate) fn start(&self) -> Started {
        match self {
            Self::Keys(query) => Started::Keys(Arc::new(query.clone().start())),
            Self::Ids(query) => Started::Ids(Arc::new(query.clone().start())),
            Self::Texts(query) => Started::Texts(Arc::new(query.clone().start())),
        }
    }

    pub(crate) fn sorted(&self, by: By) -> Sorted {
        Sorted {
            query: self.clone(),
            by,
        }
    }
}

/// A [`Query`] with an order: `LiveQuery::sorted`.
#[derive(Clone)]
pub struct Sorted {
    query: Query,
    by: By,
}

impl Sorted {
    pub(crate) fn start(&self) -> Started {
        let by = self.by;
        match &self.query {
            Query::Keys(query) => Started::SortedKeys(Arc::new(query.clone().sorted(by).start())),
            Query::Ids(query) => Started::SortedIds(Arc::new(query.clone().sorted(by).start())),
            Query::Texts(query) => Started::SortedTexts(Arc::new(query.clone().sorted(by).start())),
        }
    }
}

/// A started [`Query`], or a started [`Sorted`] one.
#[derive(Clone)]
pub enum Started {
    Keys(Arc<ValueSubscription<PublicKey>>),
    Ids(Arc<ValueSubscription<EventId>>),
    Texts(Arc<ValueSubscription<String>>),
    SortedKeys(Arc<ValueSubscription<PublicKey, Vec<(PublicKey, Seen)>>>),
    SortedIds(Arc<ValueSubscription<EventId, Vec<(EventId, Seen)>>>),
    SortedTexts(Arc<ValueSubscription<String, Vec<(String, Seen)>>>),
}

impl Started {
    /// The set as a list, live; for a sorted query the list in order, each entry with its
    /// `events`, `newest` and `oldest`.
    pub(crate) fn view(&self) -> LiveView {
        match self {
            Self::Keys(started) => {
                set_view(started.live(), |key| Value::Native(Native::PublicKey(*key)))
            }
            Self::Ids(started) => set_view(started.live(), |id| Value::Text(id.to_hex())),
            Self::Texts(started) => set_view(started.live(), |text| Value::Text(text.clone())),
            Self::SortedKeys(started) => sorted_view(started.live(), PublicKey::to_hex),
            Self::SortedIds(started) => sorted_view(started.live(), EventId::to_hex),
            Self::SortedTexts(started) => sorted_view(started.live(), String::clone),
        }
    }

    /// The set, live, as a list in set order: for a sorted query too, where `view` is the ordered
    /// list. It is what a filter field takes.
    pub(crate) fn set_view(&self) -> LiveView {
        match self {
            Self::SortedKeys(started) => {
                set_view(started.set(), |key| Value::Native(Native::PublicKey(*key)))
            }
            Self::SortedIds(started) => set_view(started.set(), |id| Value::Text(id.to_hex())),
            Self::SortedTexts(started) => set_view(started.set(), |text| Value::Text(text.clone())),
            _ => self.view(),
        }
    }

    pub(crate) fn changes(&self) -> Vec<Changes> {
        self.view().changes()
    }

    /// The values as a card lists them, in the order `view` gives: each as text, with how many
    /// events name it when the query is sorted.
    pub(crate) fn entries(&self) -> Vec<(String, Option<usize>)> {
        fn set<T>(set: &BTreeSet<T>, text: impl Fn(&T) -> String) -> Vec<(String, Option<usize>)> {
            set.iter().map(|value| (text(value), None)).collect()
        }
        fn sorted<T>(
            list: &[(T, Seen)],
            text: impl Fn(&T) -> String,
        ) -> Vec<(String, Option<usize>)> {
            list.iter()
                .map(|(value, seen)| (text(value), Some(seen.events)))
                .collect()
        }
        match self {
            Self::Keys(started) => set(&started.live().snapshot(), PublicKey::to_hex),
            Self::Ids(started) => set(&started.live().snapshot(), EventId::to_hex),
            Self::Texts(started) => set(&started.live().snapshot(), String::clone),
            Self::SortedKeys(started) => sorted(&started.live().snapshot(), PublicKey::to_hex),
            Self::SortedIds(started) => sorted(&started.live().snapshot(), EventId::to_hex),
            Self::SortedTexts(started) => sorted(&started.live().snapshot(), String::clone),
        }
    }

    pub(crate) fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        match self {
            Self::Keys(started) => started.requests(),
            Self::Ids(started) => started.requests(),
            Self::Texts(started) => started.requests(),
            Self::SortedKeys(started) => started.requests(),
            Self::SortedIds(started) => started.requests(),
            Self::SortedTexts(started) => started.requests(),
        }
    }

    pub(crate) fn close(&self) {
        match self {
            Self::Keys(started) => started.close(),
            Self::Ids(started) => started.close(),
            Self::Texts(started) => started.close(),
            Self::SortedKeys(started) => started.close(),
            Self::SortedIds(started) => started.close(),
            Self::SortedTexts(started) => started.close(),
        }
    }

    pub(crate) fn stop(&self) {
        match self {
            Self::Keys(started) => started.stop(),
            Self::Ids(started) => started.stop(),
            Self::Texts(started) => started.stop(),
            Self::SortedKeys(started) => started.stop(),
            Self::SortedIds(started) => started.stop(),
            Self::SortedTexts(started) => started.stop(),
        }
    }

    /// A handle that does not keep the query open, for a card that must not.
    pub(crate) fn downgrade(&self) -> WeakStarted {
        match self {
            Self::Keys(started) => WeakStarted::Keys(Arc::downgrade(started)),
            Self::Ids(started) => WeakStarted::Ids(Arc::downgrade(started)),
            Self::Texts(started) => WeakStarted::Texts(Arc::downgrade(started)),
            Self::SortedKeys(started) => WeakStarted::SortedKeys(Arc::downgrade(started)),
            Self::SortedIds(started) => WeakStarted::SortedIds(Arc::downgrade(started)),
            Self::SortedTexts(started) => WeakStarted::SortedTexts(Arc::downgrade(started)),
        }
    }
}

/// A [`Started`] that does not keep the query open: [`Started::downgrade`].
pub(crate) enum WeakStarted {
    Keys(Weak<ValueSubscription<PublicKey>>),
    Ids(Weak<ValueSubscription<EventId>>),
    Texts(Weak<ValueSubscription<String>>),
    SortedKeys(Weak<ValueSubscription<PublicKey, Vec<(PublicKey, Seen)>>>),
    SortedIds(Weak<ValueSubscription<EventId, Vec<(EventId, Seen)>>>),
    SortedTexts(Weak<ValueSubscription<String, Vec<(String, Seen)>>>),
}

impl WeakStarted {
    /// The started query, while its holders keep it.
    pub(crate) fn upgrade(&self) -> Option<Started> {
        Some(match self {
            Self::Keys(started) => Started::Keys(started.upgrade()?),
            Self::Ids(started) => Started::Ids(started.upgrade()?),
            Self::Texts(started) => Started::Texts(started.upgrade()?),
            Self::SortedKeys(started) => Started::SortedKeys(started.upgrade()?),
            Self::SortedIds(started) => Started::SortedIds(started.upgrade()?),
            Self::SortedTexts(started) => Started::SortedTexts(started.upgrade()?),
        })
    }
}

fn sorted_view<T: Send + Sync + 'static>(
    list: Live<Vec<(T, Seen)>>,
    item: impl Fn(&T) -> String + Send + Sync + 'static,
) -> LiveView {
    LiveView::new(list, move |list| {
        Value::List(
            list.iter()
                .map(|(value, seen)| {
                    Value::from_json(json!({
                        "value": item(value),
                        "events": seen.events,
                        "newest": seen.newest.as_secs(),
                        "oldest": seen.oldest.as_secs(),
                    }))
                })
                .collect(),
        )
    })
}

fn set_view<T: Ord + Send + Sync + 'static>(
    set: Live<BTreeSet<T>>,
    item: impl Fn(&T) -> Value + Send + Sync + 'static,
) -> LiveView {
    LiveView::new(set, move |set| Value::List(set.iter().map(&item).collect()))
}
