use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Delivery, Events, SearchProvenance, Source};
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

struct Harness {
    events: Events<SqliteEventStore>,
    path: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "fava-events-search-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        cleanup(&path);
        let store = SqliteEventStore::create(&path, Default::default()).unwrap();
        Self {
            events: Events::new(store),
            path,
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        cleanup(&self.path);
    }
}

fn cleanup(path: &Path) {
    let _ = fs::remove_file(path);
    for suffix in ["-wal", "-shm"] {
        let mut value = OsString::from(path.as_os_str());
        value.push(suffix);
        let _ = fs::remove_file(PathBuf::from(value));
    }
}

fn relay() -> RelayUrl {
    RelayUrl::parse("wss://search.example").unwrap()
}

fn note(keys: &Keys, content: &str, created_at: u64) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .custom_created_at(Timestamp::from_secs(created_at))
        .finalize(keys)
        .unwrap()
}

fn delivery(event: Event, provenance: SearchProvenance) -> Delivery {
    Delivery::with_searches(
        Arc::new(event),
        Source::Relay(provenance.relay().clone()),
        [provenance],
    )
}

#[test]
fn two_search_texts_on_one_relay_have_distinct_provenance_sets() {
    let h = Harness::new();
    let first = SearchProvenance::new(relay(), "rust clients");
    let second = SearchProvenance::new(relay(), "nostr clients");
    let (first_view, _) = h.events.search(first.clone()).unwrap();
    let (second_view, _) = h.events.search(second.clone()).unwrap();
    let keys = Keys::generate();
    let rust = note(&keys, "ranked result one", 1);
    let nostr = note(&keys, "ranked result two", 2);

    h.events
        .accept(&[
            delivery(rust.clone(), first.clone()),
            delivery(nostr.clone(), second.clone()),
        ])
        .into_iter()
        .for_each(|result| result.unwrap());

    assert_eq!(
        first_view.current().keys().copied().collect::<Vec<_>>(),
        [rust.id]
    );
    assert_eq!(
        second_view.current().keys().copied().collect::<Vec<_>>(),
        [nostr.id]
    );
    assert_eq!(
        h.events.search(first).unwrap().1[0].searches(),
        &std::collections::BTreeSet::from([SearchProvenance::new(relay(), "rust clients")])
    );
}

#[test]
fn relay_ranked_result_does_not_need_to_contain_the_search_text() {
    let h = Harness::new();
    let provenance = SearchProvenance::new(relay(), "nostr clients");
    let (view, _) = h.events.search(provenance.clone()).unwrap();
    let result = note(&Keys::generate(), "amber hummingbird", 1);

    h.events.accept(&[delivery(result.clone(), provenance)])[0]
        .as_ref()
        .unwrap();

    assert_eq!(
        view.current().keys().copied().collect::<Vec<_>>(),
        [result.id]
    );
}

#[test]
fn search_provenance_disappears_when_supersession_hides_the_event() {
    let h = Harness::new();
    let provenance = SearchProvenance::new(relay(), "profile");
    let (view, _) = h.events.search(provenance.clone()).unwrap();
    let keys = Keys::generate();
    let old = EventBuilder::new(Kind::Metadata, "old")
        .custom_created_at(Timestamp::from_secs(1))
        .finalize(&keys)
        .unwrap();
    let new = EventBuilder::new(Kind::Metadata, "new")
        .custom_created_at(Timestamp::from_secs(2))
        .finalize(&keys)
        .unwrap();

    h.events
        .accept(&[delivery(old.clone(), provenance.clone())])[0]
        .as_ref()
        .unwrap();
    assert!(view.current().contains_key(&old.id));

    h.events
        .accept(&[Delivery::new(Arc::new(new), Source::Local)])[0]
        .as_ref()
        .unwrap();

    assert!(view.current().is_empty());
    assert!(h.events.search(provenance).unwrap().1.is_empty());
}
