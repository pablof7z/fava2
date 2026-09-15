## Context

Fava currently expresses operation context through unrelated APIs:

- `Fava::with_account` / `ActingAs` chooses a signer;
- `Fava::to` / `WriteAt` chooses publication destinations;
- `Request::from` and `Request::only_from` choose subscription relays and, in one case, source visibility;
- relay authentication infers identity from the work waiting on a connection; and
- cache participation is implicit in the path that acquired an event.

These choices do not compose into one value, are easy for helpers to bypass, and make equivalent read and write operations look unrelated. The earlier draft replaced them with `fava.scoped(Scope::new()...)`, but kept five independent optional fields and called the operational value `View`. That draft left invalid or surprising combinations, allowed direct relay access to escape the network policy, passed the whole scope into low-level stores, and made `fava.clone()` compile through `Deref`.

This change lands after `event-cache-stores` and `event-ingest-matching`. Those changes provide source-aware queries and coherent watch openings. This change composes those narrow mechanisms; it does not replace them with a scope-aware storage abstraction.

## Goals / Non-Goals

**Goals**

- One public context model for signing, relay acquisition, source visibility, and cache participation.
- Short, readable syntax for common operations and `scoped` for reusable or live policy.
- One cloneable operational handle whose policy cannot be bypassed by its own public operations.
- Explicit lifecycle ownership: `Fava` owns shutdown, `FavaHandle` does not.
- Defined behavior for every policy combination, live revision, cache-off replay, direct relay path, and cross-scope delivery.
- Narrow policy projection at owner boundaries.

**Non-goals**

- Treating source visibility as an authorization or privacy boundary.
- Separate read and write relay sets.
- Adding explicit relays to routed relays; explicit selection replaces routing.
- Redesigning event-store query or source-index APIs.
- Making one relay connection authenticate as several accounts simultaneously.
- Task-local or global ambient scope.

## Decisions

### 1. Scope is partial; resolved policy uses explicit states

`fava-scope` is a leaf crate that depends only on `nostr`. Its public `Scope` is an immutable partial value suitable for nesting:

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    account: Option<PublicKey>,
    cache: Option<CachePolicy>,
    network: Option<NetworkPolicy>,
    visibility: Option<VisibilityPolicy>,
}

pub enum CachePolicy {
    Use,
    Skip,
}

pub enum NetworkPolicy {
    Routed,
    Off,
    Explicit(Arc<BTreeSet<RelayUrl>>),
}

pub enum VisibilityPolicy {
    Any,
    Only(Arc<BTreeSet<RelayUrl>>),
    LocalOnly,
}
```

The exact public constructors may use `impl IntoIterator`, but they produce these states. An inner scope replaces each axis it sets and inherits each axis it leaves unset. Resolving over the root defaults produces:

- cache `Use`;
- network `Routed`;
- visibility `Any`; and
- no required account.

There is no `exclusive(bool)` and no independent `relays(bool)` plus relay-set combination. The old model allowed `exclusive(true)` without relays to silently alter network behavior and made field independence false. Complete enums make invalid combinations unrepresentable while keeping network and visibility independent.

An unset account has two deliberately different fallbacks:

- signing resolves to the current account at operation start;
- relay AUTH keeps `required_account = None`, allowing the authentication policy to choose as it does today.

### 2. FavaHandle is the operational value; Fava is the lifecycle owner

The cloneable scoped value is named `FavaHandle`, not `View`. `View` is too generic in public signatures and does not say what it controls. `FavaHandle` communicates that it is a handle to the Fava application while leaving `Fava` as the unique owning value returned by construction.

```rust
pub struct Fava<P, S, C> {
    handle: FavaHandle<P, S, C>,
    // unique shutdown ownership
}

