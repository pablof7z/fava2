# fava

`fava` is the Nostr SDK entry point for signing, publishing, queries and live subscriptions.
Operations run through `Fava`; the relay settings of one operation are chained on its builder.
Lazy queries compose live value sets, match rows against changing keys, and enrich each row with
an ordered child query. Keyed subscription descriptions let a consumer follow changing sources
while retaining the discovery context that selected them.

## How it works

`Fava` combines relay connections, routing, publication, event processing and subscriptions. Relay
arrivals and publication updates enter one event input; queries and live subscriptions select from
its results. `query`, `subscribe` and `publish` return builders that carry the operation's relay
settings and, for `subscribe` and `publish`, the session it runs as; the operation resolves them
when it starts. There are no app-wide relay settings: relays an app always wants are an `AppRouter`
router (`fava-router-app`) listed in `FavaBuilder::routers`, and `fava.router::<AppRouter>()` hands back
the installed router as a handle.

## Construct the SDK

`Fava::builder(publication_store, event_cache, pool)` takes three required application-supplied
arguments, chains optional setup (`.routers(...)`, `.encryption_store(...)`,
`.recent_check_capacity(...)`), and completes all setup in `.build()?`:

- `PublicationStore` persists publication intent: event, publishing session, destinations and answers.
- `Arc<dyn EventCache>` supplies stored events and accepts interpreted event changes.
- `FavaRelayPoolsBuilder` (`FavaRelayPools::builder(transport)`, from `fava-relay-pools`) holds the
  `Arc<dyn Transport>` that supplies relay connections and relay-information documents.
- `.routers(...)` lists the routers in the order they run: any `IntoIterator<Item = PreparedRouter>`.
  Omitting it (or passing `[]`) routes nothing; only explicit relays and the cache serve.
- `.encryption_store(store)` installs the decryption cache before routers are built.
- `.recent_check_capacity(capacity)` sizes the in-memory recent-check cache (default 100,000 keys)
  before routers are built.

```rust,ignore
let fava = Fava::builder(store, cache, pool)
    .routers(routers)
    .build()?;
```

A relay waits 5 ms after the first new subscription for others to join it before it writes the
REQ. The supplied pool builder carries the caller's setup-time wait.

A router crate's `build` (or `builder(...).build()`) returns a `PreparedRouter`. An app's own router is
`PreparedRouter::new(|ctx: &RouterContext| MyRouter::new(ctx))`; the closure runs once for each `Fava`
the value is listed for (the value is `Clone`: a recipe, not a router), in list order, receiving a
`RouterContext` of lower-layer owners (`events()`, `observations()`, `pool()`, read-only `session()`,
and unrouted `subscribe(...)` sharing `recent_check_capacity`) before `FavaRouting` is created.
Similarly, `PreparedAuthPolicy::new(|ctx: &AuthContext| ...)` receives an `AuthContext` (`events()`,
`observations()`, read-only `session()`) before `FavaRelayPools` is built with its immutable auth
policy chain. Auth policies own obtaining the signer to authenticate with (for example
`AcceptUserRelays` resolves the logged-in signer from `ctx.session()`); operations pass only the
acting account.

Construction assembles strictly bottom-up with no reference cycles: it opens retained publications
and restores their events, builds auth policies via `AuthContext`, completes `FavaRelayPools` with
those policies, builds `FavaSubscriptions`, builds routers via `RouterContext` and installs them on
`FavaRouting`, then starts delivery of the restored and new publications. Stored events come from
the supplied cache. Nobody is logged in yet: a restored unsigned publication waits, saved and
unsigned, with `SignError::SignerUnavailable(pubkey)`, until `log_in` provides its author's signer.

## Log in and out

A `Session` is a signer or a read-only key. `log_in(session)` makes it the session of every later
operation; `log_out()` clears it. Logging in a signer also binds it to the restored unsigned,
unfinished publications by its key that have no signer yet, and resumes their delivery. The call
is safe to repeat. `log_out` takes nothing back: a publication already bound keeps its signer and
finishes. An operation keeps the session it started with.

```rust,ignore
fava.log_in(signer);                       // or fava.log_in(public_key) for a read-only session
let me = fava.current_pubkey();            // Live<Option<PublicKey>>, wakes only on log-in/out
let signs = fava.can_sign();               // Live<bool>: false when logged out or read-only
fava.log_out();
```

