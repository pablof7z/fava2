# fava-scope

Partial and resolved operation context shared by Fava's public facade and its orchestration
owners (routing, subscriptions, publications). A `Scope` is what a caller supplies: which account
to act as, whether to touch relays at all, which relays to add explicitly, which relays are the
*entire* work set, and whether to read stored history. A `ResolvedScope` is what an operation
actually runs with, after a partial `Scope` has been applied over defaults. The crate is a leaf:
it depends only on `nostr` (for `PublicKey`/`RelayUrl`) and `serde` (for the
`Serialize`/`Deserialize` derives on `Scope`, `Sources`, `Update` and `ResolvedScope`), holds no
runtime, store or connection, and performs no I/O — every example below is pure data.

## State

```text
pub struct Scope {
    pub account: Update<Option<PublicKey>>,
    pub sources: Sources,
}

pub struct Sources {
    pub relays: Option<bool>,
    pub on_relays: Option<BTreeSet<RelayUrl>>,
    pub exclusive_relays: Update<Option<BTreeSet<RelayUrl>>>,
    pub cache: Option<bool>,
}

pub enum Update<T> {
    Inherit, // default
    Set(T),
}
```

- `account`: which account signs and publishes for this operation, and the required-account
  identity of the relay connections its reads use — a connection opened under one account is kept
  separate from one opened under another. This is not a claim that a relay's AUTH challenge is
  already exchanged or answered anywhere in this codebase today; no AUTH exchange is implemented.
  `Update::Inherit` (the default) means "keep whatever the outer scope or current defaults already
  say"; `Update::Set(None)` explicitly clears an existing override back to no account (the
  operation then uses the current account for signing and publication); `Update::Set(Some(key))`
  names one.
- `sources.relays`: `Some(true)` enables relay work for the operation; `Some(false)` disables all
  of it (no REQ, no delivery, no router participation); `None` inherits whatever the outer scope
  or current defaults already have for it — including an inherited `false`. `None` does not force
  relay work back on by itself.
- `sources.on_relays`: relay URLs added to the operation's work *in addition to* whatever routers
  discover, used only when no exclusive set is supplied.
- `sources.exclusive_relays`: when `Update::Set(Some(set))`, `set` becomes the operation's
  *entire* relay work (no router participation at all, even if the set is empty); reads still
  admit matching records whose relay is in the union of this set and `on_relays`.
  `Update::Set(None)` clears a previously-set exclusive set back to router-discovered work.
- `sources.cache`: whether the physical event-store cache's stored history participates in a
  read. It gates only that one input: records an attached `Source` contributes, and a retained
  (not-yet-delivered) publication's event, reach a read the same way whatever `cache` says — and
  `cache` never gates writes to the physical cache either.

Every field is `Option`/`Update`-wrapped because a `Scope` is partial: an absent field means
"inherit", not "off" or "empty". `Scope`, `Sources` and `Update<T>` are `Clone`, `Debug`,
`PartialEq`, `Eq`, `Serialize` and `Deserialize`; `Update<T>` and `Scope`'s `Default` both resolve
to all-`Inherit`/all-`None`.

`ResolvedScope` is the fully-resolved counterpart: no partial fields, read through `account()`,
`relays()`, `on_relays()`, `exclusive_relays()` and `cache()`. Its `Default` is fava2's root
operation defaults: no account override (use the current account), `relays: true`, an empty
`on_relays`, no `exclusive_relays`, `cache: true`.

## Composing scopes

- `Scope::merge(&self, inner: &Scope) -> Scope` composes `inner` over `self` (the outer scope):
  every field `inner` actually sets replaces the outer one; every field `inner` leaves as
  `Inherit`/`None` keeps the outer scope's value. Neither relay set is rewritten as a side effect
  of the other changing.
