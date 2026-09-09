## Purpose

provide one inert typed query language and an accepted-result view that ordinary subscriptions and pure routers share without exposing draft publications or a separate query executor.

## ADDED Requirements

### Requirement: One inert typed language

apps, routers and protocol helpers SHALL describe queries through one typed language. constructing or cloning a description SHALL not start subscriptions, routing, network operations or tasks, and SHALL not require a running executor. callers SHALL not register projections or construct a separate selection/template/value schema.

#### Scenario: Construction outside a runtime
- **WHEN** a caller constructs a typed query containing fixed and live inputs without an executor
- **THEN** construction succeeds without acquiring or evaluating its inputs

#### Scenario: Helper composition
- **WHEN** a protocol helper returns a typed query
- **THEN** an app and a router can compose that same query without translating it into another public query language

### Requirement: Fixed and reactive constraints

fixed keys SHALL mean those authors, not their follows. author-producing inputs SHALL union and deduplicate their keys. an explicitly empty constraint or absent selected identity SHALL contribute no matches for its branch, never become an omitted unrestricted constraint. nested queries SHALL preserve their independent captured source choices.

#### Scenario: Mixed author inputs
- **WHEN** direct keys and a followed-author query contribute the same key
- **THEN** the author constraint contains that key once and the direct-key branch starts no follows lookup

#### Scenario: Missing identity
- **WHEN** the selected identity disappears while another fixed author branch remains
- **THEN** only the identity-dependent branch becomes empty

#### Scenario: Independent nested sources
- **WHEN** an outer query uses different sources from a nested query
- **THEN** neither construction nor execution rewrites the nested query's source choices

### Requirement: Typed transformations preserve associations

transformations SHALL operate on their typed values and preserve the contributing input/source associations. event interpretation SHALL receive accepted events, never unsigned drafts. zero/one and zero/many transformations SHALL retain those cardinalities without requiring arbitrary output types to be comparable or serializable.

#### Scenario: Rejected transformation output
- **WHEN** a transformation produces no value for an accepted event
- **THEN** that event produces no transformed value and no draft is fabricated as a replacement

#### Scenario: Multiple outputs
- **WHEN** one accepted event produces several typed values
- **THEN** each value remains associated with that accepted event and its source

### Requirement: Stable description and callback identity

cloning a query or callback SHALL preserve its identity for execution sharing. independently created callbacks SHALL not be required to have semantic equality. changing a live input SHALL not change the identity of its retained description.

#### Scenario: Live input changes
- **WHEN** a retained query's author input changes
- **THEN** its current execution updates without manufacturing a new identity for the query itself

### Requirement: Accepted results preserve factual source outcomes

`QueryResult<T>` SHALL contain typed values, their associations and factual source outcomes from ordinary execution, excluding pending publications. failed or unfinished reads SHALL remain distinguishable from successful empty responses. processed initial responses and subsequent interruptions SHALL not overwrite one another's meaning.

#### Scenario: Failure is not emptiness
- **WHEN** a source refuses a read or local acceptance fails before its response is processed
- **THEN** an empty values collection still reports that failure rather than a successful empty answer

#### Scenario: Initial response followed by disconnection
- **WHEN** a relay's initial response was processed and its connection later stops
- **THEN** the result preserves both the completed initial response and the later interruption

#### Scenario: No invented event provenance
- **WHEN** a value came from a caller-controlled live input or a relay document
- **THEN** its association identifies that input rather than inventing an accepted event or received-relay occurrence

### Requirement: Same execution for apps and routers

pure calculations SHALL receive accepted results from the ordinary retained query execution. there SHALL be no router-only reader, store copy or projection registration path. a declared result slot SHALL remain present while its query is unfinished or failed.

#### Scenario: Correlated supporting results
- **WHEN** a router declares several ordered queries and one source fails
- **THEN** it receives a corresponding result slot for each query, including the failed query, without indices shifting

### Requirement: Existing pending behavior is not silently removed

the migration SHALL preserve the existing subscription snapshot's pending behavior while using its accepted portion for the new result view. pending publications SHALL not become typed transformation inputs or routing discoveries. this change SHALL not select the final mixed pending-result presentation or new pending source policy.

#### Scenario: Ordinary subscription retains pending observation
- **WHEN** an existing subscription would expose a pending publication before this migration
- **THEN** migration to the typed description does not erase that pending observation merely because a router consumes only the accepted portion

### Requirement: Native filter contents remain honest

descriptions SHALL preserve supplied native filter fields. unsupported execution SHALL report its limitation rather than discard a constraint or return an unfiltered answer. this change SHALL not claim new search support or redefine valid protocol filters as invalid based on old constructor guards.

#### Scenario: Unsupported search execution
- **WHEN** a description contains search that the selected execution path does not support
- **THEN** execution reports the unsupported operation rather than behaving as if no search constraint were present

### Requirement: Retained query observation

query handles SHALL use independent live observation of the same retained registration. concurrent identical subscriptions SHALL register and initialize one node without holding the registry lock across store work or callbacks. views SHALL not start duplicate work. execution SHALL capture coherent live-input levels and reject a result when a captured Events, relay/routing, or live-input level advanced before its publication check. final public-owner shutdown SHALL leave the retained in-memory level readable without retained views or snapshots keeping execution, store, or configured-routing resources alive.

#### Scenario: Two live views
- **WHEN** two live views are attached to one retained query and the original handle is dropped
- **THEN** the same work remains retained by those views, not two new query executions

#### Scenario: Initial relay source level
- **WHEN** opening a new relay query advances the relay revision while installing its demand
- **THEN** the returned immediate snapshot contains the coherent pending source fact rather than the empty constructor default or a fabricated successful-empty response

### Requirement: Single public construction vocabulary after migration

migrated consumers SHALL use the new query language directly. removed construction types and methods SHALL not remain as compatibility re-exports or aliases, and routing types SHALL not become part of the query language to preserve an old dependency cycle.

#### Scenario: Protocol consumer migration
- **WHEN** a protocol package is built after migration
- **THEN** it constructs the same typed queries available to apps rather than relying on the removed template or value-schema API
