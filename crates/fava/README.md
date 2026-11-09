# fava

`fava` is the Nostr SDK entry point for signing, publishing, queries and live subscriptions.
Operations run through `Fava`; the relay settings of one operation are chained on its builder.

## How it works

`Fava` combines relay connections, routing, publication, event processing and subscriptions. Relay
arrivals and publication updates enter one event input; queries and live subscriptions select from
its results. `query`, `subscribe` and `publish` return builders that carry the operation's relay
settings and, for `subscribe` and `publish`, the session it runs as; the operation resolves them
when it starts. There are no app-wide relay settings: relays an app always wants are an `AppRouter`
router (`fava-router-app`) listed in `Fava::new`, and `fava.router::<AppRouter>()` hands back
the installed router as a handle.

## Construct the SDK

`Fava::new(publication_store, event_cache, pool, routers)` takes four application-supplied
arguments and does all the setup before it returns:

- `PublicationStore` persists publication intent: event, publishing session, destinations and answers.
- `Arc<dyn EventCache>` supplies stored events and accepts interpreted event changes.
- `FavaRelayPoolsBuilder` (`FavaRelayPools::builder(transport)`, from `fava-relay-pools`) holds the
  `Arc<dyn Transport>` that supplies relay connections and relay-information documents.
- The routers, in the order they run: any `IntoIterator<Item = PreparedRouter>`. `[]` routes
  nothing; only explicit relays and the cache serve.

```rust,ignore
let fava = Fava::new(
    store,
    cache,
    FavaRelayPools::builder(transport),
    [AppRouter::build([app_relay]), OutboxRouter::build([indexer]), FallbackRouter::build()],
)?;
```

A relay waits 5 ms after the first new subscription for others to join it before it writes the
REQ. The pool builder sets that wait at setup:

```rust,ignore
let pool = FavaRelayPools::builder(transport).req_debounce(Duration::from_secs(60));
```

A router crate's `build` returns a `PreparedRouter`. An app's own router is
`PreparedRouter::new(|fava: &Fava| MyRouter::new(fava))`; the closure runs once for each `Fava` the
value is listed for (the value is `Clone`: a recipe, not a router), in list order, before the
routers are installed, so `fava.router::<R>()` returns `None` inside it. A router that
took a `Fava` clone there keeps the default recent-check memory that `with_recent_check_capacity`
does not reach.

Construction loads retained publications silently, connects their event and stop callbacks,
completes the pool, builds and installs the routers, then starts delivery of the restored and new
publications. Stored events come from the supplied cache. Nobody is logged in yet: a restored
unsigned publication waits, saved and unsigned, with `SignError::SignerUnavailable(pubkey)`, until
`log_in` provides its author's signer.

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
cache.count();                        // events stored: the cache passed to Fava::new
fava.subscriptions_open();            // subscriptions the app opened and has not stopped or dropped
let relays = fava.pool().relays().snapshot();
relays.len();                         // known relays: every relay the pool created
relays.values()
    .filter(|relay| *relay.connection().snapshot() == Connection::Connected)
    .count();                         // connections
relays.values()
    .map(|relay| relay.subscriptions().snapshot().len())
    .sum::<usize>();                  // subscriptions as REQs on the wire
```

`router::<R>()` returns `Some` clone of the first installed router of type `R` (`R: Router +
Clone`), so the app keeps no handle of its own. The built-in routers' clones share one relay list,
so a change through the returned handle reaches the installed router. It returns `None` when no
router of type `R` is installed.

```rust,ignore
fava.router::<AppRouter>().unwrap().add(url);       // reaches open subscriptions
fava.router::<FallbackRouter>().unwrap().set([a, b]);
```

```rust,ignore
let relay = fava.pool().relay(url);
```

## Choose an operation's relays and session

Relay settings are chained on the builder of `subscribe` and `publish`:

- `.on_relays([..])` adds relays to the destinations routers choose;
- `.only_on_relays([..])` uses only those relays: routers are not consulted, and reads admit only
  events one of them accepted or returned. When it is set, `.on_relays` is ignored, in either order;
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
let events = fava.query(&filter).only_on_relays([relay1]).get();
```

## Sign an event

`Fava::sign(draft)` takes an `EventBuilder`, or an `Event` or `&Event`, and returns a future
yielding the event finalized as the logged-in session's signer and signed. What the draft keeps and
replaces is the `Signer::sign` contract of `fava-signer`. The session alone chooses the signer: an
`Event` or `&Event` is re-signed as that signer whoever authored it, and a builder with an explicit
`pubkey` keeps it for the signer to accept or refuse. Nobody logged in, or a read-only session,
fails with `SignError::NoSigner`. To sign as another signer, call that signer's `Signer::sign`.
`fava::Draft` is the event builder's setter trait: import it to call `kind`, `set_content`, `tag`
and the other setters.

```rust,ignore
fava.log_in(signer);
let event = fava.sign(EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello")).await?;
println!("{} signed {}", event.pubkey, event.id);
```

A signer that cannot answer right now (a remote signer that is offline) keeps the future pending
and owns that waiting; `Err` is its final refusal. A later log-in cannot retarget the event. The
future returns one result; dropping it abandons the request.

## Encrypt and decrypt

```rust,ignore
let fava = Fava::new(publications, cache, pool, routers)?
    .with_encryption_store(FsEncryptionStore::new(app_dir.join("decrypted"))); // optional

let dm = EventBuilder::new().kind(4).tag_pubkey(bob).set_content(Encrypted::to(bob, "hi"));
fava.publish(dm.encrypt(&fava).await?).start()?; // NIP-44 from the logged-in key

let Decrypted { event, plaintext } = fava.decrypt(&received).await?;
let ciphertext = fava.encrypt(bob, "raw text").await?;
```