`pool()` returns the shared `FavaRelayPools` owner for direct relay lookup. Which sessions an app
knows and offers is app state: the app holds its signers.

Totals are plain reads taken when called, not live values:

```rust,ignore
cache.count();                        // events stored: the cache passed to Fava::builder
fava.subscriptions_open();            // subscriptions the app opened and has not stopped or dropped
let relays = fava.pool().relays().snapshot();
relays.len();                         // known relays: every relay the pool created
relays.iter()
    .filter(|relay| *relay.connection().snapshot() == Connection::Connected)
    .count();                         // connections
relays.iter()
    .map(|relay| relay.subscriptions().snapshot().len())
    .sum::<usize>();                  // subscriptions as REQs on the wire
```

`router::<R>()` returns `Some` clone of the first installed router of type `R` (`R: Router +
Clone`), so the app keeps no handle of its own. The built-in routers' clones share one relay list,
so a change through the returned handle reaches the installed router. It returns `None` when no
router of type `R` is installed.

```rust,ignore
let installed = fava.router::<AppRouter>();
```

```rust,ignore
let relay = fava.pool().relay(url, None);
```

## Choose an operation's relays and session

Relay settings are chained on the builder of `subscribe` and `publish`:

- `.on_relays([..])` adds relays to the destinations routers choose;
- `.only_on_relays([..])` uses only those relays: routers are not consulted, and reads admit only
  matching events one of them accepted or returned, or an active publication currently intends
  for one of them. Confirmed relay associations remain distinct from publishing intentions.
  When it is set, `.on_relays` is ignored, in either order;
- `.use_relays(false)` does no relay work;
- `.with_session(signer_or_key)` runs the operation as that session instead of the logged-in one: a
  signer, or a public key for a read-only session.

`query` has only `.only_on_relays([..])`, because it does no relay work and reads only admission.
`subscribe` also has `.skip_cache()` (below). Nothing is resolved until the builder ends in
`.start()` or `.get()`: the operation then runs as the chained session, or the one logged in at
that moment, and keeps it. Something that follows the logged-in key (a query on its own notes)
follows `current_pubkey()`.

```rust,ignore
fava.log_in(signer);
let sub = fava.subscribe(&filter).on_relays([relay1, relay2]).skip_cache().start();
let id = fava.publish(event).only_on_relays([relay1]).start()?;
let events = fava.query(&filter).only_on_relays([relay1]).get()?;
```

## Sign an event

`Fava::sign(draft)` takes an `EventBuilder`, or an `Event` or `&Event`, and returns a future
yielding the event finalized as the logged-in session's signer and signed. What the draft keeps and
replaces is the `Signer::sign` contract of `fava-signer`. The session alone chooses the signer: an
`Event` or `&Event` is re-signed as that signer whoever authored it, and a builder with an explicit
`pubkey` keeps it for the signer to accept or refuse. Nobody logged in, or a read-only session,
fails with `SignError::NoSigner`. To sign as another signer, call that signer's `Signer::sign`.
Plain `EventBuilder` calls work directly without any extra trait import; import
`fava::EventBuilderExt` when calling builder methods on a wrapper type (`Profile`, `List`,
`FollowList`, etc.).

```rust,ignore
fava.log_in(signer);
let event = fava.sign(draft).await?;
println!("{} signed {}", event.pubkey, event.id);
```

A signer that cannot answer right now (a remote signer that is offline) keeps the future pending
and owns that waiting; `Err` is its final refusal. A later log-in cannot retarget the event. The
future returns one result; dropping it abandons the request.

## Encrypt and decrypt

```rust,ignore
let fava = Fava::builder(publications, cache, pool)
    .routers(routers)
    .encryption_store(encryption_store)
    .build()?;

let Decrypted { event, plaintext } = fava.decrypt(&received).await?;
let ciphertext = fava.encrypt(bob, "raw text").await?;
println!("{}: {plaintext}", event.pubkey);
```

- `fava.decrypt(&event)` returns the event, untouched, with its plaintext. The other party is the
  author, or, for an event the logged-in key wrote, the `p` tag it was sent to (its own key for a
  list or setting). The encryption store answers first; on a miss the logged-in signer decrypts
  NIP-04 or NIP-44 and the store records it. Empty content is empty plaintext.
