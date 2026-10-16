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
— this fixture never produces a `StoreFailure` itself — except that a prior panic while either
method held the lock poisons the mutex, and every later `load`/`save` then panics too
(`.expect("memory publication store poisoned")`) rather than returning one. The `Arc<Mutex<..>>`
is what lets one `MemoryPublicationStore` satisfy `PublicationStore: Send + Sync + 'static` while
staying shared: cloning it shares the same backing map, so every clone observes every other
clone's writes, but nothing survives past the last clone being dropped. Pass it wherever a crate
under test asks for a `PublicationStore` — `e2e-repl`'s `Session::new` does exactly that to
assemble the session's `Fava`.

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
this crate (`tests/auth_profiles.rs`, `tests/ordinary_checks.rs`) do the same. All three callers
hand the Python launcher the same runtime variable, `FAVA_E2E_NIP01_WIRE_BIN`, naming this binary's
path; only how a Rust test resolves that path at compile time differs — Bazel bakes it in via
`rustc_env = {"FAVA_E2E_NIP01_WIRE_RUNFILE": "$(rootpath :nip01-wire)"}` and reads it back with
`option_env!("FAVA_E2E_NIP01_WIRE_RUNFILE")`, Cargo reads its own
`option_env!("CARGO_BIN_EXE_nip01_wire")` — before either sets `FAVA_E2E_NIP01_WIRE_BIN` for the
launcher.

```text
nip01-wire-helper verify    < event.json           # stdout "ok" exit 0, else stderr exit 1/2
nip01-wire-helper sign-auth < request.json          # prints the signed kind-22242 event JSON
nip01-wire-helper pubkey <secret-key-hex-or-bech32>  # prints the derived public key hex
nip01-wire-helper nsec <secret-key-hex>             # prints the derived secret key as bech32 nsec
```

Exit codes distinguish "couldn't even attempt this" from "attempted and failed": `verify` exits 2
if stdin itself can't be read (stderr `invalid: could not read stdin`), exits 1 for a malformed
event or a failed id/signature check (stderr `invalid: <reason>`), and exits 0 with `ok` on stdout
once verification passes. `sign-auth` reads `{"secret_key": "<hex>", "relay": "<url>", "challenge":
"<text>"}` from stdin and prints a freshly signed NIP-42 kind-22242 `AUTH` event naming that relay
and challenge, letting a fixture-side probe connection (one that is not the application under test)
answer a relay's own challenge; a malformed request, an invalid `secret_key`, or an invalid `relay`
all exit 2, while the signing call itself failing exits 1. `pubkey` parses its argument with
`SecretKey::parse` (hex or bech32 `nsec`) and prints the public key's hex; `nsec` and `sign-auth`
both require hex specifically (`SecretKey::from_hex`) and reject a bech32 secret key. `pubkey` and
`nsec` both exit 2 for a missing or unparseable argument; `nsec` additionally exits 1 if bech32
encoding itself fails after a valid key was parsed. Running with no subcommand, or one that isn't
`verify`/`sign-auth`/`pubkey`/`nsec`, prints a usage line to stderr and exits 2.

## Testing against these fixtures

`tests/auth_profiles.rs` and `tests/ordinary_checks.rs` are this crate's own proof that the shared
fixture profiles documented in `live/README.md` behave as described: they launch
`live/run-supervised.py` with a declared relay binary and this crate's `nip01-wire-helper`, then run
a Python probe against it. The `ordinary` profile (the launcher's default) needs none of that: it
starts only the ordinary/indexer/fallback/failure fixtures from `FAVA_E2E_ORDINARY_RELAY_BIN` and
injects `FAVA_E2E_RELAY_URL`/`FAVA_E2E_INDEXER_URL`/`FAVA_E2E_FALLBACK_URL`/
`FAVA_E2E_FAILURE_INDEXER_URL` for the real app it launches after `--` — no `nip01-wire-helper`
involved. `examples/e2e/relay-query-routing-explorer/tests/e2e.rs` is exactly this, against a real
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
