# Verification

Source baseline: local `master` at `d9a16e800208bc624111db5995c4813d3ab689b8`.
No Git remote is configured. The change was implemented directly in the shared
worktree; unrelated untracked spike evidence was not modified or staged.

## Ownership result

- Publications directly retains Accounts signing requests, Routing routes and
  Relays sends. The Fava delivery/signing/routing attachments are deleted.
- Accounts owns wait, signer invocation, validation, cancellation and shutdown
  completion for signing work.
- Relays owns connection demand, AUTH, incoming Events acceptance, filter
  grouping, wire REQ identity and send results.
- Routing owns router execution, per-portion fallback gates, accumulated
  relay/filter selection and Route lifetime. Built-in routers own their
  fixed-source discovery subscriptions through weak Subscriptions access.
- Subscriptions owns logical query evaluation and consumes Routes; it no longer
  owns a second routing executor or registry.
- Fava constructs owners, installs the shared engine, delegates public verbs and
  composes shutdown. It does not translate delivery messages or progress work.

The named deleted production vocabulary has no Rust source matches:
`SendDemand`, `PublicationRoutes`, `PublicationRouting`, `AssemblyWork`,
`AccountsAuthenticationSigner`, `EventsAccess`, `DestinationReason`,
`DestinationProposal`, `RouteContribution`, `SupportingWork`, public
`send_demand()` and public `record_delivery()`.

Legacy publication destination reason values `0..=4` remain accepted only by
the private decoder and are discarded. New records omit that field. Real Redb
fixtures cover open, ordinary commit, aborted/indeterminate failure, reopen and
non-replay of terminal delivery state.

## Gates

- Stable-source Nextest, excluding only fixture-dependent Cargo binaries:
  **260/260 passed** across 42 binaries, run
  `56ffc2b1-259c-4fc0-8372-f1f70a57cc2a`. The unfiltered Cargo run compiled all
  targets; fixture tests failed only because Cargo does not supply the declared
  `FAVA_E2E_*_BIN` inputs.
- Workspace doctests: **6/6 passed**.
- Strict workspace Clippy (`-D warnings`): passed.
- `cargo fmt --check`, `git diff --check`, locked/offline metadata and
  `tools/check-build-parity.sh`: passed. Parity covers 20 production crates,
  nine E2E apps and fixture inputs.
- OpenSpec strict validation: passed.
- `publication-progress` focused Cargo unit, Clippy, Bazel unit and real fixture
  E2E: passed; the E2E observed a route grow from zero destinations and the
  later relay delivery become Accepted.
- Full uncached Bazel: **38/38 passed**, invocation
  `c4556964-4aa7-49fa-be09-eb6e0f96f4c0`. Its declared local fixtures exercised
  publication progression, NIP-42, routing, queries, replacement and groups.
  The Accounts signer-lifetime test also passed 20/20 and 50/50 focused reruns
  after fixing a transient scheduler reference at owner drop.

The full Bazel suite supplies all declared local relay fixtures. Optional public
or third-party relay behavior was not rerun; it is not required for the local
owner/lifetime contract and remains unverified by this change.

## Documentation

The active architecture pages now describe the implemented owner graph and
supersede pure-router and Subscriptions-owned routing text. OWN-11 is closed as
an ownership defect; the inherited `Unconfirmed -> Stopped` Publications policy
is intentionally unchanged. Pad
`fava2/2026-09-routed-req-resource-ownership` revision 37 adds the implemented
flow, startup order, deletion map and scoped-context follow-up.
