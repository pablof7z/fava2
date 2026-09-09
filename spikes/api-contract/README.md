# Rust API-only spikes

four isolated prototypes compile with Rust 1.90.0 and real `nostr` 0.45.3 public types. these are not production implementations or performance benchmarks.

start with [the combined example](combined/examples/app.rs) and [its report](combined/REPORT.md). it reconciles the three independent experiments into one candidate app-facing shape; incompatible sibling signatures are not parallel API choices.

## verified results

| spike | passing tests | purpose |
| --- | ---: | --- |
| [queries](queries/REPORT.md) | 4 | scoped query descriptions and fixed/live follows inputs |
| [publishing](publishing/REPORT.md) | 10 | completion callback literals, draft/signer distinctions, author capture |
| [assembly](assembly/REPORT.md) | 5 | grouped initialization and native async custom policies |
| [combined](combined/REPORT.md) | 9 + 1 compile-fail doc test | one Fava, combined inputs/results, session switching and signed submission |

28 ordinary tests and one expected compile-failure test passed independent verification. format checks and all-target compilation passed for all four crates; combined Clippy passed with warnings denied. [verification.log](verification.log) records the final commands' output. the example is compiled, not executed as a Nostr application.

## useful findings

- `fava.scoped(Scope { ... })` supports the intended configuration-argument style. `Option<Vec<RelayUrl>>` distinguishes automatic selection (`None`) from explicitly empty selection (`Some(vec![])`) without another relay-selection enum.
- a bound on the `PublishSettings` struct supplies enough type information for an inline capturing `done_when: move |state| ...` closure. a separately bound closure can still need a parameter annotation.
- heterogeneous auth-policy collections can keep object-safe erasure private while custom implementations return native `Send` futures. app code need not write boxed-future types.
- one non-generic app-facing `Fava` can accept backend/callback types at construction and erase their representations privately. the stored backend values are opaque fixtures here, not a proof of actual store interfaces or I/O.
- publication futures capture the draft's author before their first poll and can be `Send + 'static` after a temporary scoped/session view is gone.
- direct author keys and follows queries must be different meanings in the same input language. the combined descriptor checks preserve that distinction and independent nested scopes.
- bare `authors([])` cannot choose between key and query input types. a typed empty author collection works; the compile-fail test records the inference limit rather than introducing another query method.
- publishing returns a retained handle. query result types admit accepted values or unsigned pending publications; a signed-event-only vector could not express the agreed feed behavior.
- the session registry retains earlier logins and supports switching back. native signed events can be submitted through the same method without a selected session or resigning.

## what was not proved

there is no real reactive executor, notification delivery, relay transport/authentication, router/EOSE execution, durable queue, store I/O/recovery, incoming-event matching, source-report implementation, or performance result. `live()` remains a typed placeholder. the fresh-build callback test uses caller-supplied fixture state; it does not recover or process a durable queue. many protocol helpers, complete snapshot fields, store contracts, and signer-operation signatures remain outside the checked subset.

new field/type names, default details, and representation choices remain candidate findings unless explicitly agreed in [the convergence record](../../API-EXPLORATION-CONVERGED.md). passing these tests establishes neither production behavior nor final approval of every declaration in a prototype.

## scope and exclusions

production crates, root Cargo files, and OpenSpec were not changed for these spikes. each crate has its own workspace. there are no compatibility aliases or commits.

the agreed app-wide completion function is supplied on each Fava build; routed completion waits for a finished current router result. the stated default retains the sole-explicit-relay exception. check reuse evaluates on attachment/input changes, not age expiry. read-only drafts fail before queueing; supported but unavailable signers may leave work queued.

list-edit conflict handling, pagination, and NIP-29 `previous` handling remain excluded. the separate [performance plan](../api-performance/PLAN.md) tests real costs rather than treating these placeholders as an efficient implementation.

## reproduce

from the repository root, for each of `queries`, `publishing`, `assembly`, and `combined`:

```sh
cargo fmt --manifest-path spikes/api-contract/combined/Cargo.toml --check
cargo test --locked --offline --manifest-path spikes/api-contract/combined/Cargo.toml
cargo check --locked --offline --all-targets --manifest-path spikes/api-contract/combined/Cargo.toml
```

replace `combined` with the other directory names to repeat their checks. offline mode assumes their pinned dependencies are already cached; omit it for the initial dependency fetch. source compilation needs no Nostr credentials or live relays.
