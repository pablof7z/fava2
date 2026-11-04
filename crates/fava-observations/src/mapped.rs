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
/// set is announced only when it differs from the last one announced, so republishing the same list
/// wakes nobody.
pub fn mapped<V, I>(
    f: impl Fn(&Event) -> I + Send + Sync + 'static,
) -> (ObservationChangeCallback, Live<BTreeSet<V>>)
where
    V: Ord + Clone + Send + Sync + 'static,
    I: IntoIterator<Item = V>,
{
    // The held counts are the state; `version` only says that the set changed. A change costs the
    // values it moves, not the size of the set. The output copies the set when a reader reads it
    // (once per read after a change, so changes nobody reads between cost no copy).
    let held = Arc::new(Mutex::new(Held::default()));
    let version = Value::new(());
    // The output is derived so that whoever keeps it alive does not form a cycle with the
    // callback that holds `version`.
    let output = Live::derived([version.live().into()], {
        let held = Arc::clone(&held);
        move || {
            let held = held.lock().expect("mapped values poisoned");
            held.counts.keys().cloned().collect()
        }
    });
    let callback: ObservationChangeCallback = Arc::new(move |change: ObservationChange| {
        let differs = {
            let mut held = held.lock().expect("mapped values poisoned");
            for id in change.removed {
                held.remove(id);
            }
            for event in change.added_or_updated {
                held.insert(event.id, || f(&event)); // a same-id signature upgrade maps nothing
            }
            !std::mem::take(&mut held.flipped).is_empty()
        };
        if differs {
            version.set(()).expect("open while held");
        }
    });
    (callback, output)
}

/// Each selected event's values, and how many selected events give each value.
struct Held<V> {
    by_event: BTreeMap<EventId, Vec<V>>,
    counts: BTreeMap<V, usize>,
    /// The values that entered or left the set since the last change was announced, each once: a
    /// value that left and came back in the same change is not in it.
    flipped: BTreeSet<V>,
}
impl<V> Default for Held<V> {
    fn default() -> Self {
        Self {
            by_event: BTreeMap::new(),
            counts: BTreeMap::new(),
            flipped: BTreeSet::new(),
        }
    }
}
impl<V: Ord + Clone> Held<V> {
    fn insert<I: IntoIterator<Item = V>>(&mut self, id: EventId, values: impl FnOnce() -> I) {
        if self.by_event.contains_key(&id) {
            return;
        }
        let values: Vec<V> = values().into_iter().collect();
        for value in &values {
            let count = self.counts.entry(value.clone()).or_insert(0);
            *count += 1;
            let entered = *count == 1;
            if entered {
                self.flip(value);
            }
        }
        self.by_event.insert(id, values);
    }
    fn remove(&mut self, id: EventId) {
        for value in self.by_event.remove(&id).into_iter().flatten() {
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
}
