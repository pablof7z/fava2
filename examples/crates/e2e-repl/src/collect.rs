//! Event collection for REPL commands that inspect a complete selected set.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava::{FilterInput, ObservationChange, Scoped, Subscription};
use fava_event_model::Event;
use fava_live::{Live, Value};
use nostr::prelude::EventId;

/// Collects this command's incremental subscription into an ordered view.
/// The callback edits the ID map; ordering is computed when the command reads it.
pub fn collect_events(
    scope: &Scoped,
    filters: impl Into<FilterInput>,
) -> (Subscription, Live<Arc<[Arc<Event>]>>) {
    let events = Arc::new(Mutex::new(BTreeMap::<EventId, Arc<Event>>::new()));
    let revision = Value::new(0_u64);
    let selected = Arc::clone(&events);
    let output = revision.live().map(move |_| {
        let mut events: Vec<_> = selected
            .lock()
            .expect("REPL events poisoned")
            .values()
            .cloned()
            .collect();
        events.sort_by_key(|event| (Reverse(event.created_at), event.id));
        Arc::from(events)
    });
    let subscription = scope.subscribe(
        filters,
        Arc::new(move |change| {
            {
                let mut events = events.lock().expect("REPL events poisoned");
                match change {
                    ObservationChange::AddedOrUpdated(event) => {
                        events.insert(event.id, event);
                    }
                    ObservationChange::Removed(id) => {
                        events.remove(&id);
                    }
                }
            }
            revision
                .set(revision.snapshot().wrapping_add(1))
                .expect("REPL events are open");
        }),
    );
    (subscription, output)
}
