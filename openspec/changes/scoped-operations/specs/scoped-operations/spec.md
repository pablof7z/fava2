## Purpose

Provide one concise, composable way to select an operation's account, network acquisition, result visibility, and cache participation, while keeping shutdown ownership explicit and applying the same policy to every public path.

## ADDED Requirements

### Requirement: One scoped handle applies one policy to every operation
Fava SHALL expose a cloneable `FavaHandle` that carries a `Scope` and applies that scope to every operation performed through the handle. `Fava` SHALL perform ordinary operations with the default scope and SHALL create a `FavaHandle` through `scoped(scope)` or a concise modifier. The concise modifiers SHALL be:

- `account(account)`, selecting the account for the operation;
- `via(relays)`, contacting exactly those relays without restricting matching results to those sources;
- `only(relays)`, contacting exactly those relays and restricting matching results to those relay sources plus locally accepted events;
- `no_relays()`, initiating no relay work;
- `no_cache()`, neither reading nor writing the event cache; and
- `local_only()`, restricting matching results to locally accepted events.

Every modifier SHALL return the same `FavaHandle` type. Applying a modifier to an existing handle SHALL refine its scope using the same merge semantics as `scoped`; it SHALL NOT introduce a separate wrapper or a separate policy path. `scoped(Scope)` SHALL remain available for reusable and live scopes.

The default scope SHALL use the cache, use routing to choose relays, and admit matching events from any source. Its signing account SHALL be the current account at operation start. Its authentication account SHALL remain selected by the authentication policy unless an account is explicitly scoped.

#### Scenario: Concise account and relay selection
- **WHEN** Alice is current and the app calls `fava.account(bob).via([r1, r2]).publish(note)` for an unsigned note
- **THEN** the note is signed as Bob and sent to R1 and R2 only
- **AND** Alice remains the current account

#### Scenario: Concise and explicit scopes are equivalent
- **WHEN** one operation uses `fava.only(hosts).no_cache()` and another uses an equivalent `Scope` through `fava.scoped(scope)`
- **THEN** both operations use the same network, visibility, and cache policies

#### Scenario: Unscoped subscription
- **WHEN** the app calls `fava.subscribe(filters)`
- **THEN** the subscription opens from the cache, asks relays chosen by routing, and admits matching events from any source

### Requirement: Only Fava owns application shutdown
`Fava` SHALL be the unique application-lifecycle owner. It SHALL NOT implement `Clone`, and dropping it or explicitly shutting it down SHALL stop all application owners. `FavaHandle` SHALL implement `Clone`, SHALL NOT expose shutdown, and dropping it SHALL NOT stop or otherwise change the application.

`Fava` SHALL forward scoped operations explicitly. It SHALL NOT implement `Deref<Target = FavaHandle>`, so `fava.clone()` cannot silently produce a non-owning handle. A caller that wants a retained handle SHALL request one explicitly with `fava.scoped(Scope::new())` or a concise modifier.

#### Scenario: Dropping a temporary handle
- **WHEN** the app publishes through `fava.account(bob)` and that temporary handle is dropped
- **THEN** the application remains running and later operations through `fava` succeed

#### Scenario: Dropping the application owner
- **WHEN** routers retain cloned `FavaHandle` values and the app drops its `Fava`
- **THEN** every owner, relay connection, and router task is stopped
- **AND** operations through retained handles fail as closed

#### Scenario: Lifecycle ownership is visible in the type system
- **WHEN** code attempts to clone `Fava` or call shutdown through `FavaHandle`
- **THEN** that code does not compile

### Requirement: Scope composition is deterministic
A `Scope` SHALL represent partial settings. Composing an inner scope over an outer scope SHALL replace each policy axis explicitly set by the inner scope and inherit each unset axis from the outer scope. Network acquisition and result visibility SHALL be distinct policy axes with valid resolved states; they SHALL NOT be inferred from independent boolean combinations.

The public API SHALL NOT expose a bare `exclusive(bool)` modifier. Source restriction SHALL be expressed by `only(relays)` or `local_only()`. `no_relays()` SHALL change network acquisition without implicitly changing visibility, which permits `only(hosts).no_relays()` to read an offline, host-restricted view.

