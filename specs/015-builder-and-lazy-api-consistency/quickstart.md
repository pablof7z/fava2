# Quickstart & Validation Guide: Builder & Lazy API Consistency

**Feature**: `015-builder-and-lazy-api-consistency`
**Contracts**: [Object & router builders](contracts/object-builders.md), [Lazy reads & sessions](contracts/lazy-reads-and-sessions.md), [Data model](data-model.md)

## Validation Commands

```bash
# Rust workspace tests (unit, integration, Cucumber BDD suites)
cargo test --workspace

# Bazel full test & build verification (incl. REPL & Swift visibility gate)
tools/bazelw test //...
tools/bazelw test //crates/fava-cli:swift_visibility
tools/bazelw build //...

# Confirm removed APIs have zero remaining references in code
rg -n 'Fava::new\(|with_encryption_store|with_recent_check_capacity|Relay::with_req_debounce|OutboxRouter::build\(|with_signer\(' crates examples fixtures
```

## End-to-End Validation Scenarios

### Scenario 1: `Fava::builder` Router & Clone Consistency (US1)
- Build `Fava` with `.routers([router_that_clones_fava])`, `.encryption_store(store)`, and `.recent_check_capacity(cap)` via `.build()?`.
- Verify the cloned `Fava` inside the router observes the exact same `encryption_store` and `recent_check_capacity` as the returned `Fava` (no clone divergence, no lock).
- Verify minimal `Fava::builder(store, cache, pool).build()?` works with zero optional calls and resumes restored publications automatically.
- Verify UniFFI `FavaBuilder` copy semantics: branching two `FavaBuilder` instances from one base builder does not mutate the original.

### Scenario 2: Core & Router Builders (US2)
- `FavaSubscriptions::builder(routing, relay_for, settled).recent_check_capacity(cap).build()` enforces `cap` from the first check.
- `Relay::builder(url, transport, input).req_debounce(d).build()` batches `REQ`s with `d`.
- `OutboxRouter::builder(indexers).author_max_write_relays(Some(2)).build()` caps write relays for restored publications immediately at `FavaBuilder::build()` (and works through UniFFI `OutboxRouterBuilder`).
- `FallbackRouter::build([r1, r2])` routes restored publications to `r1`/`r2` on startup without post-`Fava` `.add()` calls.

### Scenario 3: Lazy Single-Entity Reads via `LatestQuery<T>` (US3)
- Construct `fava.profile(key)`, `fava.blossom_servers(author)`, and `group.metadata(&fava)` without calling `.start()` -> verify zero relay connections or subscriptions open.
- Chain `.only_on_relays([r]).skip_cache().start()`:
  - Verify requests go only to `r` and bypass cache.
  - Verify newer `(created_at, id)` replaces older value, and deletion of the winning id resets/recomputes state.
  - Drop the `LatestSubscription` handle while keeping `.live()` -> verify subscription stays alive until the last `Live` clone drops.
  - Call `.close()` / `.stop()` -> verify immediate release even while `Live` clones remain.
- Verify `profile_for_edit` and `resolve_author_servers` complete cleanly via `.close_on_eose().start()`.
- Verify Swift `@Live` tests (`fixtures/swift-fava`, `examples/fava-showcase`, `examples/fava-groups`) compile and pass unchanged.

### Scenario 4: `fava-blossom` `.with_session(...)` & `SortedQuery` Chaining (US4)
- Pass `Arc<LocalSigner>` and `Session::Signer(signer)` into `blossom_upload`/`download`/`list`/`delete` `.with_session(...)` -> succeeds; pass `Session::ReadOnly(pubkey)` -> returns `BlossomError::Auth(SignError::NoSigner)` when signing is needed.
- Chain `.only_on_relays([r]).with_session(s).skip_cache()` directly on a `SortedQuery<V>` -> verify settings apply on `.start()`.
