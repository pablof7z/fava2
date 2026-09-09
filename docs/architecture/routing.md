# Routing

Routing is pure calculation plus the read-only vocabulary for observing its retained result. A router receives one immutable read or publication request, declares ordinary typed queries, and calculates an attributed relay proposal from the ordered results supplied by its caller. The `fava-routing` crate owns this vocabulary, composition logic, `RouteState`, and `Route`; it owns no subscriptions, stores, tasks, timers, relay I/O, or writable route state.

## Public boundary

```rust
pub enum RouteRequest {
    Read(ReadRouteRequest),
    Publication(PublicationRouteRequest),
}

pub trait Router: Send + Sync + 'static {
    type Input: Send + Sync + 'static;

    fn reads(&self, request: &RouteRequest) -> Vec<Query<Self::Input>> {
        Vec::new()
    }
    fn choose(
        &self,
        request: &RouteRequest,
        results: &[QueryResult<Self::Input>],
    ) -> RouteContribution;
}
```

`RouteRequest::read` preserves the exact native filters and captured `nevent` relay hints. `RouteRequest::publication` preserves the fixed author, kind, complete tags, and normalized recipients. The same `reads` and `choose` operations handle both purposes.

The associated input type is not restricted to events. A router may declare a `Query<Event>`, `Query<String>`, or another ordinary typed projection. `choose` receives exactly one result for every declared query, in declaration order. The default `reads` implementation declares zero queries for both request variants. Failed, interrupted, pending, processed-empty, and accepted results remain in their declared slots.

`Routers::new().with(first).with(second)` forms a heterogeneous ordered configuration without requiring app-side type erasure or owner wiring. Type erasure exists only behind that configuration and the retained executor; router implementations remain fully typed.

## Contributions and selection

Each `RouterState` keeps three things together:

- its stable `RouterId`;
- the factual `RouteInputState` values for its ordered declared slots;
- its current `RouteContribution`.

A contribution is classified as `Ordinary` or `Fallback`. Its public outcome distinguishes a proposal, an accepted list with no applicable relay, no accepted list in processed responses, and unresolved discovery. An empty ordinary or fallback proposal set is `Unresolved`, never `Proposed`, while retaining its priority class. The `no_applicable_relay`, `not_seen_in_responses`, and `unresolved` constructors require that mode explicitly; none silently changes fallback to ordinary. Proposed destinations retain their relay and the canonical routing-owned `DestinationReason`; Publications durably stores that same enum with unchanged encoding.

`compose` operates request-wide. If any ordinary proposal exists, only ordinary proposals are selected. Otherwise fallback proposals are selected. Equal selected relays collapse into one `SelectedDestination` whose `DestinationAttribution` set retains every contributing router identity and reason. Suppressed fallback proposals remain inspectable on their contributor but never appear as selected.

Selection has no aggregate completion, settlement, success, or publication-retirement verdict. `SupportingWork::{Pending, Observed}` reports only whether current retained support still has unfinished initial work. A useful destination may coexist with pending or failed discovery.

## Factual support inspection

`RouteInputState` exposes the supporting query identity, ordered `SourceRecord` facts, and `ValueAssociation` values from accepted results. This is enough to inspect:

- each source kind and revision;
- pending versus processed initial response;
- acceptance failure, interruption, refusal, or unsupported input;
- accepted-record associations and their factual relay occurrences.

It deliberately does not expose or render arbitrary custom `T` values. The typed value is supplied only to the router that declared it. Accepted event associations remain public because they establish the factual records used by the built-in routers and by attribution-oriented applications.

EOSE means that one real initial response was processed. It is not proof of a relay's complete contents or global absence. An accepted NIP-65 list with no directionally applicable relay is `NoApplicableRelay`; no accepted list in successfully processed responses is `NotSeenInResponses`; unfinished or failed acquisition remains `Unresolved` with the exact source facts intact.

## Retained execution

Subscriptions owns retained route execution. For each route it:

1. asks every configured router for its typed queries;
2. uses `declared_event_sources` / `declares_routed_source` to inspect only statically declared leaves and rejects their `EventSource::Routed` support before opening anything;
3. executes explicit or local-only support through the same query executor used by ordinary `Subscriptions::subscribe`;
4. separately checks every concrete event request produced during evaluation, including `query_map` branches and later live changes, and prevents routed support from acquiring demand;
5. retains the handles, captures complete result levels, invokes pure `choose`, and discards the calculation if any captured level advanced;
6. composes and publishes one complete revision through the common `fava_live::Live<RouteState>` primitive.

The original query identity survives private value erasure, so an app subscription and router support for the same `Query<T>` share one executor; either attachment order projects the executor's already-published complete level without reevaluating its callback or rereading the store. App attachment or final detachment changes routed demand and its public source level from those retained request facts, never by reevaluating the query. Dropping a view does not cancel work retained elsewhere. Replacement invalidates in-flight work before declaring the next request, prepares the complete new generation before publishing it, and observations from obsolete generations or advanced captured inputs cannot overwrite the current route. Shutting down the Subscriptions owner synchronously closes route and typed subscription views even if an app still retains them; those views do not keep execution alive, closure does not wait for an observation task or runtime, and closed-node projection release does not reacquire query evaluation. Input and owner observer tasks use the same close-aware registration rule as routes: close drains an already-registered handle, while a handle created after close wins is rejected and aborted outside its slot lock. A route that finishes construction after shutdown began is closed instead of being appended to the already-drained registry, and extracted router/work/task values are destroyed only after their owner locks are released.

`SubscriptionSource::route()` returns the retained public view for the exact routed event leaf. `fava_routing::Route::snapshot()` reads its current complete state and `Route::live()` creates an independent observation cursor. Subscriptions alone constructs, replaces, and closes that view. Direct publication routing returns the same `Route` to Publications, which consumes only selected relay/reason facts into its existing durable acquisition boundary.

## Explicit selection

`EventSource::From` and `EventSource::OnlyFrom` never create a route. Explicit publication destinations likewise bypass router invocation. This bypass does not loosen Fava's app validation: explicitly publishing to an empty relay set returns `PublishError::EmptyDestinations` before Publications accepts the intent.

## Built-in routers

- `AppRelays` contributes configured ordinary destinations and declares no support.
- `RelayHints` combines configured hints, read reference hints, publication tag hints, and accepted-record occurrences from local support.
- `Outbox` declares explicit/local-only kind-10002 queries and applies NIP-65 write direction to authors and read direction to publication recipients.
- `Fallback` contributes only when request-wide ordinary proposals are empty.

Indexer relays are support sources, not destinations merely because they were queried. Publications keeps every destination it durably acquired: if fallback is selected while support is pending and an ordinary choice appears later, the current route suppresses fallback while the publication ledger retains both acquired destinations and their existing delivery history.

## Ownership summary

| Home | Defined truth |
|---|---|
| `fava-queries` | `Query<T>`, `QueryResult<T>`, values, source records, associations |
| `fava-routing` | requests, router contract, contributions, attribution, pure composition, `RouteState`, read-only `Route` |
| `fava-subscriptions` | supporting handles, shared query nodes, retained recomputation, route mutation, revisions and closure |
| `fava-publications` | durable accepted intent, acquired destinations, materialization and delivery policy |
| `fava-relays` | connections, protocol attempts and wire work |

There is no compatibility routing vocabulary in Subscriptions and no executable `Routing` owner.
