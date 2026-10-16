# fava

Thin assembly. `fava` owns no event, account or relay state of its own: `Fava::new` assembles
existing domain owners — `fava-accounts`, `fava-events`, `fava-routing`, `fava-subscriptions`,
`fava-publications`, and a relay registry — behind one cheap handle, and `Scoped` is the one
surface every app operation (read, subscribe, sign, publish) enters through, carrying one resolved
operation context with it.

## Constructing a `Fava`

```text
impl Fava {
    fn new(publication_store: impl PublicationStore, event_cache: Option<Arc<dyn EventCache>>, transport: Arc<dyn Transport>) -> Result<Self, StoreFailure>
}
```

`new` builds `Accounts::new()`, `Events::new(event_cache)`, `Routing::new()`, an empty relay
registry (see `Fava::relay` below), a `Subscriptions` and a `Publications` both wired to look up
relays through that same registry, and a dedicated background thread that drains an internal,
unbounded channel of `EventRecord`s arriving from relay connections and publication delivery into
`Events::update`, one record at a time, in the order they arrived. The only failure mode is the
publication store's own `load()` failing during assembly (`StoreFailure`, from `fava-publications`;
see that crate's own README for its contract — `fava` only ever calls `load`/`save` through it).

If `load()` instead returns publications saved by a previous run, construction re-emits each one's
record into that same internal channel (so `Events` already has them before `new` returns) and
resumes its delivery — which spawns one Tokio task per restored publication during construction
itself, before `new` returns. `Fava::new` is a plain synchronous call, but it still needs an active
Tokio runtime around it whenever the store isn't empty. Every example below starts from an empty
`MemoryStore`, which happens not to spawn anything on construction; that's a property of starting
empty, not evidence `Fava::new` is runtime-independent in general — every example here still runs
inside `#[tokio::main]` because other operations shown need the runtime too: `subscribe` can spawn
(see "Subscribing" below), and a successful `publish` call spawns its delivery task itself (see
"Publishing" below).

`Fava` is `Clone` — a cheap handle over one `Arc`-backed assembly; cloning it does not duplicate
any of the owners above, every clone shares the same ones.

```rust
use std::sync::{Arc, Mutex};

use fava::Fava;
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_accounts::Signer;
use fava_signer_local::LocalSigner;
use nostr::prelude::{Keys, RelayUrl};

#[derive(Clone, Default)]
struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

impl PublicationStore for MemoryStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        let mut records = self.0.lock().unwrap();
        records.retain(|record| record.id != publication.id);
        records.push(publication.clone());
        Ok(())
    }
}

/// A transport with no relay actually reachable; fine for examples that
/// never need a live connection (signing, publication admission, scoping).
struct UnavailableTransport;
impl Transport for UnavailableTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test connection")) })
    }
    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test document")) })
    }
}

let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();

let signer = Arc::new(LocalSigner::new(Keys::generate()));
let public_key = signer.public_key();
fava.accounts().add_signer(signer);
fava.accounts().select_account(public_key).unwrap();
```

The rest of the examples below reuse `MemoryStore`, `UnavailableTransport`, and this signed-in
`fava` handle.

## `Fava::accounts()` and `Fava::routing()`

```text
impl Fava {
    fn accounts(&self) -> Accounts
    fn routing(&self) -> Routing
}
```

Both just hand back the cheap, `Clone` handle to the owner `Fava` assembled at construction —
`fava_accounts::Accounts` and `fava_routing::Routing` respectively. Their own read/write surface,
account management, and routing configuration belong to those crates' own documentation; `fava`
only wires them into `Scoped` (`sign`, `publish`, `subscribe`) and into its relay registry below.
`fava.accounts().add_signer(..)`/`.select_account(..)` above are calls on that borrowed `Accounts`
handle, not on `Fava` itself.

## `Fava::relay`: today's relay registry

```text
impl Fava {
    fn relay(&self, url: RelayUrl, required_account: Option<PublicKey>) -> Relay
}
```

