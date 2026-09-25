# fava2 specifications

Each area of the product is specified in its own file here.

What the user asked for is recorded in `docs/EXPLICIT_REQUIREMENTS.md`.
[Requirements](meta/requirements.md) explains how that ledger and these specs are kept apart;
[Documentation](meta/documentation.md) explains how these specs are organized and written.

- [Product](product.md): what fava2 is for and the rules that span every area.
- [Live values](live-values.md): `Live<T>`, the changed-then-reread signal, and derived values.
- [Accounts](accounts.md): known accounts, the current account, signers, and signing.
- [Authentication](authentication.md): NIP-42 AUTH, the app's policy, and connection identity per account.
- [Relays](relays.md): connections, REQ sharing and coverage, sends, and relay documents.
- [Event store](event-store.md): the store contract, the Nostr rules a store applies, and SQLite.
- [Events](events.md): verify-once ingest, watches, and delivery to every holder.
- [Subscriptions](subscriptions.md): the one event level, requests, results, and relay status.
- [Publications](publications.md): admission, signing, destinations, stop, and restart.
- [Routing](routing.md): routers, the outbox and hints routers, and how routes grow.
- [Scope](scope.md): the scope an operation runs under, and `FavaHandle`.
- [Fava](fava.md): assembly and the single entry point.
- [Protocols](protocols.md): crates that give a NIP its builders, decoders, and live values.
- [End-to-end apps](e2e-apps.md): the example apps that prove the library, and the REPL engine.
- [Verification](verification.md): the gates, fixtures, benchmarks, and how the build is checked.
- [Boundaries](boundaries.md): who owns what, the single-responsibility rules, and how agents kept breaking them.
- [Miscellaneous](misc.md): demands that fit no area, such as how agents work with the user and
  one-off requests.

How the ledger and the specs were produced from the sessions is in
[`docs/notes/provenance.md`](../notes/provenance.md).