#[derive(Clone)]
pub struct FavaHandle<P, S, C> {
    owners: SharedOwners<P, S, C>,
    scope: Live<Scope>,
}
```

`Fava`:

- is not `Clone`;
- owns explicit and drop-triggered shutdown;
- forwards ordinary operations explicitly to its default handle; and
- creates handles through `scoped` and the concise modifiers.

`FavaHandle`:

- is cheap to clone;
- has no `Drop` lifecycle behavior and no `shutdown`;
- retains its live scope when cloned; and
- exposes every scope-sensitive operation only through an enforcing path.

`Fava` does not implement `Deref<Target = FavaHandle>`. Explicit forwarding avoids the surprising result in the earlier design where `fava.clone()` compiled and returned a non-owning value. Compile-fail tests protect both lifecycle boundaries: `Fava: !Clone` and no shutdown on `FavaHandle`.

Routers and protocol helpers accept or retain `FavaHandle`. During shutdown, `Fava` stops routing and drops routers before completing owner teardown, so cycles through retained handles do not keep the application alive.

### 3. Common modifiers are syntax over the same scope merge

Both `Fava` and `FavaHandle` expose:

```rust
fava.account(bob)
fava.via([r1, r2])
fava.only(hosts)
fava.no_relays()
fava.no_cache()
fava.local_only()
fava.scoped(scope)
```

Every method returns `FavaHandle`. The first six create one partial `Scope` and delegate to `scoped`; they do not create specialized wrapper types or parallel implementations.

Their exact mappings are:

| Modifier | Scope change |
| --- | --- |
| `account(a)` | account = A |
| `via(rs)` | network = Explicit(RS) |
| `only(rs)` | network = Explicit(RS), visibility = Only(RS) |
| `no_relays()` | network = Off |
| `no_cache()` | cache = Skip |
| `local_only()` | visibility = LocalOnly |

Consequences are compositional:

- `only(hosts).no_relays()` preserves host visibility but performs no acquisition;
- `local_only()` alone may still contact routed relays, even though their events are not visible unless also locally accepted;
- `via([])` is an explicit no-destination acquisition state but is not source-restricted;
- `only([])` is explicit empty acquisition plus local-only visibility.

A macro or closure DSL was rejected. Both would hide ordinary method composition and make live scopes, typing, documentation, and tooling worse without reducing the common case below the fluent API.

### 4. Resolve once, then project narrow owner inputs

The facade resolves a coherent scope snapshot for one-shot work. Long-lived subscription orchestration combines the live partial scopes and resolves every revision. It then projects only the data each owner needs:

| Owner | Narrow input |
| --- | --- |
| Publications | signing account, `NetworkPolicy`, cache admission |
| Subscriptions | live acquisition, visibility, account, and cache policy |
| Routing | route context including optional required account |
| Relay pool | allowed network targets, optional required account, cache/replay compatibility |
| Event watches | live source selection and opening mode |
| Event ingest | cache-admission boolean or equivalent batch intent |
| Event store | existing filters plus `Option<BTreeSet<Source>>` |

The event model maps visibility to store/watch source selection:

- `Any` -> `None`;
- `Only(relays)` -> those `Source::Relay` values plus `Source::Local`;
- `LocalOnly` -> only `Source::Local`.

The store keeps the source-selection contract added by `event-cache-stores`. It does not take `Scope` and does not depend on account, network, or cache policy. This preserves owner cohesion while giving callers one public vocabulary.

Raw unscoped owner accessors are not exposed where they could bypass a handle's policy. In particular, `FavaHandle::relays()` returns scoped relay access, not the plain pool. App-wide administrative state such as account management may remain on `Fava` when it is not an operation performed under scope.

### 5. Network policy governs acquisition; visibility governs admission

`NetworkPolicy::Routed` consults routing. `Explicit(relays)` contacts exactly that set and bypasses routers. `Off` creates no REQ, count, discovery request, relay acquisition, or send on behalf of the operation.

The same restriction is enforced through:

- subscriptions;
- publications;
- routing and discovery;
- counts; and
- direct relay handles obtained from `FavaHandle`.

A direct target outside `Explicit` or any direct target under `Off` fails before connection acquisition with a typed error. This closes the earlier escape hatch where `view.relays().relay(url)` ignored relay-off and relay-set restrictions.

Network acquisition does not create a private event universe. `EventsSnapshot` remains the coherent accepted-event truth for the process. Once one scope accepts a relay delivery, every matching watch whose visibility admits the delivery can observe it. Therefore a `no_relays` subscription can passively receive events acquired by another scope. Likewise, `no_cache` means “this operation does not read or populate storage,” not “hide matching accepted events from me.”

`VisibilityPolicy` filters by provenance, not authorship or trust. `Source::Local` means the event entered through local publication or acceptance; it may be authored by any key. `only` is useful for protocol semantics such as a group host, but it is not a security boundary.

### 6. Cache-off requires an independent complete relay opening

Cache-off has two guarantees:

1. the operation does not read stored events or cache-writer pending batches; and
2. events acquired solely for it are not sent to the cache sink.

The first guarantee requires more than skipping the store query. If a cache-off subscription joins a matching physical REQ that has already emitted events or reached EOSE, it would see only later events. Its result would then depend on subscription timing and on unrelated cache-using work.

Physical wire sharing therefore includes replay/cache compatibility. A cache-off logical request may reuse a wire only if that wire can replay every matching delivery from the beginning for the new consumer. Otherwise it opens a fresh REQ. A practical implementation may include an opening generation or replay capability in the sharing key; the invariant, not the internal key shape, is normative.

Cache admission is decided for each accepted batch from the compatible logical work it answers:

- if the batch answers cache-using work, it may be cached;
- if it answers only cache-off work, it is delivered to watches but not the cache sink;
- once the last cache-using consumer leaves, later cache-off-only batches are not cached.

This is stricter than the earlier “cache if any request joined the wire uses cache” rule because incompatible late joins are no longer allowed to cause an incomplete cache-off opening.

### 7. Long-lived subscriptions and watches follow live scope

`FavaHandle` stores `Live<Scope>`. Nesting handles combines live values and resolves inner-over-outer on each revision. A subscription retains the live resolved policy as an input alongside its live filters.

On a revision it reconciles:

1. source visibility and watch contents;
2. cache opening/provenance;
3. route selection and account context; and
4. relay work, opening required new work before closing obsolete work when possible.

Raw watches created through a handle also retain the live visibility and cache-opening input; they do not snapshot policy permanently. This avoids two long-lived APIs with different scope semantics.

Cache transitions need provenance-aware reopening:

- Use -> Skip removes rows held only because of the prior cache opening and performs a complete cache-off relay replay.
- Skip -> Use queries the store and pending cache batches, adds newly matched rows, and permits future accepted batches to populate the cache.

Publications, counts, signing, and explicit acceptance use one resolved snapshot at start. They do not change meaning mid-operation.

### 8. Account context follows the work

For an unsigned publication, the resolved signing account signs the builder. A signed event is never rewritten. Publication routing receives the same account context.

REQs and counts created with an explicit account carry it as `required_account`. When challenged, the authentication policy must approve that account. Work under another explicit account may move to its account-specific connection, matching the existing second-author send mechanism. Fava does not authenticate one connection as multiple accounts.

When no account is explicit, REQ/count authentication remains policy-selected. This preserves existing behavior and avoids conflating “current account used to sign a new event” with “identity appropriate for a relay challenge.”

### 9. Publication edge cases remain deliberate

- `no_relays().publish(event)` accepts the event locally and has no destinations.
- `via([]).publish(event)` and `only([]).publish(event)` use an explicit empty destination set and return the existing empty-destinations error.
- An input that already carries destinations conflicts with `via` or `only` and retains the existing explicit-destination error.
- `local_only()` affects visibility, not publication destinations.
- Cache-off publication is visible to admitted live watches but is not persisted through event ingest.

The distinction between `no_relays` and an explicit empty relay set preserves an intentional offline-publication operation while continuing to catch likely destination mistakes.

## API Migration

| Before | After |
| --- | --- |
| `fava.with_account(bob).publish(e)` | `fava.account(bob).publish(e)` |
| `fava.to(rs).publish(e)` | `fava.via(rs).publish(e)` |
| `Request::new(filters).from(relays)` | `fava.via(relays).subscribe(filters)` |
| `Request::new(filters).only_from(relays)` | `fava.only(relays).subscribe(filters)` |
| `Publications::publish_as` | scoped publication through `FavaHandle` |
| `Where` / `ActingAs` / `WriteAt` | removed |
| helper accepts `&Fava` for operations | helper accepts `&FavaHandle` |
| `Fava` dereferences to operation view | `Fava` forwards operations explicitly |

There is no compatibility layer: old account, destination, and request relay selectors are removed in the same change so there remains one vocabulary.

## Risks / Trade-offs

- **More relay work for cache-off openings.** A fresh REQ may duplicate a matching cache-using REQ. This cost is necessary for complete, timing-independent results.
- **Passive cross-scope delivery may surprise callers.** Acquisition flags do not partition `EventsSnapshot`. The documentation and tests state this directly; callers wanting source restriction use `only` or `local_only`.
- **`local_only()` without `no_relays()` can perform network work whose events are invisible.** Keeping acquisition and visibility independent makes composition predictable. The common offline form is `local_only().no_relays()`.
- **Explicit forwarding adds facade methods.** It keeps lifecycle ownership legible and prevents `fava.clone()` from changing type through deref.
- **Live cache changes require provenance tracking or reopening.** Without it, stale cache-only rows survive cache-off and violate the visible contract.

## Implementation Order

1. Add `fava-scope` and resolved policy tests.
2. Add narrow relay, watch, cache-admission, and source-selection inputs.
3. Make subscription scope live and enforce replay-compatible wire sharing.
4. Add `FavaHandle` and explicit `Fava` forwarding.
5. Migrate routers, protocol crates, examples, and documentation.
6. Remove old wrappers/selectors and run compile-fail, workspace, parity, and OpenSpec gates.
