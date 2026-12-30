use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, Timestamp};

use crate::{ObservationAdmission, ObservationChange, ObservationChangeCallback};

/// What the selected events say about one value: how many name it, and when the newest and the
/// oldest of them were created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    /// The selected events that name the value; an event that names it twice counts once.
    pub events: usize,
    /// The newest `created_at` among those events.
    pub newest: Timestamp,
    /// The oldest `created_at` among those events held now.
    pub oldest: Timestamp,
}

/// The selected event IDs and creation times that name each mapped value. These are the
/// observation's existing mapping facts, for compositions that must count an event only once
/// even when several paths name the same value.
pub type Witnesses<V> = BTreeMap<V, BTreeMap<EventId, Timestamp>>;

/// What distinct event witnesses say about a value.
pub fn seen_from_witnesses(witnesses: &BTreeMap<EventId, Timestamp>) -> Option<Seen> {
    let newest = witnesses.values().max().copied()?;
    let oldest = witnesses.values().min().copied()?;
    Some(Seen {
        events: witnesses.len(),
        newest,
        oldest,
    })
}

/// The order of a list of values with their [`Seen`]. Ties go to the value's own order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Named by the most selected events first ("most tagged").
    Count,
    /// Named most recently first: by the newest `created_at` among the events that name it
    /// ("most recently tagged").
    Newest,
    /// Named first first: by the oldest `created_at` among the events that name it now ("ids
    /// were tagged in this order").
    Oldest,
}

impl By {
    /// `seen` as a list in this order.
    pub fn order<V: Ord + Clone>(self, seen: &BTreeMap<V, Seen>) -> Vec<(V, Seen)> {
        let mut list: Vec<(V, Seen)> = seen
            .iter()
            .map(|(value, seen)| (value.clone(), *seen))
            .collect();
        // The sort is stable, so equal entries stay in the value's order.
        match self {
            Self::Count => list.sort_by_key(|a| std::cmp::Reverse(a.1.events)),
            Self::Newest => list.sort_by_key(|a| std::cmp::Reverse(a.1.newest)),
            Self::Oldest => list.sort_by_key(|a| a.1.oldest),
        }
        list
    }
}

/// What [`mapped`] makes.
pub struct Mapped<V> {
    /// Pass it as the observation's `on_change`.
    pub on_change: ObservationChangeCallback,
    /// The values, live.
    pub values: Live<BTreeSet<V>>,
    /// What the selected events say about each value, live. It is read only when someone reads
    /// it; it changes with every selected event added or removed, where `values` changes only
    /// when the set does.
    pub seen: Live<BTreeMap<V, Seen>>,
    /// The distinct selected events that support each value. Membership-only changes and
    /// witness-only changes retain their separate native notification behavior.
    pub witnesses: Live<Witnesses<V>>,
}

