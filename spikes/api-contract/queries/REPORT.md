# Query API contract spike report

## Result

The isolated workspace compiles the proposed query call sites with public
`nostr` 0.45.3 `Event`, `Kind`, `PublicKey`, and `RelayUrl` types. It depends
on no production Fava crate and implements no Fava runtime.

## Exact syntax checked

```rust
let feed = fava.subscribe(
    fava.scoped(Scope {
    relays: Some(vec![relay]),
    reuse_checks: Some(Duration::from_secs(60 * 60)),
    from_stores: true,
    use_relays: true,
    only_those_relays: true,
        ..Scope::default()
    }).query().kinds([1]).authors([
        nip02::followed_by(
            fava.sessions().current().public_key().live(),
        ),
        nip02::followed_by(other_public_key),
    ]),
)?;
```

The test also calls `fava.query().kinds([1])`, so the literal infers `u16`
without a cast. Both forms of `nip02::followed_by` return `Query<PublicKey>`;
they therefore fit in the same array that `authors` records as a
`DeduplicatedAuthorUnion`.

## Scope rule proved

Scope belongs to `Query<T>` only. Neither `PublicKey` nor
`Live<Option<PublicKey>>` carries query configuration, and `authors` leaves
its nested `Query<PublicKey>` branches untouched.

The tests create four branches inside an explicit-relay outer feed:

- live identity with default query scope;
- fixed identity with default query scope;
- live identity with an explicit local-only scope;
- fixed identity with the same explicit local-only scope.

They assert that the two defaults remain `Scope::default()` and that both
local branches remain their own `Some(vec![])` plus `use_relays: false` scope.
The outer feed retains its own scope. This is a proposal, not agreement on
final naming or defaults.

`Fava::scoped` still creates views over one private `Arc<Core>` and the test
proves two views share it. Queries deliberately carry no Fava identity, and
`subscribe` makes no cross-Fava rejection or panic policy.

## Relay representation proposal

```rust
pub struct Scope {
    pub relays: Option<Vec<RelayUrl>>,
    pub reuse_checks: Option<Duration>,
    pub from_stores: bool,
    pub use_relays: bool,
    pub only_those_relays: bool,
}
```

`None` means automatic routing; `Some(vec![])` means explicit empty selection.
The latter fails only when `use_relays: true` and remains valid with
`use_relays: false` for local-only input. This replaces the previous spike-only
`RelaySelection` enum without changing the explicit `Scope { ... }`
configuration style.

## Approximations and integration signatures

- `subscribe` only rejects explicit-empty relay-enabled reads and stores the
  description. It neither retains nor executes query work.
- `Live<T>` has no value, change stream, selected-session state, or scope.
- `nip02::followed_by` records typed fixed/live identity input but does not
  query accepted kind-3 events, parse `p` tags, or materialize keys. The
  `DeduplicatedAuthorUnion` represents the required result-set semantics; a
  production materializer must deduplicate derived public keys.
- The relevant production shape remains `Query<Event> ->
  Subscriptions::subscribe -> retained supporting Query<PublicKey> for
  accepted kind-3 winners -> deduplicated PublicKey author predicate`. Relay
  acquisition, source reports, retention, and NIP-02 interpretation remain in
  their existing owners.

## Commands run

```text
cd spikes/api-contract/queries
mkdir -p .tmp
TMPDIR="$PWD/.tmp" cargo fmt --check
TMPDIR="$PWD/.tmp" cargo test --locked
TMPDIR="$PWD/.tmp" cargo check --locked --all-targets
```

`TMPDIR` is only needed in environments that restrict the system temporary
directory; ordinary local use can run the Cargo commands directly.
