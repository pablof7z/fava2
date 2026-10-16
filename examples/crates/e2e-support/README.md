# e2e-support

Two small, independent things that `e2e-repl` and the fava2 example apps share so they don't each
reinvent them: `MemoryPublicationStore`, a volatile `PublicationStore` fixture, and
`nip01-wire-helper`, a standalone binary that signs and verifies real Nostr events on behalf of a
test harness that is not itself a signer. The disposable relay processes, the Python launcher and
the scenario scripts that drive a real wire protocol against an app under test are a separate thing
documented in [`live/README.md`](live/README.md); nothing here starts a relay or owns a socket.

## `MemoryPublicationStore`

A `Default`, `Clone` fixture implementing `fava_publications::PublicationStore` over an
`Arc<Mutex<BTreeMap<PublicationId, PublicationRecord>>>`. `load` returns every record currently
held, in id order; `save` inserts or overwrites the record under its `id`. Both always return `Ok`
here: cloning the fixture shares the same backing map, so every clone sees every other clone's
writes, but nothing survives past the last clone being dropped. Pass it wherever a crate under test
asks for a `PublicationStore` — `e2e-repl`'s `Session::new` does exactly that to assemble the
session's `Fava`.

```rust
use std::collections::BTreeMap;
use std::sync::Arc;

use e2e_support::MemoryPublicationStore;
use fava_event_model::EventRecord;
use fava_publications::{PublicationId, PublicationRecord, PublicationStore};
use fava_scope::ResolvedScope;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

let store = MemoryPublicationStore::new();
let signed = EventBuilder::new(Kind::TextNote, "hello").finalize(&Keys::generate())?;
let record = PublicationRecord {
    id: PublicationId::new(),
    record: EventRecord::new(Arc::new(signed.into()), BTreeMap::new()),
    scope: ResolvedScope::default(),
    targets: Default::default(),
    answers: Default::default(),
    routing_finished: false,
    stopped: false,
};

store.save(&record)?;
let clone = store.clone(); // shares the same backing map
assert_eq!(clone.load()?.len(), 1);
assert_eq!(clone.load()?[0].id, record.id);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`PublicationId`, `PublicationRecord` and the `PublicationStore` trait itself belong to
`fava-publications`; its own README documents the full publication lifecycle this record
participates in. `MemoryPublicationStore` only stores and returns whatever `PublicationRecord` it's
handed — it does not advance, route, or answer a publication.

## `nip01-wire-helper`

A standalone binary (`cargo run --bin nip01_wire`, Bazel `//examples/crates/e2e-support:nip01-wire`)
for a harness that must sign or verify a real Nostr event but is not itself a signer and must not
trust an unverified one. Python has no bundled BIP-340 Schnorr implementation, so the live harness
under `live/` shells out to this binary instead of skipping the check; Rust integration tests in
this crate (`tests/auth_profiles.rs`, `tests/ordinary_checks.rs`) do the same, passing its path as
`FAVA_E2E_NIP01_WIRE_BIN` (Bazel) or reading `CARGO_BIN_EXE_nip01_wire` (Cargo) to hand to the same
launcher.

```text
nip01-wire-helper verify    < event.json           # exit 0 "ok", or exit 1 "invalid: <reason>"
nip01-wire-helper sign-auth < request.json          # prints the signed kind-22242 event JSON
nip01-wire-helper pubkey <secret-key-hex>           # prints the derived public key hex
nip01-wire-helper nsec <secret-key-hex>             # prints the derived secret key as bech32 nsec
```

`verify` reads one JSON-encoded event from stdin and checks its id and Schnorr signature; `invalid`
on stdout only means the input matched a well-known command string literally, every other outcome
is reported on stderr. `sign-auth` reads `{"secret_key": "<hex>", "relay": "<url>", "challenge":
"<text>"}` from stdin and prints a freshly signed NIP-42 kind-22242 `AUTH` event naming that relay
and challenge, letting a fixture-side probe connection (one that is not the application under test)
answer a relay's own challenge. `pubkey` and `nsec` derive the matching public key or bech32 secret
key from a hex secret key, with no event involved. Every subcommand exits non-zero without printing
a value on malformed input; `verify` additionally prints `ok`/`invalid: <reason>` rather than exit
status alone, since a caller usually wants the reason in its own failure message.

## Testing against these fixtures

`tests/auth_profiles.rs` and `tests/ordinary_checks.rs` are this crate's own proof that the shared
fixture profiles documented in `live/README.md` behave as described: they launch
`live/run-supervised.py` with a declared relay binary and this crate's `nip01-wire-helper`, then run
a Python probe against it. An e2e app crate does the same thing from its own integration test,
supplying its own application binary as the process `run-supervised.py` launches after `--`; see
`live/README.md` for the fixture profiles available and the environment variables each one injects.