/// The values `f` gives for an observation's selected events, live, and the callback that keeps
/// them: pass the callback as the observation's `on_change`.
///
/// A value is in the set while at least one selected event gives it. `f` runs once per selected
/// event; a replacement removes the old event's values and adds the new one's in one change. The
/// set is announced only when it differs from the last one announced, so republishing the same list
/// wakes nobody.
pub fn mapped<V, I>(f: impl Fn(&Event) -> I + Send + Sync + 'static) -> Mapped<V>
where
    V: Ord + Clone + Send + Sync + 'static,
    I: IntoIterator<Item = V>,
{
    // The held counts are the state; `version` only says that the set changed. A change costs the
    // values it moves, not the size of the set. The output copies the set when a reader reads it
    // (once per read after a change, so changes nobody reads between cost no copy).
    let held = Arc::new(Mutex::new(Held::default()));
    let version = Value::new(());
    // Set on every change that adds or removes an event, for the readers of `seen`.
    let events_version = Value::new(());
    // The outputs are derived so that whoever keeps them alive does not form a cycle with the
    // callback that holds the versions.
    let values = Live::derived([version.live().into()], {
        let held = Arc::clone(&held);
        move || {
            let held = held.lock().expect("mapped values poisoned");
            held.counts.keys().cloned().collect()
        }
    });
    let seen = Live::derived([events_version.live().into()], {
        let held = Arc::clone(&held);
        move || held.lock().expect("mapped values poisoned").seen()
    });
    let witnesses = Live::derived([events_version.live().into()], {
        let held = Arc::clone(&held);
        move || held.lock().expect("mapped values poisoned").witnesses()
    });
    let on_change: ObservationChangeCallback = Arc::new(move |change: ObservationChange| {
        let (differs, touched) = {
            let mut held = held.lock().expect("mapped values poisoned");
            for id in change.removed {
                held.remove(id);
            }
            for event in change.added_or_updated {
                // a same-id signature upgrade maps nothing
                held.insert(event.id, event.created_at, || f(&event));
            }
            (
                !std::mem::take(&mut held.flipped).is_empty(),
                std::mem::take(&mut held.touched),
            )
        };
        if touched {
            events_version.set(()).expect("open while held");
        }
        if differs {
            version.set(()).expect("open while held");
        }
        ObservationAdmission::Accepted
    });
    Mapped {
        on_change,
        values,
        seen,
        witnesses,
    }
}

/// Each selected event's values, and how many selected events give each value.
struct Held<V> {
    /// Each event's `created_at` and its values, each once.
    by_event: BTreeMap<EventId, (Timestamp, Vec<V>)>,
    counts: BTreeMap<V, usize>,
    /// The values that entered or left the set since the last change was announced, each once: a
    /// value that left and came back in the same change is not in it.
    flipped: BTreeSet<V>,
    /// Whether an event was added or removed since the last change was announced.
    touched: bool,
}
impl<V> Default for Held<V> {
    fn default() -> Self {
        Self {
            by_event: BTreeMap::new(),
            counts: BTreeMap::new(),
            flipped: BTreeSet::new(),
            touched: false,
        }
    }
}
impl<V: Ord + Clone> Held<V> {
    fn insert<I: IntoIterator<Item = V>>(
        &mut self,
        id: EventId,
        created_at: Timestamp,
        values: impl FnOnce() -> I,
    ) {
        if self.by_event.contains_key(&id) {
            return;
        }
        let mut values: Vec<V> = values().into_iter().collect();
        values.sort();
        values.dedup();
        for value in &values {
            let count = self.counts.entry(value.clone()).or_insert(0);
            *count += 1;
            let entered = *count == 1;
            if entered {
                self.flip(value);
            }
        }
        self.by_event.insert(id, (created_at, values));
        self.touched = true;
    }
    fn remove(&mut self, id: EventId) {
        let Some((_, values)) = self.by_event.remove(&id) else {
            return;
        };
        self.touched = true;
        for value in values {
            if let Some(count) = self.counts.get_mut(&value) {
                *count -= 1;
                if *count == 0 {
                    self.counts.remove(&value);
                    self.flip(&value);
                }
            }
        }
    }
    fn flip(&mut self, value: &V) {
        if !self.flipped.remove(value) {
            self.flipped.insert(value.clone());
        }
    }
    /// What the held events say about each value: one pass over the held (event, value) pairs.
    fn seen(&self) -> BTreeMap<V, Seen> {
        let mut seen: BTreeMap<V, Seen> = BTreeMap::new();
        for (created_at, values) in self.by_event.values() {
            for value in values {
                seen.entry(value.clone())
                    .and_modify(|seen| {
                        seen.events += 1;
                        seen.newest = seen.newest.max(*created_at);
                        seen.oldest = seen.oldest.min(*created_at);
                    })
                    .or_insert(Seen {
                        events: 1,
                        newest: *created_at,
                        oldest: *created_at,
                    });
            }
        }
        seen
    }

    fn witnesses(&self) -> Witnesses<V> {
        let mut witnesses = Witnesses::new();
        for (id, (created_at, values)) in &self.by_event {
            for value in values {
                witnesses
                    .entry(value.clone())
                    .or_default()
                    .insert(*id, *created_at);
            }
        }
        witnesses
    }
}
