## 1. Retained stop fact

- [x] 1.1 Add the private stopped fact, persist it beside retained `routing`,
  destinations, and answers, and make terminality require a destination set closed
  by `!routing || stopped`. Prove stopped, failed, and fully answered cases,
  restart, idempotence, and unchanged `all_destinations_accepted()` semantics.

## 2. Stop one publication

- [x] 2.1 Add `Publication::stop()`: commit stopped, then abort that publication's
  signing, route, and in-flight sends. Keep its retained Event, destinations and
  answers unchanged; prove it remains observable, late answers are ignored and
  no retry starts.
- [x] 2.2 Prove stopping a routed publication prevents later route growth and
  releases only its relay demand.

## 3. Publication-local change wait

- [x] 3.1 Add `Publication::changed() -> bool` with per-clone revision tracking,
  publication isolation, no raw channel, and close-after-final-change behavior.
- [x] 3.2 Prove store failure and shutdown wake waiters, a committed answer is not
  hidden by later owner failure, and sibling publication changes do not wake it.

## 4. Callers and documentation

- [x] 4.1 Migrate examples and tests to await `changed()` and derive unanswered
  relay URLs from destinations without answers. Remove polling and delivery-state
  vocabulary.
- [x] 4.2 Document stop, terminality, retained factual progress, and owner closure.

## 5. Verification

- [x] 5.1 Run publication, facade, example, workspace, Bazel, documentation, and
  strict OpenSpec gates on one unchanged tree and record their fingerprint.
