# Combined API contract spike report

## Outcome

`combined/` is an independent Cargo workspace containing one app-facing,
non-generic `Fava`. It reconciles the sibling assembly, query, and publishing
prototypes without copying their three separate owners. `Stores<E, P>` and a
capturing `PublishSettings` literal are accepted while building, then their
concrete types are privately erased; an ordinary app helper can take `&Fava`.

## Commands and actual results

Run from the repository root:

```sh
TMPDIR="$PWD/spikes/api-contract/combined/target" \
  CARGO_TARGET_DIR="$PWD/spikes/api-contract/combined/target" \
  cargo fmt --manifest-path spikes/api-contract/combined/Cargo.toml --check
TMPDIR="$PWD/spikes/api-contract/combined/target" \
  CARGO_TARGET_DIR="$PWD/spikes/api-contract/combined/target" \
  cargo test --manifest-path spikes/api-contract/combined/Cargo.toml
TMPDIR="$PWD/spikes/api-contract/combined/target" \
  CARGO_TARGET_DIR="$PWD/spikes/api-contract/combined/target" \
  cargo check --manifest-path spikes/api-contract/combined/Cargo.toml --all-targets
TMPDIR="$PWD/spikes/api-contract/combined/target" \
  CARGO_TARGET_DIR="$PWD/spikes/api-contract/combined/target" \
  cargo clippy --manifest-path spikes/api-contract/combined/Cargo.toml --all-targets -- -D warnings
```

Run on 2026-09-07 with Rust 1.90.0: formatting passed; `cargo test` compiled
`nostr v0.45.3` and passed 9 unit tests plus 1 compile-fail doc test; Clippy passed with
`-D warnings`; `cargo check --all-targets` passed.

## Reconciled shapes checked

- One `Fava` assembles heterogeneous router handles, grouped app-owned store
  values, ordered auth policies, and `PublishSettings { done_when: capture }`.
  The stored values are deliberately opaque and supply **no** marker trait or
  claimed storage operation.
- `Scope` is flat and uses `relays: Option<Vec<RelayUrl>>`; omission and an
  explicit empty selection remain distinguishable. The exact scoped call is
  `fava.scoped(Scope { ... })`.
- `Sessions` is one registry. `with_session(...).scoped(...).publish(...).await?`
  shares the same `Fava`; publishing captures the author when its future is
  created, before its first poll. Earlier local logins remain switchable through
  `fava.sessions().switch(&session)?`.
- A publish future made by a temporary session/scoped view is `Send + 'static`;
  an app/TUI action task can retain it after that view is gone. Changing the
  selected session before polling still leaves the captured author unchanged.
  This is a nonblocking-dispatcher ownership check only, not a runtime feature.
- Publishing resolves to a retained `Publication` handle with
  `snapshot()`/same-value-type `live()`, not a materialized publication item.
  Queue snapshots contain those handles. Query snapshots expose
  `QueryItem::Accepted(T)` or `QueryItem::Pending(Publication)`, allowing an
  app to render an unsigned draft without fabricating an `Event`.
- Real `nostr` `Keys`, `PublicKey`, `RelayUrl`, `EventBuilder`, and signed
  `Event` cross the prototype API boundary. The one `publish` method accepts
  either `EventBuilder` (which captures a session) or signed `Event` (which
  preserves its author/id/signature without login). `kinds([1])` needs no
  annotation.
- Direct `PublicKey` values and selected-session-live inputs both form
  `Query<PublicKey>` branches through the same `.authors(...)` method. A direct
  key is recorded as a direct author predicate, not as `nip02::followed_by`.
  Their scopes stay independent from the outer event query. A typed empty
  `[PublicKey; 0]` also works; bare `authors([])` has no item type from which
  Rust can infer the conversion. The compile-fail doc test verifies this
  call-site inference limit rather than adding a second method or mandatory
  wrapper.
- Native custom `AuthPolicy` implementations return ordinary async blocks;
  private object-safe erasure supports the heterogeneous array.
- A fresh `Fava::new()` builder receives a new capturing completion callback
  and evaluates representative state from a `FakeRecoveredPublishQueue`
  fixture. This verifies callback re-supply at fresh construction only; the
  fixture is not disk recovery and `Fava` exposes no `rebuild` API.
- [examples/app.rs](examples/app.rs) compiles the builder literal, scoped
  reactive-follow union, and scoped `.publish(...).await?` together. Its stores
  are explicitly fake and its empty `main` claims no network/runtime behavior.
  It also renders the accepted-event/pending-publication query item shape.

## Smallest additional syntax changes

The independent contracts could not coexist unchanged:

- Assembly returned `Fava<Stores<E, P>>`, conflicting with the parent-candidate
  requirement that helpers accept `&Fava`; completed `Fava` is non-generic.
- Assembly exposed `sessions.current() -> Option<Session>`, whereas the query
  spike needs `sessions.current().public_key().live()`. One method cannot have
  both Rust return types, so the combined registry preserves the fluent query
  input and keeps its concrete selected-session read private to this prototype.
- Publishing's `Scope` had only relays, while queries required the remaining
  flat read fields; this crate uses the query shape unchanged, with publishing
  only consulting `relays`.
- Binding `PublishSettings<D>` itself as `D: Fn(&PublicationState) -> bool`
  gives an inline `PublishSettings { done_when: move |state| ... }` literal
  its parameter context; the combined construction test proves that form.
  A separately bound closure can still need an explicit parameter annotation
  before it is placed in that typed literal.

## Simulated behavior and real limitations

The deterministic tests simulate signing with local `Keys`, a one-poll future,
publication/query/queue handle shapes, completion inputs, session selection, a
fake recovered-state fixture, and an empty subscription snapshot. They do
**not** demonstrate an async runtime, notifications/reactive updates,
networking, relay authentication, routing/EOSE, storage I/O or recovery,
accepted-event persistence, queue durability, incoming events, delivery, or
sources reports. `live()` is only a same-value-type snapshot placeholder, not a
stream or wakeup guarantee. Router/store/auth names and default behaviors added
by the spikes remain candidate API findings; only the agreed restrictions and
exclusions have been carried forward.

Excluded: per-item callback restoration, automatic age-expiry acquisition,
conflict handling, pagination, and NIP-29 previous-reference machinery.