#### Scenario: A helper narrows network acquisition
- **WHEN** a helper receives a handle scoped to account Bob and applies `via([r])`
- **THEN** its operations use Bob and contact only R
- **AND** the caller's handle remains unchanged

#### Scenario: Offline source-restricted feed
- **WHEN** a handle scoped with `only(hosts)` is refined with `no_relays()`
- **THEN** it opens no relay work
- **AND** it admits cached or passively delivered matches whose source is in `hosts`, plus locally accepted matches

### Requirement: Long-lived operations follow live scope changes
A `FavaHandle` MAY be created from a live `Scope`. Every long-lived subscription or watch started through that handle SHALL follow revisions of the live scope. A revision SHALL update cache opening, source visibility, routing, relay work, and scoped authentication as applicable. Newly required relay work SHALL open before obsolete work closes when needed to avoid an avoidable gap.

One-shot operations, including publication, signing, counting, and explicit acceptance, SHALL use one coherent resolved scope snapshot taken when the operation starts.

#### Scenario: A live relay set changes
- **WHEN** a subscription's live scope changes from `via([r, s])` to `via([r, t])`
- **THEN** it opens required work on T and closes its work on S
- **AND** it continues its work on R

#### Scenario: A live visibility policy narrows
- **WHEN** a watch's live scope changes from unrestricted visibility to `only([r])`
- **THEN** it removes held events known only from disallowed sources
- **AND** it retains matching events received from R or accepted locally

#### Scenario: A live cache policy turns off
- **WHEN** a long-lived subscription changes from cache-using to cache-off
- **THEN** cache-derived rows that have no currently admitted non-cache delivery are removed
- **AND** the relay side provides a complete fresh replay for the cache-off opening

### Requirement: The scoped account controls signing and constrains authentication
An unsigned event SHALL be signed by the explicitly scoped account, or by the current account when no account is scoped. An already signed event SHALL retain its author and signature.

For relay authentication, an explicitly scoped account SHALL be passed to the authentication policy as the required account for work created by that scope. If no account is explicitly scoped, the authentication policy SHALL select the account according to the existing unscoped behavior; an unset scope SHALL NOT force the current signing account onto authentication.

#### Scenario: Signed publication is not rewritten
- **WHEN** an event signed by Alice is published through `fava.account(bob)`
- **THEN** it remains authored and signed by Alice

#### Scenario: Scoped read requires Bob
- **WHEN** a relay challenges work created through `fava.account(bob)`
- **THEN** the authentication policy receives Bob as the required account
- **AND** the connection authenticates as Bob only if the policy agrees

#### Scenario: Unscoped read preserves policy choice
- **WHEN** a relay challenges subscription work with no explicitly scoped account
- **THEN** the authentication policy chooses the account using the existing unscoped rules

### Requirement: Cache-off operations neither consume nor populate the cache
A cache-off subscription or watch SHALL open without cache results, SHALL NOT admit cache-writer pending batches as cache results, and SHALL NOT cause any event it alone acquires to be written to the cache. The rule SHALL include replaceable, addressable, and deletion events.

A cache-off relay request SHALL receive a complete replay from its requested relays, independent of any matching cache-using subscription that already exists. Physical relay work MAY be shared only when the shared wire can provide every joined logical request with the complete replay its cache policy requires. Otherwise, cache policy SHALL make the work incompatible and a fresh wire request SHALL open.

#### Scenario: Cache-off subscription starts after a cache-using subscription
- **WHEN** a cache-using subscription already has matching relay work and `fava.no_cache().via([r]).subscribe(filters)` starts
- **THEN** the new subscription starts without cached results
- **AND** it receives a complete relay replay from R rather than only events arriving after it joined

#### Scenario: Cache-off replacement remains transient
- **WHEN** only a cache-off operation receives a newer replaceable event or a deletion
- **THEN** matching live operations may observe the accepted delivery according to their visibility
- **AND** the event cache remains unchanged

### Requirement: No-relays prevents every scoped network acquisition path
An operation under `no_relays()` SHALL NOT consult routing, open a discovery request, open a direct request, perform a count, or send to a relay on behalf of that operation. Direct relay handles obtained from the scoped handle SHALL enforce the same restriction. A publication under `no_relays()` SHALL be accepted locally and have no relay destinations.