- `fava.encrypt(peer, plaintext)` encrypts with NIP-44 from the logged-in
  signer and record the plaintext in the store.
- Without a store every decryption asks the signer. With one, a payload decrypted before reads
  without a signer, a read-only session included.
- Nobody logged in fails with `EncryptionError::NoSigner`, as does a read-only session that needs
  the signer. Publishing a draft whose content waits for `encrypt` fails with
  `PublishError::Build(BuildError::Unencrypted)`.

## Publish an event

`publish(draft)` returns a `PublishBuilder`; nothing happens until its `.start()`, which admits it
and returns its `PublicationId`. The draft is an `EventBuilder` or a draft type that converts into
one; `.start()` finalizes it as the
session's key (a `pubkey` set on the draft wins), and a draft with no kind fails with
`PublishError::Build`. An `Event` or `Arc<Event>` is published as it is instead (`fava::Publishable`),
which is how you republish someone else's event or one you signed with `fava.sign`. A new event from an existing one is
an editable draft supplied to `publish`.

An event with an absent signature is admitted when the session's signer is its author
(`PublishError::NoSigner` and `PublishError::SignerMismatch` otherwise); the event is retained and
signed with that signer before relay delivery, and the signer is dropped immediately once signing
settles. Signing adds the signature; id, author, creation
time, kind, tags and content stay as published. A signed event is published as the session
whoever authored it, retaining no signer.

```rust,ignore
fava.log_in(signer);
let publication = fava.publish(draft).start()?;
let copy = fava.publish(seen_event).only_on_relays([archive]).start()?;
let progress = fava.publication(publication).expect("admitted publication");
println!("targets: {:?}", progress.snapshot().record.targets);
```

The publication's `targets` hold the relays it is intended for. The shared event cache keeps
current publishing intentions in memory separately from confirmed relay associations; both
qualify matching relay-restricted reads. Publishing and resuming unfinished delivery work
require Tokio.

## Follow publication progress and stop delivery

`publication(id)` returns the publication's `Live<PublicationState>`. Read its
`record` for the event, targets, relay answers, routing and stopping; `signing_error` reports a
failed signing attempt. An unstopped unsigned event with no error is awaiting its signature.

```rust,ignore
let mut progress = fava.publication(id).expect("retained publication");
loop {
    let state = progress.snapshot();
    println!("answers: {:?}", state.record.answers);
    if let Some(error) = &state.signing_error {
        eprintln!("signing failed: {error}");
        break;
    }
    if state.record.is_terminal() {
        break;
    }
    progress.changed().await?;
}
```

`publications()` returns every currently retained publication (restored and in-session) as
`Vec<Live<PublicationState>>`. `stop_publication(id)` stops remaining delivery and leaves the
receipt readable:

```rust,ignore
fava.stop_publication(id);
assert!(fava.publication(id).unwrap().snapshot().record.stopped);
```

## Query and subscribe

`query(filters).get()` performs a one-shot stored selection and returns `Result<Vec<Arc<Event>>, CacheError>`.
`subscribe(filters)` describes a live observation combined with its relay demand; nothing
takes effect until `.start()`. Both select from the event cache; new publications enter that cache
through the same event-processing path as relay arrivals.

```rust,ignore
let filter = Filter::new().kinds(KIND_TEXT_NOTE).limit(20);
for event in fava.query(&filter).get()? {
    println!("{}: {}", event.id, event.content);
}
let subscription = fava
    .subscribe(&filter)                                 // #[must_use]: nothing happens yet
    .on_change(|change| {
        for event in &change.added_or_updated {
            println!("{}: {}", event.id, event.content);
        }
        for id in &change.removed {
            println!("removed: {id}");
        }
    })
    .on_event_seen(|event, relay| println!("{} arrived on {relay}", event.id))
    .on_eose(|sub, relay| println!("{relay} sent everything it had"))
    .on_closed(|sub, relay, message| println!("{relay} closed it: {message}"))
    .on_skipped(|sub, relay| println!("{relay} was not asked"))
    .accepted_staleness(std::time::Duration::from_secs(3600))
    .start();
```

