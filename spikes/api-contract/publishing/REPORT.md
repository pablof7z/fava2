# Publishing API contract spike report

## Outcome

This isolated workspace proposes app-wide completion configuration, scoped publishing, fixed authorship, and observable pending/accepted queue items. It does not depend on or modify production Fava crates.

## Proposed integration signatures

```rust
let observed = Arc::new(Mutex::new(Vec::new()));
let callback_observed = Arc::clone(&observed);
let fava = Fava::new()
    .publish_settings(PublishSettings {
        done_when: move |state| {
            callback_observed.lock().unwrap().push(state.accepted_by().clone());
            state.routing().is_finished() && state.accepted_by().len() >= 3
        },
    })
    .build();

let item = fava
    .with_session(Session::Available(keys))
    .scoped(Scope {
        relays: Some(vec![relay1, relay2]),
        ..Default::default()
    })
    .publish(EventBuilder::new(Kind::TextNote, "hello"))
    .await?;

let queue = fava.publish_queue().snapshot();
let live_placeholder = fava.publish_queue().live();
```

`PublishSettings<D: Fn(&PublicationState) -> bool>` places the callable bound on the struct itself. That gives a direct inline `done_when: move |state| ...` field the parameter context it needs, while preserving the closure's concrete capturing type and avoiding a setter factory. `Fava::rebuild(self, PublishSettings { ... })` requires configuration again; a closure is neither queue-item data nor serialized recovery state.

`Fava::publish(builder)` and scoped `Publisher::publish(builder)` both return `PublishFuture`. Its output is `Result<PublicationItem, PublishError>`, so callers use `.publish(builder).await?` rather than receiving an infallible item after a fallible construction call. An unscoped future snapshots the selected session before it is returned, not when first polled.

## Commands and actual compiler findings

Run from the repository root:

```sh
mkdir -p spikes/api-contract/publishing/.tmp
TMPDIR="$PWD/spikes/api-contract/publishing/.tmp" \
  cargo fmt --manifest-path spikes/api-contract/publishing/Cargo.toml --check
TMPDIR="$PWD/spikes/api-contract/publishing/.tmp" \
  cargo test --manifest-path spikes/api-contract/publishing/Cargo.toml
```

Executed on 2026-09-07: formatting passed; `cargo test` compiled `nostr v0.45.3` and passed 10 unit tests plus 0 doc tests, with no warnings. The supplied independent reproducer at `/tmp/fava-closure-inference.8Seekz/check.rs` also compiled with `rustc --edition 2024 --emit=metadata`.

There are two distinct inference results:

```rust
PublishSettings {
    done_when: move |state| state.routing().is_finished(),
}
```

This direct inline field compiled in the spike after the callable bound moved to `PublishSettings` itself; the test uses a capture and reads both routing and accepted-relay state without an annotation.

```rust
let capturing_function = move |state| state.routing().is_finished();
PublishSettings { done_when: capturing_function }
```

This separately bound form still emitted `E0282: type annotations needed` in the bounded check. Its binding has no expected closure-parameter type at the declaration site. The spike therefore uses `move |state: &PublicationState| ...` only for that standalone test; it does not impose that annotation on the agreed inline configuration call site.

## Checked cases

- Automatic routing cannot complete while its current routing work is pending, even after two relay acceptances.
- Default completion is two distinct accepted relays, except acceptance by the sole explicitly selected relay; zero successes never completes.
- A custom policy requires relay1, relay2, and another distinct accepted relay.
- An inline capturing `PublishSettings { done_when: move |state| ... }` field infers `PublicationState` and is supplied again on rebuild rather than restored from queue data. A standalone pre-bound closure remains separately annotated because rustc rejects its untyped parameter.
- Read-only publishing resolves to `UnsupportedSigning` before queue acceptance. A supported but unavailable signer resolves to `PublicationItem::Pending` and is visible in a queue snapshot.
- `Scope { relays: Some(vec![]), ..Default::default() }` resolves to `EmptyRelaySelection` on await and leaves the queue unchanged.
- Scoped publishing compiles in the agreed `Scope { relays: Some(vec![...]), ..Default::default() }` form and resolves through `.publish(builder).await?`.
- An unscoped future created under Alice is first polled only after the selected session changes to Bob; its signed event and queue item remain Alice-authored.
- Queue reads use `snapshot()` and a type-only `live()` placeholder. The placeholder has no stream, callbacks, notifications, retention, or runtime behavior.

## Intentional limitations and open integration decisions

- No relay connection, send, acknowledgement parsing, routing query, EOSE implementation, async executor, storage, recovery, notification, or removal operation exists. `accepted_by` and routing states are pure inputs for signature checks.
- `AutomaticFinished` is supplied state only. Its cutoff, revision/source association, relay-removal handling, and exact finished-routing definition remain integration decisions.
- Queue cutoff/removal/retry races, interruption while committing/signing/sending, and reconciliation of indeterminate persistence are deliberately unimplemented.
- All Fava, publishing, scope, session, queue, state, and error names/fields are proposals. The `nostr` 0.45.3 types are real APIs.
