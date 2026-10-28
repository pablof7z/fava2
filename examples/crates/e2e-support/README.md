# e2e-support

`MemoryPublicationStore`, a volatile `PublicationStore` fixture that `e2e-repl` and the fava2
example apps share so they don't each reinvent it. The disposable relay processes and the Python
launcher that drive a real wire protocol against an app under test are a separate thing
documented in [`live/README.md`](live/README.md); nothing here starts a relay or owns a socket.

## `MemoryPublicationStore`

A `Default`, `Clone` fixture implementing `fava_publications::PublicationStore` over an
`Arc<Mutex<BTreeMap<PublicationId, PublicationRecord>>>`. `load` returns every record currently
held, in id order; `save` inserts or overwrites the record under its `id`. Both always return `Ok`
— this fixture never produces a `StoreFailure` itself — except that a prior panic while either
method held the lock poisons the mutex, and every later `load`/`save` then panics too
(`.expect("memory publication store poisoned")`) rather than returning one. The `Arc<Mutex<..>>`
is what lets one `MemoryPublicationStore` satisfy `PublicationStore: Send + Sync + 'static` while
staying shared: cloning it shares the same backing map, so every clone observes every other
clone's writes, but nothing survives past the last clone being dropped. Pass it wherever a crate
under test asks for a `PublicationStore` — `e2e-repl`'s `Session::new` does exactly that to
assemble the session's `Fava`.

```rust
use std::sync::Arc;

use e2e_support::MemoryPublicationStore;
use fava_publications::{FavaPublications, PublicationStore};
use fava_scope::{ResolvedScope, Scope};
use fava_event_builder::EventBuilder;
use fava_primitives::Kind;
use fava_test_support::TestAccount;

let store = MemoryPublicationStore::new();
let author = TestAccount::new("author");
let event = EventBuilder::new().kind(Kind::TEXT_NOTE).content("hello")
    .finalize(author.public_key()).unwrap();
let publications = FavaPublications::open(store.clone())?;
publications.on_event(Arc::new(|_| {}));
let id = publications.publish(
    Arc::new(event),
    ResolvedScope::from(Scope::new().with_signer(author.signer())),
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

## Testing against these fixtures

`tests/ordinary_checks.rs` is this crate's own proof that the shared fixture lifetime behaves as
described in `live/README.md`. The `ordinary` profile (the launcher's default) starts the
ordinary/indexer/fallback/failure fixtures from `FAVA_E2E_ORDINARY_RELAY_BIN` and
injects `FAVA_E2E_RELAY_URL`/`FAVA_E2E_INDEXER_URL`/`FAVA_E2E_FALLBACK_URL`/
`FAVA_E2E_FAILURE_INDEXER_URL` for the real app it launches after `--`.
`examples/e2e/relay-query-routing-explorer/tests/e2e.rs` is exactly this, against a real
compiled app:

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=/path/to/nostr-rs-relay
cargo test -p fava2-relay-query-routing-explorer --test e2e
```

which runs `run-supervised.py -- $CARGO_BIN_EXE_relay-query-routing-explorer` under `FAVA_E2E_PROFILE=ordinary`
and feeds a script (`scripts/query.txt`/`scripts/routing.txt`) over the app's stdin — the same
`e2e-repl` script grammar documented in that crate's own README. An e2e app crate under test wires
this up the same way from its own integration test, supplying its own application binary as the
process `run-supervised.py` launches; see `live/README.md` for the other fixture profiles and the
environment variables each one injects.
