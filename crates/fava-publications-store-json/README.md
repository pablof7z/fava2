# fava-publications-store-json

An app-provided `fava_publications::PublicationStore` that keeps each publication intent as one
JSON file: `<directory>/<publication-id>.json`. Core `fava-publications` has no filesystem
implementation or encoding of its own; this is the crate that supplies one, so an app hands a
`JsonPublicationStore` to `Publications::open`/`open_with_delivery` to get durable, resumable
publications at all.

## `JsonPublicationStore`

```rust
use fava_publications_store_json::JsonPublicationStore;

let store = JsonPublicationStore::new("/path/to/publications");
```

`new(directory)` takes any `impl Into<PathBuf>`; it does nothing with the filesystem yet — the
directory is created lazily, on the first `save`.

It implements `fava_publications::PublicationStore`:

```text
trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}
```

- **`load`** reads every `*.json` file in the directory and deserializes each into a
  `PublicationRecord`. A missing directory is not a failure: `load` returns an empty `Vec` the same
  as an empty one. Any other filesystem or decoding error becomes `StoreFailure` (its `Display` is
  the underlying error's message; there is no further classification).
- **`save`** creates the directory if needed (`create_dir_all`), then writes the publication's
  current, complete state to `<directory>/<id>.json`, overwriting whatever was there. `Publications`
  calls `save` on admission and on every later transition of that publication, including terminal
  ones — this adapter has no retention or garbage-collection policy of its own: a publication's
  file stays on disk, at its last-saved state, for the life of the directory. Deleting or pruning
  terminal files is an app-level concern this crate does not perform.

Non-`.json` entries in the directory are ignored by `load`, so an app is free to keep other files
alongside the store's.

## Round-tripping a record

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use fava_publications::{PublicationRecord, PublicationStore};
use fava_publications_store_json::JsonPublicationStore;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

let directory = std::env::temp_dir().join(format!("fava-pub-json-readme-{}", std::process::id()));
let store = JsonPublicationStore::new(&directory);

assert!(store.load().unwrap().is_empty()); // directory does not exist yet: not an error

let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&Keys::generate())
    .unwrap();
let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let publication = PublicationRecord {
    id: fava_publications::PublicationId::new(),
    record,
    scope: Default::default(),
    targets: BTreeSet::from([RelayUrl::parse("wss://relay.example").unwrap()]),
    answers: BTreeMap::new(),
    routing_finished: false,
    stopped: false,
};

store.save(&publication).unwrap();

assert!(directory.join(format!("{}.json", publication.id)).exists());
assert_eq!(store.load().unwrap(), vec![publication]);

std::fs::remove_dir_all(directory).unwrap();
```

## Composing with `Publications`

The usual way an app meets this crate is indirectly, through `fava_publications::Publications`,
which loads every record on `open`/`open_with_delivery` and calls `save` again on every admitted
publication and later transition. Reopening with the same directory restores the full record,
including the `ResolvedScope` that directed it:

```rust
use std::collections::BTreeSet;
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use fava_publications::Publications;
use fava_publications_store_json::JsonPublicationStore;
use fava_scope::{ResolvedScope, Scope, Sources};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

let directory = std::env::temp_dir().join(format!("fava-pub-json-readme-publications-{}", std::process::id()));
let relay = RelayUrl::parse("wss://relay.example").unwrap();
let scope = ResolvedScope::from(Scope {
    sources: Sources { on_relays: Some(BTreeSet::from([relay.clone()])), cache: Some(false), ..Default::default() },
    ..Default::default()
});
let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "offline")
    .custom_created_at(Timestamp::from_secs(7))
    .finalize(&Keys::generate())
    .unwrap();
let event: Event = signed.into();

// `emitted` is where Publications hands retained records to the rest of fava2 (ordinarily
// `fava-events`, through `Fava`'s drain); a closure is enough for this example.
let emitted = Arc::new(|_record: EventRecord| {});
let publications = Publications::open(JsonPublicationStore::new(&directory), emitted.clone()).unwrap();
let id = publications
    .publish(EventRecord::new(Arc::new(event), Default::default()), scope.clone())
    .unwrap();
drop(publications); // nothing left running; the file on disk is the only surviving state

let reopened = Publications::open(JsonPublicationStore::new(&directory), emitted).unwrap();
let publication = reopened.publication(id).unwrap();

assert_eq!(publication.scope, scope);
assert_eq!(publication.record.relays().get(&relay), Some(&None)); // the intended-relay fact survived

std::fs::remove_dir_all(directory).unwrap();
```