Every chained call is optional. The callbacks are the conversation with the relays, one per kind of
frame and per relay: `on_event_seen` hears every `EVENT` frame on the subscription's requests
whose event was verified and kept or already held (the `&Arc<Event>`, repeats included; never an
invalid, deleted or expired one). A relay `REQ` already open that covers this subscription is shared
instead of a new one being sent, so it also reports that `REQ`'s other events, outside this
subscription's filters, and an event can be reported twice from one relay; test the event against
the filters when only matches matter; `on_eose` a relay's `EOSE`; `on_closed` a relay
closing a request, with its message; `on_skipped` a relay that was wanted but not asked because a
recent check covers it. They all run on the event worker in one order: each after the event it
concerns was handled, and `on_eose` after that relay's answer reached `on_change`. `EOSE` and
`CLOSED` are per connection, not final: after a reconnect they can arrive again. A subscription
that comes to rely only on relay `REQ`s that already had their `EOSE` hears `on_eose` at once and
only the frames after; `.groupable(false)` gives it a `REQ` of its own. The callbacks run inside the
Tokio runtime that was current at `start()`, so one can start another subscription, and one can
call `close()` on the handle it receives. A callback that never returns stalls the worker.

`close_on_eose()` ends each relay's `REQ` at that relay's `EOSE` instead of keeping it open: a relay
that answers at once is released while slower ones are still asked. The observation stays open until
`stop()`, a `REQ` another subscription shares stays on the wire for it, and a relay that answered is
not asked again for the same filters (changed filters, or a newly routed relay, are asked). A nested
query chooses for itself, on its own builder before `flat_map`.

`skip_cache()` makes a subscription read nothing stored, at start or when its filters change: it
starts empty and receives every matching event that arrives afterwards, from its relays, from other
subscriptions or from a local publish, including repeats of events the cache holds. It always asks
its relays itself (no shared `REQ`, no `accepted_staleness`), and its events are still written to
the cache.

`accepted_staleness(d)` asks each relay only for the authors of replaceable events (`kind:author`,
or `kind:author:d` with `#d`) not checked there within `d`; other filters are sent whole. Checks
come from earlier subscriptions' REQs that had EOSE, are kept in memory (100,000 keys, set with
`FavaBuilder::recent_check_capacity`) and are lost on restart.

The whole initial backfill arrives as one change before `start()` returns. Later event
membership and signature changes use the same callback, one change per store step (a replacement
lists the new event as added and the old ID as removed), serialized per observation. The cache limits each filter's one-shot query
result (500 when a filter has none). A subscription's limits bound only the stored backfill at opening or refiltering;
matching held events survive refiltering, and later arrivals can grow beyond the limit.
`requests()` exposes relay demand and each relay's progress independently; each `RelayRequest::relay`
is the `Relay` connection holding the REQ, so its `connection()` and `connect_error()` say whether
a `Pending` request is waiting for the relay to come online. EOSE reports that a
relay finished its initial response; the subscription continues delivering later events.

Keeping a subscription or its `requests()` value retains its observation and demand
independently of the original `Fava` handle, until the last holder drops. `close()` ends only the
relay demand at once, even while such values are held; matching events that reach the event cache by
other means (a publish, another subscription) still arrive. `stop()` also ends the observation.
Both are idempotent. Relay-enabled subscriptions require Tokio.

`start_closed()` opens an observation with relay demand already closed for its entire newly
owned query graph. Even a nested query with explicit `use_relays(true)` starts closed. Captured
upstream dependencies keep their existing relay work and lifetime. This applies from startup,
so those newly owned queries send no REQ before closing.

`Subscription::filters()` returns the live effective filter snapshots independently of relay
demand. They keep following their inputs after `close()`; `stop()` ends the observation.

```rust,ignore
let local = fava.subscribe(filter).start_closed();
for filter in local.filters().snapshot().iter() {
    println!("effective filter: {filter:?}");
}
```

## Nested queries

A filter field takes a query's result. `flat_map` turns a subscription into a `LiveQuery`: the
values a function gives for the events it selects (`fava_primitives` names the common ones: `ids`,
`authors`, `event_ids`, `public_keys`, `coordinates`, `hashtags`, `identifier`). Put it in any field
of another filter, and the subscription that reads that filter starts it, so the inner and the
outer follow each other:

