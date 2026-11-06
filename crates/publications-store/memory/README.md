# fava-publications-store-memory

`MemoryPublicationStore`, a volatile `fava_publications::PublicationStore` that forgets everything
when the program ends. It sits next to `fava-publications-store-json` the way
`fava-event-store-memory` sits next to `fava-event-store-sqlite`. Tests, examples and `fava-repl`
use it where no publication needs to survive a restart.

## `MemoryPublicationStore`

A `Default`, `Clone` store implementing `fava_publications::PublicationStore` over an
`Arc<Mutex<BTreeMap<PublicationId, PublicationRecord>>>`. `load` returns every record currently
held, in id order; `save` inserts or overwrites the record under its `id`. Both always return `Ok`
— this store never produces a `StoreFailure` itself — except that a prior panic while either
method held the lock poisons the mutex, and every later `load`/`save` then panics too
(`.expect("memory publication store poisoned")`) rather than returning one. The `Arc<Mutex<..>>`
is what lets one `MemoryPublicationStore` satisfy `PublicationStore: Send + Sync + 'static` while
staying shared: cloning it shares the same backing map, so every clone observes every other
clone's writes, but nothing survives past the last clone being dropped. Pass it wherever a crate
under test asks for a `PublicationStore` — `fava-repl` does exactly that to assemble the
session's `Fava`.

```rust
use std::sync::Arc;

use fava_publications_store_memory::MemoryPublicationStore;
use fava_publications::{FavaPublications, PublicationStore};
use fava_scope::Scope;
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::KIND_TEXT_NOTE;
use fava_test_support::TestAccount;

let store = MemoryPublicationStore::new();
let author = TestAccount::new("author");
let event = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello")
    .finalize(author.public_key()).unwrap();
let publications = FavaPublications::open(store.clone())?;
publications.on_event(Arc::new(|_| {}));
let id = publications.publish(
    Arc::new(event),
    Scope::default().with_session(author.signer()),
)?;
let clone = store.clone(); // shares the same backing map
assert_eq!(clone.load()?.len(), 1);
assert_eq!(clone.load()?[0].id, id);
// `save` overwrites the record under its id, and every clone sees it.
let mut changed = clone.load()?[0].clone();
changed.stopped = true;
store.save(&changed)?;
assert_eq!(clone.load()?, vec![changed]);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`PublicationId`, `PublicationRecord` and the `PublicationStore` trait itself belong to
`fava-publications`; its own README documents the full publication lifecycle this record
participates in. `MemoryPublicationStore` only stores and returns whatever `PublicationRecord` it's
handed — it does not advance, route, or answer a publication.