- `ResolvedScope::from(scope)` starts at `ResolvedScope::default()` and applies `scope` once.
- `ResolvedScope::apply(&mut self, scope: &Scope)` applies a `Scope`'s supplied fields over an
  already-resolved value, in place, with the same "only touch what's supplied" rule. Applying
  `inner` directly to a resolved outer scope gives the same result as resolving
  `outer.merge(inner)` first (shown below) — both are exposed because an operation sometimes has
  a `Scope` to compose and other times already has a `ResolvedScope` to update.
- Applying a `Scope` is infallible: there is no rejected combination and no normalization history
  to preserve across repeated `apply` calls.

Three values are derived from a `ResolvedScope`, not stored on it directly:

- `work_relays() -> &BTreeSet<RelayUrl>` — the exclusive set if one is supplied, otherwise
  `on_relays`. It reports this set regardless of whether `relays()` is on or off — a caller must
  check `relays()` itself before treating it as actual network work (see Using it for why this
  distinction matters).
- `uses_routers() -> bool` — `true` only when relay work is enabled and no exclusive set is
  supplied; an exclusive set (even an empty one) always suppresses routers.
- `admitted_relays() -> Option<BTreeSet<RelayUrl>>` — `None` means "no restriction, admit
  anything"; `Some(set)` (the union of `exclusive_relays` and `on_relays`, only present once an
  exclusive set is supplied) is the read-admission restriction. This is deliberately broader than
  `work_relays()`: a read can still admit a record attributed to an `on_relays` URL even though
  the operation only opened a REQ against the exclusive set.

## API

```text
pub enum Update<T> { Inherit, Set(T) }
impl<T> Update<T> {
    fn set(value: T) -> Self
    fn setting(&self) -> Option<&T>
}

pub struct Sources {
    pub relays: Option<bool>,
    pub on_relays: Option<BTreeSet<RelayUrl>>,
    pub exclusive_relays: Update<Option<BTreeSet<RelayUrl>>>,
    pub cache: Option<bool>,
}

pub struct Scope {
    pub account: Update<Option<PublicKey>>,
    pub sources: Sources,
}
impl Scope {
    fn merge(&self, inner: &Self) -> Self
}

pub struct ResolvedScope { .. } // Default, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize
impl From<Scope> for ResolvedScope
impl ResolvedScope {
    fn apply(&mut self, scope: &Scope)
    fn account(&self) -> Option<PublicKey>
    fn relays(&self) -> bool
    fn on_relays(&self) -> &BTreeSet<RelayUrl>
    fn exclusive_relays(&self) -> Option<&BTreeSet<RelayUrl>>
    fn cache(&self) -> bool
    fn work_relays(&self) -> &BTreeSet<RelayUrl>
    fn uses_routers(&self) -> bool
    fn admitted_relays(&self) -> Option<BTreeSet<RelayUrl>>
}
```

`fava-scope` re-exports nothing of `nostr`; a caller names `PublicKey` and `RelayUrl` from its own
`nostr` dependency. `fava-scope` only defines and resolves this context; applying a
`ResolvedScope` to an actual read, publish or subscription is the consuming crate's job. In the
`fava` crate, `Fava::scoped(scope)` and `Fava::default()` both return a `Scoped` built from
exactly the `ResolvedScope` this crate computes: `Scoped::query`/`count` read its `cache()` and
`admitted_relays()` directly, and `Scoped::subscribe` passes the whole `ResolvedScope` through.

## Using it

### Root defaults

An operation with no `Scope` supplied at all runs with the current account, asks relays, reads the
cache, and has no explicit or exclusive relay set — so routers alone decide where it goes.

```rust
use fava_scope::{ResolvedScope, Scope};

let resolved = ResolvedScope::from(Scope::default());

assert_eq!(resolved.account(), None); // uses the current account
assert!(resolved.relays());
assert!(resolved.cache());
assert!(resolved.on_relays().is_empty());
assert_eq!(resolved.exclusive_relays(), None);
assert!(resolved.work_relays().is_empty()); // nothing explicit; routers supply it
assert!(resolved.uses_routers());
assert_eq!(resolved.admitted_relays(), None); // unrestricted
```