```rust,ignore
let notes = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(
        fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(fava.current_pubkey()))
            .flat_map(public_keys),
    ))
    .only_on_relays([relay])   // the contact lists are asked on `relay` too
    .start();
```

Logging in as someone else changes the inner filter, which moves the set, which refilters the
outer. A new contact list from another device does the same. A value stays in the set while at
least one selected event gives it, and `f` skips whatever it cannot read.

- **Settings.** The outer's session, `use_relays`, `skip_cache` and relay sets reach the nested
  query unless it chains its own: a setting chained on the inner builder, or on the `LiveQuery`
  (`on_relays`, `only_on_relays`, `use_relays`, `with_session`, `skip_cache`), wins, and the later
  call wins as on a builder. An inherited `only_on_relays` also limits which events the nested query
  admits. The session is the one resolved when the outer started.
- **Lists.** A field takes a list of parts, and its set is their union. A part is a value, an
  `Option`, a `Live`, a `BTreeSet`, a `LiveQuery` or a list of them. Parts of one type go in an
  array or a `Vec`, parts of different types in a tuple:
  `.authors((fava.current_pubkey(), pablo))`, `.authors([first_people, second_people])`.
  An empty set is `BTreeSet::new()`.
- **Difference and intersection.** `a.without(b)` and `a.intersect(b)` take `b` as a field does,
  under the same inherited settings; settings chained on the result apply to every part that sets
  none: `followed_keys.without(muted_keys)`.
- **One instant.** Where two or more inputs that can change meet (a filter's fields, an operation's
  filters, the parts of a `without`), the read waits until every query under it has read the same
  inputs. After a switch of the logged-in account, `followed_keys.without(muted_keys)`
  stays on the old account's set until both of the new account's lists are read, then moves once;
  it never combines one account's follows with the other's mutes. A read of one changing input
  moves on every change. Parts in separate subscriptions are not covered.
- **Once per operation.** A `LiveQuery` held by several fields, or inside a `without` and in
  another field, is started once by the subscription that reads them.
- **Closing.** `close()` and `stop()` on the outer reach every nested query, including one a rebound
  field starts later (it starts closed).
- **Reading the set.** `.start()` gives a `ValueSubscription`: `live()` is the set, `requests()`
  its relay demand, `close()` and `stop()` end it.
- **Ordering the values.** `.sorted(By::Count)` (most events name a value first, "most tagged"),
  `By::Newest` (named most recently first) or `By::Oldest` (named first first), before `.start()`,
  makes `live()` a list of `(value, Seen)` in that order. `SortedQuery` forwards `on_relays`,
  `only_on_relays`, `use_relays`, `with_session`, and `skip_cache` to its inner query before
  `.start()`. `Seen` holds `events` (how many selected
  events name the value), `newest` and `oldest` (their `created_at`); removing a naming event moves
  the numbers and the order. `set()` is the set, which changes only when the set does: put it in a
  filter field, and order the field's events by the list.

  ```rust,ignore
  let reposted = fava
      .subscribe(Filter::new().kinds(6).authors(people))
      .flat_map(event_ids)
      .sorted(By::Count)
      .start();
  let feed = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).ids(reposted.set())).start();
  for (id, seen) in reposted.live().snapshot().iter() {
      // seen.events reposts of `id`, last at seen.newest
  }
  ```
- **Single-entity latest reads.** `SubscribeBuilder::latest(mapper)` returns a lazy `LatestQuery<T>`
  (`#[must_use]`, requiring no `Ord` bound on `T`) that tracks the newest admitted event by
  `(created_at, id)` where `mapper(&event)` returns `Some(_)`. Chain relay, session, cache,
  staleness, `groupable`, or `close_on_eose` options and call `.start()` to receive a
  `LatestSubscription<T>` with `live() -> Live<Option<T>>`, `requests()`, `backfill()`, `close()`,
  and `stop()`. Dropping `LatestSubscription<T>` keeps the read open while any clone of `.live()`
  (or a derived view) is held; `stop()` ends it immediately even while clones remain.
- **Queries.** `fava.query(&filter).get()` reads a nested field once with no relay work; it needs a
  Tokio runtime.