Network policy SHALL control acquisition, not global event admission. Therefore an unrestricted cache-using `no_relays()` subscription MAY receive a matching event passively when another scope acquires and accepts that event. `no_cache()` SHALL still prevent that subscription's own acquisition or acceptance path from persisting events, but SHALL NOT hide an already accepted matching delivery unless visibility excludes its source.

#### Scenario: Offline subscription receives passive ingress
- **WHEN** an unrestricted `no_relays()` subscription is running and another scope receives a matching event from R
- **THEN** the offline subscription may show that accepted event
- **AND** it opens no relay work of its own

#### Scenario: Scoped direct relay access is offline
- **WHEN** a helper obtains relay access through a `no_relays()` handle and attempts a REQ or send
- **THEN** the operation fails with the typed scoped-network-disabled error
- **AND** no connection is opened

#### Scenario: Offline publication
- **WHEN** the app publishes through `fava.no_relays()`
- **THEN** the event is accepted locally and sent nowhere

### Requirement: Via selects acquisition relays without restricting results
`via(relays)` SHALL replace routed network selection with exactly the supplied relay set. It SHALL bypass routers for that operation. It SHALL NOT restrict matching results by source.

For a subscription, `via([])` SHALL initiate no relay work while retaining the scope's cache and visibility behavior. For publication, an explicit empty destination set SHALL produce the existing empty-destinations error rather than silently becoming a local-only publication.

Direct relay access obtained from a `via(relays)` handle SHALL refuse REQs, counts, and sends to relays outside that set.

#### Scenario: Via one relay with unrestricted visibility
- **WHEN** a subscription uses `via([r])` and the cache contains a matching event received only from S
- **THEN** it asks R and no router
- **AND** it may show the cached event from S

#### Scenario: Direct access outside via set
- **WHEN** a helper obtains relay access from `fava.via([r])` and attempts work on S
- **THEN** the operation fails with the typed relay-outside-scope error
- **AND** S is not contacted

### Requirement: Only restricts acquisition and result visibility
`only(relays)` SHALL contact exactly the supplied relay set, bypass routing, and admit only matching events received from one of those relays or accepted locally. If the set changes, a long-lived operation SHALL add newly admitted matches and remove held events that are known only from removed sources.

`only([])` SHALL be equivalent to an explicit empty network set plus `local_only()` for reads. An explicit empty destination set SHALL retain the existing publication error.

`local_only()` SHALL restrict visibility to `Source::Local` but SHALL NOT by itself disable network acquisition. Callers that require both local visibility and no acquisition SHALL use `local_only().no_relays()`.

`Source::Local` SHALL mean an event accepted through the application's local acceptance or publication path. It SHALL NOT mean that the current account authored the event, and source restriction SHALL NOT be treated as an authorization boundary.

#### Scenario: Only one host
- **WHEN** a subscription uses `only([h])` and matches N1 received from H, N2 received only from S, and N3 accepted locally
- **THEN** it shows N1 and N3
- **AND** it does not show N2
- **AND** it contacts H only

#### Scenario: Locally accepted foreign-authored event
- **WHEN** an event authored by Alice is accepted through the local acceptance path and a `local_only()` subscription matches it
- **THEN** the subscription may show it regardless of the current account

### Requirement: Lower-level owners receive only the policy they own
The public `Scope` and `FavaHandle` SHALL be resolved at the facade or orchestration boundary into narrow owner inputs. A lower-level owner SHALL NOT receive the entire `Scope` merely to select one part of it.

In particular, the event store SHALL continue to query by filters and source selection, and the event-ingest cache sink SHALL receive cache-admission intent. Relay work SHALL receive only the resolved network, account, and cache compatibility data it enforces. This projection SHALL preserve a single public scoping vocabulary without turning `Scope` into an internal service locator.

#### Scenario: Event store query
- **WHEN** an `only([r])` subscription opens from the cache
- **THEN** orchestration maps the visibility policy to R plus `Source::Local`
- **AND** the event store receives that source selection rather than a `Scope`

#### Scenario: Cache admission
- **WHEN** a relay delivery is accepted for cache-off work
- **THEN** event ingest receives cache-admission intent for that delivery
- **AND** the cache store does not need to inspect the public `Scope`