### on_relays is additive and never restricts what a read admits

```rust
use std::collections::BTreeSet;
use fava_scope::{ResolvedScope, Scope, Sources};
use nostr::prelude::RelayUrl;

let relay1 = RelayUrl::parse("wss://relay1.example").unwrap();
let resolved = ResolvedScope::from(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay1.clone()])),
        ..Default::default()
    },
    ..Default::default()
});

assert_eq!(resolved.work_relays(), &BTreeSet::from([relay1])); // explicit relay plus routers
assert!(resolved.uses_routers()); // on_relays alone never suppresses routers
assert_eq!(resolved.admitted_relays(), None); // still unrestricted: no exclusive set
```

### exclusive_relays is the whole work set and restricts admission to the union

```rust
use std::collections::BTreeSet;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use nostr::prelude::RelayUrl;

let a = RelayUrl::parse("wss://a.example").unwrap();
let b = RelayUrl::parse("wss://b.example").unwrap();
let c = RelayUrl::parse("wss://c.example").unwrap();
let resolved = ResolvedScope::from(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([a.clone(), b.clone()])),
        exclusive_relays: Update::set(Some(BTreeSet::from([b.clone(), c.clone()]))),
        ..Default::default()
    },
    ..Default::default()
});

assert_eq!(resolved.work_relays(), &BTreeSet::from([b.clone(), c.clone()])); // only the exclusive set
assert!(!resolved.uses_routers()); // exclusivity suppresses router discovery
assert_eq!(
    resolved.admitted_relays(),
    Some(BTreeSet::from([a, b, c])), // union: a read also admits on_relays attribution
);
```

### An empty exclusive set stops all relay work but keeps on_relays admission

An empty `exclusive_relays` set is still the operation's *entire* work set, so it's an entire set
of nothing: no REQ, no router discovery — same as if `on_relays` named relays that happened not
to exist. This is not the way to turn off relay work in general: a caller that wants no network
demand at all uses `sources.relays = Some(false)` (next example), independent of either relay
set. What an empty exclusive set changes on top of that is read admission: `on_relays` still
names what a read may accept.

```rust
use std::collections::BTreeSet;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use nostr::prelude::RelayUrl;

let a = RelayUrl::parse("wss://a.example").unwrap();
let resolved = ResolvedScope::from(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([a.clone()])),
        exclusive_relays: Update::set(Some(BTreeSet::new())),
        ..Default::default()
    },
    ..Default::default()
});

assert!(resolved.work_relays().is_empty()); // no REQ, no delivery target
assert!(!resolved.uses_routers());
assert_eq!(resolved.admitted_relays(), Some(BTreeSet::from([a]))); // on_relays still admits
```

### Clearing exclusive_relays restores router participation without rewriting on_relays

```rust
use std::collections::BTreeSet;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use nostr::prelude::RelayUrl;

let a = RelayUrl::parse("wss://a.example").unwrap();
let b = RelayUrl::parse("wss://b.example").unwrap();
let mut resolved = ResolvedScope::from(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([a.clone()])),
        exclusive_relays: Update::set(Some(BTreeSet::from([b]))),
        ..Default::default()
    },
    ..Default::default()
});

resolved.apply(&Scope {
    sources: Sources {
        exclusive_relays: Update::set(None), // clear it
        ..Default::default()
    },
    ..Default::default()
});

assert_eq!(resolved.work_relays(), &BTreeSet::from([a])); // on_relays untouched by the clear
assert!(resolved.uses_routers()); // router participation comes back
assert_eq!(resolved.admitted_relays(), None); // unrestricted again
```

### Disabling relays turns off network work — but callers must check relays(), not work_relays()

