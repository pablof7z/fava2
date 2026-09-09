# Assembly API type spike report

## Scope and result

This is an isolated Cargo workspace for compile/type proof only. It contains no
networking, relay authentication, Nostr event signing, queue persistence, store
I/O, or runtime lifecycle. The names and representations in `src/lib.rs` are
spike approximations, not an agreed Fava contract.

Verified by the tests:

- `Fava::new().routers([...]).stores(Stores { event_cache, publish_queue }).auth_policies([...]).build()` accepts a heterogeneous built-in router array.
- `Stores<E, P>` retains app-selected concrete backend types. It does not impose a universal backend trait object or select all backends for an app.
- `routers::custom` moves a custom router implementation into the built `Fava`; the ownership test releases the app-side probe reference and proves the built value retains the implementation's captured state until dropped.
- synchronous callback, asynchronous callback, and custom native-RPITIT policy implementations compose in one declared-order array. An async `Allow` prevents the later `Deny` from running.
- `Login::Private(nostr::Keys)`, `Login::ReadOnly(ReadOnly(nostr::PublicKey))`, and `with_session(&session)` compile. The bound action session remains Alice after the selected session changes to an observer.
- A custom `AuthPolicy` implementation returns an ordinary `async` block, with no explicit `Pin<Box<...>>`; its native future and `Fava::authenticate(...)` are both compile-checked as `Send`. `SessionActions::sign` accepts the real public `nostr::EventBuilder` type, but intentionally performs no signing.

## Commands run

```sh
TMPDIR="$PWD/spikes/api-contract/assembly/target" CARGO_TARGET_DIR="$PWD/spikes/api-contract/assembly/target" cargo test --manifest-path spikes/api-contract/assembly/Cargo.toml
TMPDIR="$PWD/spikes/api-contract/assembly/target" CARGO_TARGET_DIR="$PWD/spikes/api-contract/assembly/target" cargo clippy --manifest-path spikes/api-contract/assembly/Cargo.toml --all-targets -- -D warnings
```

## Real Rust ergonomics finding

An ordinary array of heterogeneous routers/policies requires a common element
representation. This spike uses `Arc<dyn Router>` and an opaque `AuthPolicyHandle` containing
`Arc<dyn ErasedAuthPolicy>` at the collection boundary, returned by built-in
constructors and `custom(...)`. `ErasedAuthPolicy` is private; the public
`AuthPolicy` remains native RPITIT.
Application call sites do not repeatedly box values.

The public `AuthPolicy` trait instead uses native RPITIT:
`fn decide(...) -> impl Future<Output = AuthDecision> + Send`. A custom
implementation returns an ordinary `async` block, and neither custom policy
authors nor app call sites name `Pin` or `Box`. The heterogeneous collection is
adapted privately when `auth::custom(...)` (or a callback adapter) creates its
opaque `AuthPolicyHandle`.

The private object-safe trait boxes the returned future with the lifetime of
`&self`, not `'static`: a native policy future is permitted to borrow the
policy. This is a successful representation adaptation, not a public
boxed-future contract. The remaining compiler limitation is unchanged: native
RPITIT traits are not dyn-compatible, so the private erasure is required for a
heterogeneous array. The public `+ Send` bound is necessary because bare
`async fn` in a public trait cannot express that guarantee.

## Unresolved integration choices and limitations

- `Router`, `EventCache`, `PublishQueue`, `Login`, and `BuildError` are minimal
  spike-local traits/types; their methods and error semantics are unagreed.
- Router factory arguments are deliberately opaque and have no route behavior.
  No built-in policy, relay selection, signing, persistence, or fallback
  behavior is implied.
- The `build() -> Result` shape preserves the illustrative convergence example;
  it always returns `Ok` here and does not establish build validation or runtime
  requirements.
- `ReadOnly::new`, session selection, and `sign` demonstrate identity binding
  only. They do not define secret handling, capability inventory, unavailable
  signer behavior, queue acceptance, or relay authentication.
- `nostr` is pinned to `0.45.3`; only public `Keys`, `PublicKey`, and
  `EventBuilder` are used for type compatibility.