- `fava.decrypt(&event)` returns the event, untouched, with its plaintext. The other party is the
  author, or, for an event the logged-in key wrote, the `p` tag it was sent to (its own key for a
  list or setting). The encryption store answers first; on a miss the logged-in signer decrypts
  NIP-04 or NIP-44 and the store records it. Empty content is empty plaintext.
- `fava.encrypt(peer, plaintext)` and `draft.encrypt(&fava)` encrypt with NIP-44 from the logged-in
  signer and record the plaintext in the store.
- Without a store every decryption asks the signer. With one, a payload decrypted before reads
  without a signer, a read-only session included.
- Nobody logged in fails with `EncryptionError::NoSigner`, as does a read-only session that needs
  the signer. Publishing a draft whose content waits for `encrypt` fails with
  `PublishError::Build(BuildError::Unencrypted)`.

## Publish an event

`publish(draft)` returns a `PublishBuilder`; nothing happens until its `.start()`, which admits it
and returns its `PublicationId`. The draft is an `EventBuilder` or a draft type that converts into
one, such as `fava-profile`'s `Profile`, `fava-follows`' `FollowList` or `fava-nip51`'s `List`; `.start()` finalizes it as the
session's key (a `pubkey` set on the draft wins), and a draft with no kind fails with
`PublishError::Build`. An `Event` or `Arc<Event>` is published as it is instead (`fava::Publishable`),
which is how you republish someone else's event or one you signed with `fava.sign`. A new event from an existing one is
`fava.publish(EventBuilder::from(&event))`.

An event with an absent signature is admitted when the session's signer is its author
(`PublishError::NoSigner` and `PublishError::SignerMismatch` otherwise); the event is retained and
signed with that signer before relay delivery. Signing adds the signature; id, author, creation
time, kind, tags and content stay as published. A signed event is published as the session
whoever authored it.

```rust,ignore
fava.log_in(signer);
let publication = fava.publish(EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello")).start()?;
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

`stop_publication(id)` stops remaining delivery and leaves the receipt readable:

```rust,ignore
fava.stop_publication(id)?;
assert!(fava.publication(id).unwrap().snapshot().record.stopped);
```

## Query and subscribe

`query(filters).get()` performs a one-shot stored selection and returns `Vec<Arc<Event>>`.
`subscribe(filters)` describes a live observation combined with its relay demand; nothing
takes effect until `.start()`. Both select from the event cache; new publications enter that cache
through the same event-processing path as relay arrivals.

```rust,ignore
let filter = Filter::new().kinds(KIND_TEXT_NOTE).limit(20);
for event in fava.query(&filter).get() {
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
`Fava::with_recent_check_capacity`) and are lost on restart.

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
  `.authors((fava.current_pubkey(), pablo))`, `.authors([follows(&fava, a), follows(&fava, b)])`.
  An empty set is `BTreeSet::new()`.
- **Difference and intersection.** `a.without(b)` and `a.intersect(b)` take `b` as a field does,
  under the same inherited settings; settings chained on the result apply to every part that sets
  none: `follows(&fava, me).without(mutes(&fava, me))`.
- **One instant.** Where two or more inputs that can change meet (a filter's fields, an operation's
  filters, the parts of a `without`), the read waits until every query under it has read the same
  inputs. After a switch of the logged-in account, `follows(&fava, me).without(mutes(&fava, me))`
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
  makes `live()` a list of `(value, Seen)` in that order. `Seen` holds `events` (how many selected
  events name the value), `newest` and `oldest` (their `created_at`); removing a naming event moves
  the numbers and the order. `set()` is the set, which changes only when the set does: put it in a
  filter field, and order the field's events by the list.

  ```rust,ignore
  let reposted = fava
      .subscribe(Filter::new().kinds(6).authors(follows(&fava, me)))
      .flat_map(event_ids)
      .sorted(By::Count)
      .start();
  let feed = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).ids(reposted.set())).start();
  for (id, seen) in reposted.live().snapshot().iter() {
      // seen.events reposts of `id`, last at seen.newest
  }
  ```
- **Queries.** `fava.query(&filter).get()` reads a nested field once with no relay work; it needs a
  Tokio runtime.

Protocol crates spell common cases as functions that return a `LiveQuery`, such as
`fava.follows(authors)` (`fava_follows::FavaFollows`), which hang off `Fava` as extension traits
in the owning crate.

## Swift

With the `uniffi` feature the crate projects `Fava` (construction, `logIn`, `logOut`,
`currentPubkey`, `subscribe`, `publish`, `publication`, `stopPublication`), `Filter`, the subscribe
and publish builders for Swift through `fava-uniffi`, and `swift/` holds the `@Held` and `@Live`
property wrappers. Swift calls are unlabeled (`Filter().kinds([1]).limit(50)`, `uniffi.toml`).
With the feature on, a Rust app sees none of it but the public module `fava::uniffi`, which
holds the three Swift-only types `fava-follows`' projection takes (`PublicKeyValues`,
`PublicKeyQuery`, `LiveCurrentPubkey`). A builder step returns a changed copy. A subscribe builder
is never started from Swift: its events reach Swift through `fava-feed`'s `Feed`, which takes it
unstarted. See [Swift bindings](../../docs/specs/swift-bindings.md).
