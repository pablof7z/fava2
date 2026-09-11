## Why

A subscription today is a typed query tree (`Query<T>`) that fava re-evaluates from scratch against the whole event store on every change, then reports internal steps (source records, initial-response outcomes, pending projections) instead of what arrived. There is no relay object: `fava-relays` takes a URL on every call, connection demand exists only as a side effect of a REQ or send, and a relay's `NOTICE` is not understood at all — it breaks the connection (`crates/fava-relays/src/autonomous.rs:169`, `fava-transport-websocket/src/lib.rs:147-150`). An app should be able to say "give me these events", get the ones it has, then everything that arrives or goes away, while the app's own crates turn events into their own types in ordinary code.

## What Changes

- **BREAKING** `fava-relays` is split:
  - `fava-relay-pools` receives connectivity demand. `RelayPool::relay(url)` returns a `Relay`; holding it, or anything made from it, keeps that relay connected.
  - `fava-relay` is one relay, with the NIP-01 verbs on the handle:
    - `relay.req(filters)` streams what the relay sends: each event (stored in the cache first), `EOSE`, `CLOSED` with its message.
    - `relay.search(text, filters)` is a REQ with the NIP-50 `search` field.
    - `relay.count(filters)` answers NIP-45 `COUNT`.
    - `relay.send(event)` settles only on the relay's `OK`: accepted or refused with its message. After a dropped connection or no answer, it writes the event again.
    - `relay.nip11()` gives the relay's document.
    - `relay.notices()` streams `NOTICE` messages.
    - `relay.connected()` says whether the relay is connected.
  - `Relays::read/send/document` and their phase, attempt and history states are removed. `Fava::relay_read`, `relay_send` and `relay_document` are replaced by `fava.relays()`.
- **BREAKING** `fava-events` gains `events.watch(filters)`: the stored matches, then each match stored or removed afterwards. Removal covers deletion, expiry and replacement.
- **BREAKING** `fava.subscribe(filters)` returns a `Subscription`:
  - It streams items: an event (signed, or one of your publications not yet signed), a removed event id, a relay's EOSE, or a relay's CLOSED message.
  - Its current results can be read at any time.
  - Its events come from the cache and from your unsigned publications. Routing and REQs bring events into the cache.
  - Filter set fields (`ids`, `authors`, `kinds`, tags) and the extra relays can be live sets. When one changes, the subscription follows. An empty live set matches nothing.
  - A changed request gets a fresh route. REQs the new route doesn't need are closed, and a growing request doesn't fetch again what a relay already sent.
- **BREAKING** `fava-queries` is deleted: `Query<T>` and its combinators, `QueryResult`, source records, relay-document leaves. Turning events into other types is ordinary code: `subscription.live().map(..)`, or `subscription.flat_map(..)` per event.
- `fava-live` gains derived values: `map`, `zip`, `all` and `fixed`.
  - A derived value is computed when read and kept until an input changes.
  - A signal only says "changed, read again", so a value read after a change never combines an old input with a new one.
- **BREAKING** `fava-follows` and `fava-simple-groups` return live values built from subscriptions instead of queries. `state_of` reads the host's key from `relay.nip11()`.
- Publishing fixes `created_at` when the input has none. An unsigned publication therefore has its event id before signing, keeps it when signed, and appears in matching subscriptions at once.
- Routers use the cache watch and relay handles instead of queries.
- `openspec/changes/unify-query-routing-lifecycle` (0/26 tasks, makes `Query<T>` the shared vocabulary) is superseded. `simplify-states` keeps only the signing-request and publication-state work, which builds on this change.

## Capabilities

### New Capabilities

- `relay-access`: the relay pool as connectivity demand, and the relay handle's `req`, `search`, `count`, `send`, `nip11`, `notices` and `connected`.
- `event-subscriptions`: cache watches, `fava.subscribe` streams and results, live filter fields, unsigned publications in results, and routing when the request changes.
- `derived-values`: live values derived from other live values, computed on read and never mixing old and new inputs.

### Modified Capabilities

None: `openspec/specs/` holds no main specifications.

## Impact

- **Crates:**
  - `fava-relays` becomes `fava-relay` plus `fava-relay-pools`.
  - `fava-queries` is deleted.
  - `fava-subscriptions` is rewritten (2,292 lines today).
  - Also changed: `fava-events` (watch), `fava-live` (derived values), `fava-publications` (`created_at` at publish, unsigned publications, sends through the pool), `fava-routing` (takes `RoutedRead` from queries), `fava-router-outbox`, `fava-router-hints`, `fava-follows`, `fava-simple-groups`, `fava`, `fava-transport-websocket`, and `fava-event-store-redb` tests.
- **Transport frames:** `NOTICE`, `COUNT` requests and `COUNT` answers are added to fava's inbound and outbound frames.
- **Examples:** `events-lifecycle`, `publication-progress`, `publish-as-account`, `reactive-feed`, `relay-auth`, `relay-query-routing-explorer`, `replaceable-update` and `simple-groups`.
- **Docs:** `docs/architecture/API.md`, `README.md`, `events.md`, `relays.md`, `resource-demand.md`, `routing.md`, `subscriptions.md` and `nip29.md`. `queries.md` is removed.
- **Build:** Cargo, Bazel, `//:all` and `tools/check-build-parity.sh`.
- The standalone `spikes/` workspaces are not built by the workspace or `//:all` and are left unchanged.
