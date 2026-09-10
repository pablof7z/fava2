# Subscriptions

`fava-subscriptions` is the ordinary retained executor for
`fava_queries::Query<T>`. It has no second reader or alternate public query DSL.

This page describes the demand-owned implementation in `04df027`.
The [milestone plan](resource-demand-plan.md#final-integrated-acceptance) records
stable acceptance evidence and the separate remaining policy decision.

## Opening and retention

```rust
let handle: Subscription<Event> = subscriptions.subscribe(query)?;
let current: Arc<SubscriptionState<Event>> = handle.snapshot();
let mut live: Live<SubscriptionState<Event>> = handle.live();
live.changed().await?;
```

`snapshot()` is a nonblocking complete level. Each `live()` call has an
independent cursor over the same registration; it does not start duplicate
work. A live view can retain the registration after the original handle is
dropped. Once all handles and views are gone, query tasks, store dependencies,
relay reads, routes, and documents are released. Already retained snapshots
remain readable. Dropping the final public `Subscriptions` owner is a stronger
boundary: it closes every retained view and releases executor, store, relay,
and configured-routing ownership even when views and snapshots remain held.
Typed-view closure is synchronous during owner shutdown and does not require a
forwarding task or runtime to run afterward. Releasing a projection from that
closed path does not reacquire the node's evaluation lock. Input and owner
observer tasks register atomically against closure: close either drains an
installed handle or causes the late handle to be rejected and aborted outside
the task-slot lock.

Execution observes Events revisions, captured live-input revisions, pending
publication revisions, relay operations, relay documents, and retained support
changes.
Each live input is captured as one coherent value/revision/closure level.
Logical evaluation and resource acquisition have distinct local transitions:

```text
Node::derive                  query + current Events/input facts -> results/requests
NodeTransition                validate and admit desired work + generation
Node::run_admitted             one runner prepares routes outside transition locks
                              -> install current demand; retire old handles
RouteTransition               reserve/commit/close retained route generations
RelayLevels::reconcile         retained narrow RelayRead claims -> fava-relays
```

Store reads, query/router callbacks, task launch, notifications and retired
payload destruction happen outside transition locks. Existing demand remains
retained during preparation; superseded work cannot install a newer owner's
level. Admitted demand has its own lifetime even if its result projection is
later rejected. These are local generation checks, not a cross-owner transaction.

Supporting acquisition changes relay state itself. Its authorizing relay inputs
are checked before admission; result projection checks the resulting relay level
instead of repeatedly invalidating its own acquisition. Stale derivations retry
without relying on a later external wake, including when a newly discovered live
input advanced before its watcher existed. Initial subscription returns the
first coherent published level, not a constructor default.

## Accepted and pending views

`SubscriptionState<T>::accepted()` is the immutable `QueryResult<T>` produced
by normal query evaluation. `accepted().values()` is the single result path;
event associations retain factual accepted records when callers need their
occurrences.

The existing pending-publication projection remains publicly observable through
`SubscriptionState::pending()`, returning its existing borrowed slice rather
than a new result container. Unsigned drafts never enter typed callbacks or
router inputs. Its matching and accepted-publication bookkeeping stay private;
this preserves observation without selecting a final mixed-result design.

## Sources and acquisition

Each materialized event leaf has one internal `EventRequest`. Subscriptions
queries the Events-owned current snapshot and derives relay demand from the
leaf's captured `EventSource`:

- `Routed` retains one live Route with accumulated selected relay/filter fragments;
- `From` opens exact relay reads and permits all accepted local matches;
- `OnlyFrom` opens the same exact reads and requires a qualifying occurrence.

An empty dynamic author constraint materializes no event request. Unsupported
native constraints produce an explicit `SourceFailure` and no broadened local
or relay read.

`SubscriptionState::sources()` exposes the exact active `fava_routing::Route` and current
relay levels for each event leaf. `SubscriptionSource::route()` upgrades a weak
registration to a retained public view; a stored snapshot alone cannot retain
routing work. The view provides `snapshot()` and independent `live()` cursors
over the complete `fava_routing::RouteState`. `Route` is routing's read-only
vocabulary; Subscriptions alone owns its execution, replacement, and closure.
Factual accepted-result history is in `accepted().sources()`: processed EOSE is
not overwritten by later interruption, local acceptance failure is not empty
success, and a relay refusal is not unfinished work.

Relay consumers and physical providers are separate. The retained consumer's
narrow requirement remains valid when its provider covers Alice/Bob. Processed
initial-response facts name the provider and its filters; attaching Alice to an
already-processed Alice/Carol provider does not invent a new Alice response.
Relays alone groups pending filters, assigns physical REQ identity and owns
connections. Query results retain shared event payload references and their own
membership/source metadata, not independent copies of accepted event truth.

Consumer identity includes the owning logical execution as well as the leaf,
relay and filter. Distinct executions containing the same leaf cannot shadow
one another with an old terminal handle. Equal descriptions sharing one `Node`
remain one execution; physical sharing is decided independently by Relays.

`shutdown()` synchronously closes admission and views. Await its returned
non-borrowing future to prove owned task/future destruction, not merely requested
cancellation. Closed views and immutable snapshots remain readable without
retaining execution dependencies.

## Routing inputs

Each `Router` declares an ordered `Vec<Query<Router::Input>>`; the default
`reads` implementation declares none for both request variants. Subscriptions
validates captured sources first, then uses the same identity-keyed executor as
ordinary `subscribe`. The router receives an ordered `&[QueryResult<Router::Input>]`,
including failed, unfinished, and successfully processed-empty slots. Equal
descriptions share the ordinary query node, including one query held by both an
app subscription and a router. Subscriptions retains handles, assigns route
revisions, rejects calculations whose captured input levels advanced, discards
obsolete request generations, and closes all route views at owner shutdown.

Supporting event leaves must use `From` or `OnlyFrom`, including explicit empty
`From([])` for local-only acquisition. Any captured `Routed` source rejects the
whole route before a support query opens. Concrete routed requests generated by
`query_map` or a later live input also reject the route and are filtered before
support-owned demand acquisition. Public `RouteInputState` inspection
retains each slot's query id, source facts and revisions, and accepted-record
associations without exposing arbitrary typed values.

## Does not own

- accepted event truth or relay occurrences;
- publication state or signing;
- relay connection state;
- router policy;
- protocol-specific execution;
- public `Scope`, pending-result, or session decisions.
