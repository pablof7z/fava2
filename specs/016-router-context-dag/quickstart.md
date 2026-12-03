# Validate Strict Bottom-Up Runtime DAG (`RouterContext` & `AuthContext`)

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava-subscriptions:tests //crates/fava-subscriptions:doc //crates/fava-subscriptions:bdd \
  //crates/fava-relay-pools:tests //crates/fava-relay-pools:doc \
  //crates/fava:tests //crates/fava:doc //crates/fava:scoped-sdk //crates/fava:bdd \
  //crates/routers/outbox:tests //crates/routers/outbox:doc

tools/bazelw build //...

cargo test -p fava-subscriptions -p fava-relay-pools -p fava -p fava-router-outbox
```

1. **Unrouted `FavaSubscriptions` & no fixed-relay routing capture**: Verify `FavaSubscriptions::builder(relay_for, settled)` compiles and passes all unit, doctest, and BDD suites; confirm `subscribe_unrouted(input)` never consults routing even when `scope.uses_routers()` is true, and fixed-relay `subscribe(input, &routing)` retains zero `FavaRouting` clones in its refilter task.
2. **Build-time `FavaRelayPools` auth policies & `AuthContext`**: Verify `FavaRelayPools::builder(transport).auth_policies(...).build(input)` propagates the immutable policy chain to pooled relays (and `install_auth_policies` is gone), `AcceptUserRelays` works directly over `&AuthContext` with no `Weak<Inner>`, `authentication.feature` BDD passes (including logged-out interactive sign-in), and `fava::Inner` drops immediately with `AcceptUserRelays::prepare()` installed.
3. **`RouterContext` & unrouted `SubscribeBuilder`**: Verify `PreparedRouter::new(|ctx: &RouterContext| ...)` receives `events()`, `observations()`, `pool()`, read-only `session()`, and `subscribe(...)`; confirm `ctx.subscribe(...)` shares `recent_check_capacity` with `Fava::subscribe` and never invokes routing even without `.only_on_relays(...)` or `.use_relays(false)`.
4. **Acyclic `OutboxRouter` teardown**: Build `Fava` with `OutboxRouter::builder([indexer]).build()` and `AcceptUserRelays::prepare()`, open and drop a routed read populating held entries, drop `fava`, and verify `OutboxRouter::Shared` (and `fava::Inner`) drops synchronously and `Arc::downgrade(&cache)` drops once aborted held tasks finish. Verify keeping an `OutboxRouter` handle alive after `drop(fava)` still lets `fava::Inner` drop immediately without panicking on `open`/`add`, and dropping that handle releases all remaining tasks and lower layers.
5. **Spec & workspace parity**: Verify `tools/bazelw build //...` succeeds across all crates and `examples/fava-repl`, and `docs/specs/{fava,routing,subscriptions,relays,authentication}.md` mark the Option B assumptions built.
