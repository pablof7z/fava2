//! Queries in a session (`docs/specs/e2e-apps.md`, A103): a `LiveQuery` of keys, event ids or
//! text, the started set it gives, and the Rust function by name that maps an event to the set's
//! values. `fava` makes `LiveQuery` generic over the value; a session holds the three types a
//! filter field takes from a tag.

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::Arc;

use fava::{LiveQuery, RelayRequest, ValueSubscription};
use fava_live::{Changes, Live};
use fava_primitives::{Event, EventId, PublicKey};

use crate::value::{LiveView, Native, Value};

/// A Rust function from an event to values, named in a session by its path
/// (`Tags::public_keys`, `followed_keys`). Each is a plain `fn`, so it runs on the event worker.
#[derive(Clone, Copy)]
pub enum Mapping {
    /// Values for a `PublicKey` field (`authors`, `#p`).
    Keys(fn(&Event) -> Vec<PublicKey>),
    /// Values for an `EventId` field (`ids`, `#e`).
    Ids(fn(&Event) -> Vec<EventId>),
    /// Values for a text field (`#d`, `#t`, `#<letter>`).
    Texts(fn(&Event) -> Vec<String>),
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
}

/// A started [`Query`].
#[derive(Clone)]
pub enum Started {
    Keys(Arc<ValueSubscription<PublicKey>>),
    Ids(Arc<ValueSubscription<EventId>>),
    Texts(Arc<ValueSubscription<String>>),
}

impl Started {
    /// The set as a list, live.
    pub(crate) fn view(&self) -> LiveView {
        match self {
            Self::Keys(started) => {
                set_view(started.live(), |key| Value::Native(Native::PublicKey(*key)))
            }
            Self::Ids(started) => set_view(started.live(), |id| Value::Text(id.to_hex())),
            Self::Texts(started) => set_view(started.live(), |text| Value::Text(text.clone())),
        }
    }

    pub(crate) fn changes(&self) -> Vec<Changes> {
        self.view().changes()
    }

    pub(crate) fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        match self {
            Self::Keys(started) => started.requests(),
            Self::Ids(started) => started.requests(),
            Self::Texts(started) => started.requests(),
        }
    }

    pub(crate) fn close(&self) {
        match self {
            Self::Keys(started) => started.close(),
            Self::Ids(started) => started.close(),
            Self::Texts(started) => started.close(),
        }
    }

    pub(crate) fn stop(&self) {
        match self {
            Self::Keys(started) => started.stop(),
            Self::Ids(started) => started.stop(),
            Self::Texts(started) => started.stop(),
        }
    }
}

fn set_view<T: Ord + Send + Sync + 'static>(
    set: Live<BTreeSet<T>>,
    item: impl Fn(&T) -> Value + Send + Sync + 'static,
) -> LiveView {
    LiveView::new(set, move |set| Value::List(set.iter().map(&item).collect()))
}
