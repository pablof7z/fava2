use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava_live::{Live, Value};
use fava_primitives::{Event, EventId};

use crate::{ObservationChange, ObservationChangeCallback};

/// The values `f` gives for an observation's selected events, live, and the callback that keeps
/// them: pass the callback as the observation's `on_change`.
///
/// A value is in the set while at least one selected event gives it. `f` runs once per selected
/// event; a replacement removes the old event's values and adds the new one's in one change. The
/// set is written only when it differs from the last one written, so republishing the same list
/// wakes nobody.
pub fn mapped<V, I>(
    f: impl Fn(&Event) -> I + Send + Sync + 'static,
) -> (ObservationChangeCallback, Live<BTreeSet<V>>)
where
    V: Ord + Clone + Send + Sync + 'static,
    I: IntoIterator<Item = V>,
{
    let values = Value::new(BTreeSet::new());
    // The output is derived so that whoever keeps it alive does not form a cycle with the
    // callback that holds `values`.
    let output = values.live().map(BTreeSet::clone);
    let held = Mutex::new(Held::default());
    let callback: ObservationChangeCallback = Arc::new(move |change: ObservationChange| {
        let mut held = held.lock().expect("mapped values poisoned");
        for id in change.removed {
            held.remove(id);
        }
        for event in change.added_or_updated {
            held.insert(event.id, || f(&event)); // a same-id signature upgrade maps nothing
        }
        let now: BTreeSet<V> = held.counts.keys().cloned().collect();
        if *values.snapshot() != now {
            values.set(now).expect("open while held");
        }
    });
    (callback, output)
}

/// Each selected event's values, and how many selected events give each value.
struct Held<V> {
    by_event: BTreeMap<EventId, Vec<V>>,
    counts: BTreeMap<V, usize>,
}
impl<V> Default for Held<V> {
    fn default() -> Self {
        Self {
            by_event: BTreeMap::new(),
            counts: BTreeMap::new(),
        }
    }
}
impl<V: Ord + Clone> Held<V> {
    fn insert<I: IntoIterator<Item = V>>(&mut self, id: EventId, values: impl FnOnce() -> I) {
        let Entry::Vacant(slot) = self.by_event.entry(id) else {
            return;
        };
        let values: Vec<V> = values().into_iter().collect();
        for value in &values {
            *self.counts.entry(value.clone()).or_insert(0) += 1;
        }
        slot.insert(values);
    }
    fn remove(&mut self, id: EventId) {
        for value in self.by_event.remove(&id).into_iter().flatten() {
            if let Some(count) = self.counts.get_mut(&value) {
                *count -= 1;
                if *count == 0 {
                    self.counts.remove(&value);
                }
            }
        }
    }
}