`work_relays()` only ever looks at the exclusive/on_relays fields; it has no idea whether
`sources.relays` is on or off, so it keeps reporting whatever set is configured even when relay
work is disabled. `uses_routers()` is the one derived accessor that already folds both together.
A caller that actually opens relay work must check `relays()` itself before using
`work_relays()` for anything:

```rust
use std::collections::BTreeSet;
use fava_scope::{ResolvedScope, Scope, Sources};
use nostr::prelude::RelayUrl;

let a = RelayUrl::parse("wss://a.example").unwrap();
let resolved = ResolvedScope::from(Scope {
    sources: Sources {
        relays: Some(false), // no relay work at all for this operation
        on_relays: Some(BTreeSet::from([a.clone()])),
        ..Default::default()
    },
    ..Default::default()
});

assert!(!resolved.relays());
assert_eq!(resolved.work_relays(), &BTreeSet::from([a])); // unchanged: doesn't consult relays()
assert!(!resolved.uses_routers()); // uses_routers() does fold relays() in
assert_eq!(resolved.admitted_relays(), None); // admission is a separate question entirely
```

### Composing a nested scope with merge(), equivalent to sequential apply()

An outer scope's account and cache settings survive an inner scope that only sets
`exclusive_relays`; `on_relays` from the outer scope is untouched since the inner scope never
mentions it.

```rust
use std::collections::BTreeSet;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use nostr::prelude::{Keys, RelayUrl};

let account = Keys::generate().public_key();
let relay_a = RelayUrl::parse("wss://a.example").unwrap();
let relay_b = RelayUrl::parse("wss://b.example").unwrap();

let outer = Scope {
    account: Update::set(Some(account)),
    sources: Sources {
        cache: Some(false),
        on_relays: Some(BTreeSet::from([relay_a.clone()])),
        ..Default::default()
    },
};
let inner = Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay_b]))),
        ..Default::default()
    },
    ..Default::default()
};

// Composing first, then resolving once:
let merged = ResolvedScope::from(outer.merge(&inner));
// ...gives the same result as resolving the outer scope, then applying the inner one:
let mut applied = ResolvedScope::from(outer.clone());
applied.apply(&inner);

assert_eq!(merged, applied);
assert_eq!(merged.account(), Some(account)); // carried from outer
assert!(!merged.cache()); // carried from outer
assert_eq!(merged.on_relays(), &BTreeSet::from([relay_a])); // carried from outer, untouched
```

### An account override with Update::Inherit vs Update::Set

`Update::Inherit` (a bare `Scope::default()`'s `account` field) means the inner scope says nothing
about the account, so merging it over an outer scope keeps the outer account unchanged.

```rust
use fava_scope::{ResolvedScope, Scope, Update};
use nostr::prelude::Keys;

let alice = Keys::generate().public_key();
let outer = Scope {
    account: Update::set(Some(alice)),
    ..Default::default()
};

let unset_inner = outer.merge(&Scope::default()); // inner says nothing about account
assert_eq!(ResolvedScope::from(unset_inner).account(), Some(alice)); // outer's account survives

let bob = Keys::generate().public_key();
let overriding_inner = outer.merge(&Scope {
    account: Update::set(Some(bob)),
    ..Default::default()
});
assert_eq!(ResolvedScope::from(overriding_inner).account(), Some(bob)); // inner replaces it

let clearing_inner = outer.merge(&Scope {
    account: Update::set(None),
    ..Default::default()
});
assert_eq!(ResolvedScope::from(clearing_inner).account(), None); // inner clears back to "current account"
```

### Reading a partial field directly with Update::setting()

`setting()` is the plain accessor behind the `Inherit`/`Set` distinction: `None` for "nothing
supplied, keep inheriting", `Some(&value)` for "this field is set to exactly this value".

```rust
use fava_scope::Update;

let inherited: Update<bool> = Update::Inherit;
let supplied = Update::set(true);

assert_eq!(inherited.setting(), None);
assert_eq!(supplied.setting(), Some(&true));
```
