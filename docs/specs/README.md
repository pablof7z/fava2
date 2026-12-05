# fava2 specifications

Each area of the product is specified in its own file here.

What the user asked for is recorded in `docs/EXPLICIT_REQUIREMENTS.md`.
[Requirements](meta/requirements.md) explains how that ledger and these specs are kept apart;
[Documentation](meta/documentation.md) explains how these specs are organized and written.

- [Product](product.md): what fava2 is for and the rules that span every area.
- [fava-primitives](primitives.md): Nostr's values (events, ids, keys, signatures, kinds, tags, filters, relay URLs) that every crate shares.
- [fava-event-builder](event-builder.md): the event-construction DSL, JSON drafts and finalization.
- [fava-nip19](nip19.md): encoding and decoding every NIP-19 key, id and shareable reference.
- [fava-nip49](nip49.md): password encryption and decryption of private keys as `ncryptsec`.
- [fava-nip51](nip51.md): the list primitive, public and encrypted items of any kind, that list crates build on.
- [fava-live](live-values.md): `Live<T>`, the changed-then-reread signal, and derived values.
- [fava-signer](signer.md): the `Signer` trait and its errors; scopes carry the signer.
- [Authentication](authentication.md): NIP-42 AUTH, the app's policy, and which account a connection is authenticated as.
- [fava-relay and fava-relay-pools](relays.md): connections, REQ sharing and coverage, sends, and relay documents.
- [fava-relay-server](relay-server.md): thin Rust-only NIP-01/NIP-11/NIP-42 relay server and policy hooks over fava-event-store.
- [fava-event-store](event-store.md): read-visible cache state, physical storage, fava-event-store-sqlite and fava-event-store-memory.
- [fava-events](events.md): shared event knowledge, merging, replacement, deletion and expiry.
- [fava-observations](observations.md): filtered views, affected-reader matching and final selection.
- [fava-subscriptions](subscriptions.md): routing and per-relay demand and progress.
- [fava-publications](publications.md): admission, signing, destinations, stop, and restart.
- [fava-routing](routing.md): routers, the outbox and hints routers, and how routes grow.
- [fava-scope](scope.md): the scope an operation runs under, and `FavaHandle`.
- [fava](fava.md): assembly and the single entry point.
- [fava-feed](feed.md): one ordered list of events merged from several sources, with older pages on demand.
- [fava-profile](profile.md): reading and editing a kind 0 profile.
- [fava-napplets](napplets.md): read-only NIP-5D napplet manifest decoding and live resolution.
- [fava-blossom](blossom.md): Blossom media server lists (kind 10063) and streaming blob upload, download with fallback, list, and delete.
- [Protocols](protocols.md): crates that give a NIP its builders, decoders, and live values.
- [Swift bindings](swift-bindings.md): each crate's UniFFI projection, the Swift package build, and the iOS showcase app.
- [Native contract experiment](native-contract-experiment.md): independent Swift and Rust request sharing governed by shared scenarios.
- [End-to-end apps](e2e-apps.md): the example apps that prove the library, and the REPL engine.
- [Verification](verification.md): the gates, fixtures, benchmarks, and how the build is checked.
- [Boundaries](boundaries.md): who owns what, the single-responsibility rules, and how agents kept breaking them.
- [Miscellaneous](misc.md): demands that fit no area, such as how agents work with the user and
  one-off requests.

How the ledger and the specs were produced from the sessions is in
[`docs/notes/provenance.md`](../notes/provenance.md).