Protocol helpers can return the same `LiveQuery` values for use in native filters and composition.

## Compose live query results

`LiveQuery` operations remain lazy until started or used by another operation. `union` combines
matching values with OR. `flat_map` on a query projects each selected value to zero or more
values; colliding outputs appear once. Here `reviewers` and `authors` are key queries, and
`tagged_rows` is a query of `(PublicKey, String)` pairs:

```rust,ignore
let people = reviewers.union(authors);
let matched = tagged_rows.intersect_by(people, |(person, _)| *person);
let tags = matched.flat_map(|(_, tag)| [tag.clone()]).sorted(By::Count).start();
for (tag, seen) in tags.live().snapshot().iter() {
    println!("{tag}: {} events", seen.events);
}
```

`intersect_by` retains rows whose extracted key is currently selected by its second query.
Either input changes the result: changing the people set updates matching rows even while the
same event still supplies them. A row's counts come from its own supporting events. Across
projection and union, each supporting event counts once, even when several paths reach it.
Changes to those event facts update ordering independently of changes to the value set.

### Enrich rows with their latest matching value

`bind_first` describes one ordered child per selected parent value. It projects the child's
first result, or `None` when that child is empty. The parent remains selected either way:

```rust,ignore
let reads = fava.clone();
let latest = people.bind_first(
    move |person| reads.subscribe(Filter::new().kinds(1).authors(*person))
        .flat_map(|event| [event.content.clone()])
        .sorted(By::Newest),
    |person, text| (*person, text.cloned()),
).start();
for (person, text) in latest.live().snapshot().iter() {
    println!("{person}: {text:?}");
}
```

Unchanged parent values retain their children. New values start children; removed values release
their children. The selected child uses native ordering. Enriched rows combine their parent's
and selected child's distinct supporting events; an empty child leaves the parent's facts.

Captured ancestor queries keep the discovery context in which this operation bound them.
A child's explicit relay settings apply to that child. Separate root operations and explicitly
configured sibling queries keep their own settings, independent of branch order.

### Describe changing subscription sources

`subscriptions` turns a key query into a lazy `SubscriptionSet<K>`. Its factory returns an
ordinary unstarted builder for each key; the consumer owns the resulting subscriptions:

```rust,ignore
let reads = fava.clone();
let sources = people.subscriptions(move |person| {
    reads.subscribe(Filter::new().kinds(1).authors(*person).limit(20))
});
```

Pass the description to its consuming owner. For direct access, `sources.start()` starts key
discovery and returns `StartedSubscriptionSet`: `keys()` is its live key set, `builder(&key)`
returns a native builder retaining the captured discovery context, and `requests()` is discovery's
live relay demand. The factory's fields and limits are the caller's choices.

```rust,ignore
let discovery = sources.start();
for person in discovery.keys().snapshot().iter() {
    println!("selected: {person}");
}
```

`close()` on a value subscription releases relay work throughout its graph while observations
continue selecting locally available events. Children discovered later start closed too.
`stop()` ends its observations and future child creation. Its live `requests()` reflects later
child additions and removals. Holding derived live values retains their native query lifetime.
On a `StartedSubscriptionSet`, `close()` and `stop()` govern discovery; the consuming owner
governs children it starts from the returned builders.

## Swift

With the `uniffi` feature the crate projects `FavaBuilder` (`FavaBuilder(store, cache, pool)`,
`routers`, `recentCheckCapacity`, `build`), `Fava` (`logIn`, `logOut`,
`currentPubkey`, `subscribe`, `publish`, `publication`, `publications`, `stopPublication`), `Filter`, the subscribe
and publish builders for Swift through `fava-uniffi`, and `swift/` holds the `@Held` and `@Live`
property wrappers. Swift calls are unlabeled (`Filter().kinds([1]).limit(50)`, `uniffi.toml`).
With the feature on, a Rust app sees none of it but the public module `fava::uniffi`, which
holds the three Swift-only types `fava-follows`' projection takes (`PublicKeyValues`,
`PublicKeyQuery`, `LiveCurrentPubkey`). A builder step returns a changed copy. A subscribe builder
is never started from Swift: its events reach Swift through `fava-feed`'s `Feed`, which takes it
unstarted. See [Swift bindings](../../docs/specs/swift-bindings.md).