Today, the relay registry is a small `RelayRegistry` struct (the transport, the
`(RelayUrl, Option<PublicKey>) -> Relay` map, and the record sink relay construction needs) held
inside `Fava`'s own assembly: calling `relay` with a key not seen before creates a new
`fava_relay::Relay` over the transport given to `Fava::new` and remembers it; calling it again with
the same key returns the same `Relay`, not a new connection — infallibly, every call succeeds. `relay`
is itself a plain synchronous call, but creating that new `Relay` spawns a Tokio task (see
`fava-relay`'s own documentation), so a call for a key not already in the registry needs an active
Tokio runtime around it; a call for an already-known key does not spawn again. A
`required_account` of `None` and `Some(key)` are different identities at the same URL — a scope that
names an account gets its own relay *connection* object there, separate from the unscoped one. This
is only connection identity, not a claim that a relay's AUTH challenge is already exchanged or
answered anywhere in this codebase today — no AUTH exchange is implemented (see
`docs/internals/architecture-overview.md` §9, "the ordered, asynchronous AUTH policy chain": master
has no challenge handling, no policy, nothing for it in the wire protocol yet). What
`required_account` buys today is that one account's connection stays a separate `Relay` object from
another account's at the same URL — ready for whatever AUTH policy lands on top of it later, not a
sign that one already has.

Two settled-but-not-yet-built facts about this, from `docs/internals/architecture-overview.md` §9:
the relay registry is meant to move into its own crate, with ownership separate from the connection
owner and from this assembly — that move hasn't happened, so today's `RelayRegistry`-inside-`Fava`
is the real mechanism, not a placeholder; and once it does move, which call an app uses to obtain a
single `Relay` is itself still undecided — `Fava::relay` is the one real, working call today, and
this README does not claim it is where that call will end up living.

`Relay` has no public identity-comparison method of its own, so the dedup claim above is shown
indirectly, the same way `fava`'s own tests show it: `nip11()` fetches the relay's document exactly
once per distinct registry entry (see `fava-relay`'s own documentation for that fetch-once rule), so
counting document fetches on an otherwise-unreachable transport reveals whether two calls to
`Fava::relay` landed on the same entry or two different ones.

```rust
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use fava::Fava;
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use nostr::prelude::{Keys, RelayUrl};

# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
struct DocumentCountingTransport(Arc<AtomicU64>);
impl Transport for DocumentCountingTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test connection")) })
    }
    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        let documents = Arc::clone(&self.0);
        Box::pin(async move {
            documents.fetch_add(1, Ordering::Relaxed);
            Err(TransportError::new("no test document"))
        })
    }
}

# #[tokio::main]
# async fn main() {
// The fetch triggered by `nip11()` is a spawned task that may finish before
// or after this call subscribes to it; checking `snapshot()` first (rather
// than only awaiting `changed()`) is what keeps this race-free, since a bare
// `changed()` call would hang forever if the one-and-only update already
// landed before subscribing.
macro_rules! wait_populated {
    ($live:expr) => {
        while $live.snapshot().is_none() {
            let _ = $live.changed().await;
        }
    };
}

let documents = Arc::new(AtomicU64::new(0));
let fava = Fava::new(
    MemoryStore::default(),
    None,
    Arc::new(DocumentCountingTransport(Arc::clone(&documents))),
)
.unwrap();
let url = RelayUrl::parse("wss://relay.example").unwrap();

// Same key twice: one registry entry, one fetch between the two `nip11()` calls.
let mut first = fava.relay(url.clone(), None).nip11();
let mut first_again = fava.relay(url.clone(), None).nip11();
wait_populated!(first);
wait_populated!(first_again);
assert_eq!(documents.load(Ordering::Relaxed), 1);

// A required account makes a different identity at the same URL: a second fetch.
let mut required = fava.relay(url, Some(Keys::generate().public_key())).nip11();
wait_populated!(required);
assert_eq!(documents.load(Ordering::Relaxed), 2);
# }
```

## Building a scope: `apply`, `scoped`, `default`

```text
impl Fava {
    fn apply(&self, scope: Scope)
    fn scoped(&self, scope: Scope) -> Scoped
    fn default(&self) -> Scoped
}
```

`fava` re-exports `fava_scope::{Scope, Sources, Update, ResolvedScope}`: a `Scope` is a partial
override (every field optional/`Update::Inherit` by default); `Sources` holds the partial relay and
cache configuration; `Scope.account: Update<Option<PublicKey>>` is the other field, overriding which
account a scoped operation signs/publishes as (see "Signing" below for a worked override example);
`Update<T>` is `Inherit` (keep whatever the outer scope or current defaults say) or `Set(value)`
(replace it); `ResolvedScope` is the fully-resolved result `Scoped` actually carries. `Fava::apply` mutates the defaults every later `default()`/`scoped()` call starts from, in
place. `Fava::scoped` clones the current defaults and applies the given `Scope` as one more overlay
on top (via `ResolvedScope::apply`, which is `fava-scope`'s own merge rule — see that crate's
documentation for the full resolution semantics; what matters here is that `scoped`'s `Scope`
always applies *after*, i.e. can override, whatever `apply` last set). `Fava::default` is just
`scoped` with an empty `Scope`, i.e. the resolved defaults with no per-call override.

```rust
# use std::sync::{Arc, Mutex};
# use fava::Fava;
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use nostr::prelude::RelayUrl;
# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
# struct UnavailableTransport;
# impl Transport for UnavailableTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test connection")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test document")) })
#     }
# }
# #[tokio::main]
# async fn main() {
use std::collections::BTreeSet;

use fava::{Scope, Sources};
use nostr::prelude::{Filter, Kind};

let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();
let archive_relay = RelayUrl::parse("wss://archive.example").unwrap();

// Every later default()/scoped() call now also reads from the archive relay.
fava.apply(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([archive_relay.clone()])),
        ..Default::default()
    },
    ..Default::default()
});
let default_demands = fava
    .default()
    .subscribe(Filter::new().kind(Kind::TextNote))
    .demands()
    .snapshot();
assert_eq!(default_demands.len(), 1);
assert_eq!(default_demands[0].relay, archive_relay);

// A per-call override on top of that default: skip relays entirely for this one scope.
let cache_only = fava.scoped(Scope {
    sources: Sources {
        relays: Some(false),
        cache: Some(false),
        ..Default::default()
    },
    ..Default::default()
});
assert!(
    cache_only
        .subscribe(Filter::new().kind(Kind::TextNote))
        .demands()
        .snapshot()
        .is_empty()
);
# }
```

## `Scoped`: the surface every app operation enters through

```text
impl Scoped {
    fn query(&self, filters: &[Filter]) -> Vec<EventRecord>
    fn count(&self, filters: &[Filter]) -> u64
    fn subscribe(&self, request: impl Into<Request>) -> Subscription
    fn sign(&self, event: EventBuilder) -> Result<Event, SignError>
    fn publish(&self, record: EventRecord) -> Result<PublicationId, PublishError>
    fn publication(&self, id: PublicationId) -> Option<PublicationRecord>
}
```

`Scoped` is a plain `Clone` snapshot: one resolved scope paired with the same borrowed owners every
other `Scoped` shares. `query`/`count` are `Events::query`/`count` read through this scope's
`cache`/`admitted_relays` (see `fava-events`' README for the one-shot selection semantics those
apply). `subscribe` opens a retained subscription the same way described next.

### Subscribing

`subscribe` takes `impl Into<Request>` and delegates straight to
`fava_subscriptions::Subscriptions::subscribe` with this `Scoped`'s resolved scope. `fava`
re-exports `Request`, `Subscription` and `Demand` from `fava-subscriptions` — a bare `Filter`,
`Vec<Filter>` or filter array converts into a one-shot `Request` directly, and `Request::live(..)`
wraps a `fava_live::Live<Vec<Filter>>` whose later changes refilter the same subscription and its
relay demand in place (see `fava-subscriptions`' README for `Request`, `Demand`, and the full
`Subscription` contract — `records()`, `occurrences()`, `demands()`, `current()`, and what keeps a
subscription alive — all of which apply unchanged here). One thing `fava` does *not* re-export is
`Occurrences`: calling `subscription.occurrences()` works with no extra dependency, but naming that
return type in your own code (e.g. a struct field) needs `fava-subscriptions` added directly.

`subscribe` is itself a plain synchronous call, but two things inside it can spawn: its own
background watcher task (only for a live request or a scope that uses routers), and acquiring a
relay through `relay_for` (only on a cache miss — the same new-key case `Fava::relay` spawns on
above). A `Request::Fixed` subscription whose scope has `relays()` false, or whose filters are
empty, triggers neither and needs no runtime; the simple default is still to call `subscribe` from
within one, since which case applies depends on the scope and the registry's current contents (see
`fava-subscriptions`' README for exactly where each spawn comes from).

```rust
# use std::sync::{Arc, Mutex};
# use fava::Fava;
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use nostr::prelude::RelayUrl;
# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
# struct UnavailableTransport;
# impl Transport for UnavailableTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test connection")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test document")) })
#     }
# }
use std::collections::BTreeSet;

use fava::{Scope, Sources, Update};
use nostr::prelude::{Filter, Kind};

# #[tokio::main]
# async fn main() {
let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();
let relay = RelayUrl::parse("wss://relay.example").unwrap();

// `Fava::relay` is used by `subscribe` itself to acquire this relay the first
// time it's needed — no separate "install the relay first" step exists.
let subscription = fava
    .scoped(Scope {
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
            ..Default::default()
        },
        ..Default::default()
    })
    .subscribe(Filter::new().kind(Kind::TextNote));

let demands = subscription.demands().snapshot();
assert_eq!(demands.len(), 1);
assert_eq!(demands[0].relay, relay);
# }
```

### Signing: today's synchronous, scope-respecting door

`sign` is a direct, synchronous call into `fava_accounts::Accounts::sign` with this scope's
resolved `account()`. It fails immediately — it never waits — on any of four `SignError`s: no
current/resolved account at all (`NoCurrentAccount`); a public key `Accounts` has never heard of at
all, via `add_account` or `add_signer` (`UnknownAccount`); a *known* account — one `add_account` or
`add_signer` has registered — that currently has no signer attached, or has one not reporting
`Available` right now (`SignerUnavailable` covers both: known-but-signerless and
known-but-unavailable are the same error, not two); or the attached signer itself failing to produce
a signature, or producing one that doesn't parse as valid (`Signer(SignerError)`, wrapping either
case). Past all four, it returns the signed `Event`.

`Accounts::wait_and_sign` — an async call that returns a `SigningRequest` and waits for a signer
with no timeout instead of failing immediately — is real and already used today: `Scoped::publish`
is a real, supported entry into it (see "Publishing" below — publishing an unsigned record waits
through exactly this call), just not a general-purpose one. It's also reachable directly as
`fava.accounts().wait_and_sign(builder, author)`, but that call takes an explicit author key rather
than a resolved scope, and there is still no scope-respecting, general app-facing waiting/async
`sign`-equivalent onto it. `docs/internals/architecture-overview.md` §9 lists exactly this — "one
asynchronous, scope-respecting signing door for app operations" — as settled design, not built; this
is a real implementation gap, not a case for inventing an async `Signer` trait or a new API to fill
it.

```rust
# use std::sync::{Arc, Mutex};
# use fava::Fava;
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use fava_signer_local::LocalSigner;
use fava_accounts::Signer;
# use nostr::prelude::{Keys, RelayUrl};
# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
# struct UnavailableTransport;
# impl Transport for UnavailableTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test connection")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test document")) })
#     }
# }
use nostr::prelude::{EventBuilder, Kind};

let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();

// No account selected yet: fails immediately rather than waiting for one.
assert!(matches!(
    fava.default().sign(EventBuilder::new(Kind::TextNote, "too soon")),
    Err(fava_accounts::SignError::NoCurrentAccount)
));

let signer = Arc::new(LocalSigner::new(Keys::generate()));
let public_key = signer.public_key();
fava.accounts().add_signer(signer);
fava.accounts().select_account(public_key).unwrap();

let event = fava
    .default()
    .sign(EventBuilder::new(Kind::TextNote, "hello"))
    .unwrap();
assert_eq!(event.pubkey, public_key);

// A scope naming a second account signs through that account instead, for
// this one call — `fava.default()` (and any scope not naming an account)
// keeps using the current/first account, unaffected. See fava-scope's own
// README for the full `Scope.account`/`Update` resolution rules; this is
// just `Scoped::sign` reading the field it already resolves.
use fava::{Scope, Update};

let second_signer = Arc::new(LocalSigner::new(Keys::generate()));
let second_public_key = second_signer.public_key();
fava.accounts().add_signer(second_signer);

let second_event = fava
    .scoped(Scope {
        account: Update::set(Some(second_public_key)),
        ..Default::default()
    })
    .sign(EventBuilder::new(Kind::TextNote, "from the second account"))
    .unwrap();
assert_eq!(second_event.pubkey, second_public_key);

let still_default = fava
    .default()
    .sign(EventBuilder::new(Kind::TextNote, "still the first account"))
    .unwrap();
assert_eq!(still_default.pubkey, public_key);
```

### Publishing

`publish` delegates to `fava_publications::Publications::publish` with this scope. Before it ever
tries to persist anything, it checks the scope has somewhere to deliver to: `PublishError::NoDeliveryPath`
fires immediately when the scope's `relays()` is `false`, or when its `work_relays()` is empty *and*
it doesn't use routers (an explicit, empty `exclusive_relays` set does both at once). A scope that
uses routers but hasn't had any destination selected yet is accepted, not rejected — routing is
expected to supply destinations later, the same way a subscription's relay demand can arrive after
it opens (see `fava-subscriptions`' README). Only past that gate does it call the store: a real save
failure comes back as `PublishError::Store(StoreFailure)`. Neither rejection spawns anything.
Past that gate, a successful `publish` spawns its delivery task — inside the call itself, before
`publish` returns, not merely scheduled for some later point — and returns the assigned
`PublicationId`; delivery then continues asynchronously inside `fava-publications` (which also uses
`Fava::relay`'s registry to reach each target, each lookup carrying its own runtime requirement as
described above). This is `fava`'s own assembled `Publications`, always constructed with delivery
via `open_with_delivery`; `fava-publications` also has a storage-only `Publications::open` with no
delivery at all (`fava` never constructs one this way) — see that crate's own README for its
contract.

`publish` does not require `record`'s event to already be signed: an `EventRecord` built over an
`Event` with `sig: None` is accepted. If delivery reaches a target relay before that event has a
signature, `fava-publications` finalizes one from the body (kind, content, tags, `created_at`),
picks the signing account as `scope.account()` or, absent that, the body's own `pubkey`, and waits
(through `Accounts::wait_and_sign`, with no timeout) for that account's signer to become available —
updating the stored record with the signed event once it does. This is a real, supported way to get
the waiting/async signing behavior named under required gap #1 above today; it's just reachable only
by publishing an unsigned record, not as a general-purpose call `Scoped` exposes on its own.

`publication(id)` reads back the durable `PublicationRecord` — its `targets`, per-relay `answers`,
and `routing_finished`/`stopped` facts — or `None` if `id` was never issued by this `Publications`
owner (a stale/foreign id, never one that "expired" after being valid). The full delivery contract —
`PublicationRecord`'s fields, `RelayAnswer`, retry/stop behavior — belongs to `fava-publications`'
own documentation; `fava` only forwards to them under this
scope.

```rust
# use std::sync::{Arc, Mutex};
# use std::collections::BTreeSet;
# use fava::{Fava, Scope, Sources, Update};
# use fava_event_model::EventRecord;
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};
# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
# struct UnavailableTransport;
# impl Transport for UnavailableTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test connection")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no test document")) })
#     }
# }
# #[tokio::main]
# async fn main() {
let store = MemoryStore::default();
let fava = Fava::new(store.clone(), None, Arc::new(UnavailableTransport)).unwrap();
let relay = RelayUrl::parse("wss://relay.example").unwrap();
let event: fava_event_model::Event = EventBuilder::new(Kind::TextNote, "hello")
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&Keys::generate())
    .unwrap()
    .into();

let id = fava
    .scoped(Scope {
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
            ..Default::default()
        },
        ..Default::default()
    })
    .publish(EventRecord::new(Arc::new(event), Default::default()))
    .unwrap();

let publication = fava.default().publication(id).unwrap();
assert_eq!(publication.targets, BTreeSet::from([relay]));
# }
```
