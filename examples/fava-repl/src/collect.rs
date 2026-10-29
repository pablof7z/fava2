//! Event collection, for modules that read a selected set.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava::{FilterInput, Scoped, SubscribeOptions, Subscription};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, Filter, Kind, PublicKey};

/// Collects this command's incremental subscription into an ordered view.
/// The callback edits the ID map; ordering is computed when the command reads it.
pub fn collect_events(
    scope: &Scoped,
    filters: impl Into<FilterInput>,
    options: SubscribeOptions,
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
    let subscription = scope.subscribe_with_options(
        filters,
        options,
        Arc::new(move |change| {
            {
                let mut events = events.lock().expect("REPL events poisoned");
                for id in change.removed {
                    events.remove(&id);
                }
                for event in change.added_or_updated {
                    events.insert(event.id, event);
                }
            }
            revision
                .set(revision.snapshot().wrapping_add(1))
                .expect("REPL events are open");
        }),
    );
    (subscription, output)
}

/// Builds the current live filter input for an author set. Replacing `authors`
/// refilters the existing subscription instead of opening another read path.
pub fn live_author_filters(kind: Kind, authors: Live<BTreeSet<PublicKey>>) -> FilterInput {
    FilterInput::live(
        authors.map(move |authors| vec![Filter::new().kind(kind).authors(authors.iter().copied())]),
    )
}
