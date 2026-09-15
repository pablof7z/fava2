use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier};

use fava_event_model::{Delivery, Source};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, RelayUrl};

static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

#[test]
fn five_relays_at_once_are_all_recorded_as_sources() {
    let path = std::env::temp_dir().join(format!(
        "fava-events-batch-{}-{}.db",
        std::process::id(),
        NEXT_PATH.fetch_add(1, Ordering::Relaxed)
    ));
    let store: SqliteEventStore = SqliteEventStore::create(&path, Default::default()).unwrap();
    let events = Events::new(store);
    let note = Arc::new(
        EventBuilder::new(Kind::TextNote, "five sources")
            .finalize(&Keys::generate())
            .unwrap(),
    );
    let relays: Vec<_> = (0..5)
        .map(|index| RelayUrl::parse(&format!("wss://r{index}.example")).unwrap())
        .collect();
    let barrier = Arc::new(Barrier::new(6));
    let threads: Vec<_> = relays
        .iter()
        .cloned()
        .map(|relay| {
            let events = events.clone();
            let note = Arc::clone(&note);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                events
                    .accept(&[Delivery {
                        event: note,
                        source: Source::Relay(relay),
                        searches: Default::default(),
                    }])
                    .into_iter()
                    .next()
                    .unwrap()
                    .unwrap();
            })
        })
        .collect();
    barrier.wait();
    for thread in threads {
        thread.join().unwrap();
    }

    let records = events.query(&[Filter::new().id(note.id)], None).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].sources(),
        &relays
            .into_iter()
            .map(Source::Relay)
            .collect::<BTreeSet<_>>()
    );
}
