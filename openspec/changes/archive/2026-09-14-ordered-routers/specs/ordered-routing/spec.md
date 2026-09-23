## Purpose

Choose relays for reads and publications through an ordered list of app-chosen routers that see whole requests, answer from what they already know, and grow a shared route without the caller knowing which routers exist.

## ADDED Requirements

### Requirement: The app lists its routers, in order, when it builds Fava
The app SHALL supply its routers as an ordered list while building `Fava`. Routers SHALL be created with ordinary access to the `Fava` being built and SHALL use only fava's public API. The app SHALL NOT fetch an owner in order to hand it to a router, and fava SHALL NOT expose any API that exists only for routers. A `Fava` built without routers SHALL route nothing while explicit-relay publishing and cache reads keep working.

#### Scenario: Building Fava with routers
- **WHEN** an app builds `Fava` with a relay-hints router, an outbox router and a fallback router
- **THEN** each router is created with access to that `Fava` and no owner is passed by the app
- **AND** the routers run in the order the app listed them

### Requirement: Routers receive the whole request untouched
Every router SHALL receive the request exactly as made: the complete filters and event references of a read, or the event (author, kind, tags, content) of a publication. Routing SHALL NOT split a request per author or per role before routers see it. Publication recipients SHALL be the event's `p` tags.

#### Scenario: A read with ten authors
- **WHEN** an app subscribes with routing to one filter naming ten authors
- **THEN** every router receives that single filter with all ten authors

### Requirement: Routers answer from memory and announce what they learn
When asked, a router SHALL answer at once from what it already knows, without waiting on network or disk. When it learns something that could change its answer, it SHALL signal, and routing SHALL ask again. The first answer SHALL be available when the route is created.

#### Scenario: Offline publish
- **WHEN** an app publishes while offline and the author's relay list is not cached
- **THEN** the route immediately lists every relay the routers knew from memory, including fallback relays for the uncovered author
- **AND** when the network returns and the author's list arrives, the author's relays are added

### Requirement: Each router sees what earlier routers picked
Routing SHALL ask routers in the app's order within one pass and SHALL give each router the destinations picked by the routers before it in that pass. A fallback SHALL be an ordinary router placed last; routing SHALL have no fallback role.

#### Scenario: Fallback covers only what is uncovered
- **WHEN** Alice replies to Bob, the outbox router knows Bob's read relay but not Alice's relays, and a fallback router is last
- **THEN** the route contains Bob's read relay and the fallback relay covering Alice
- **AND** once Alice's relays are known, the next pass gives the fallback router nothing to cover

### Requirement: Destinations state the pubkeys they cover
Each picked destination SHALL state the pubkeys it covers — authors for reads, the author or `p`-tagged recipients for publications — or state that it covers no one specific. A destination covering no one SHALL still be included, and SHALL NOT count as covering any pubkey.

#### Scenario: App relays and fallback together
- **WHEN** app relays are listed before the fallback router and no router covers Alice
- **THEN** the route includes the app relays and the fallback relay covering Alice

### Requirement: A route only grows while it is held
Routing SHALL add each newly picked destination to the route and SHALL NOT remove a destination while the route is held, even if a later pass would not pick it. Routing SHALL NOT split requests, cap relays or treat reads and publications differently; those choices belong to routers. Relays picked for a read SHALL carry the filters to send there.

#### Scenario: Fallback stays after real relays arrive
- **WHEN** a fallback relay was added for Alice and Alice's own relays are later picked
- **THEN** Alice's relays are added and the fallback relay remains in the route

### Requirement: Callers see relays, not routers
Readers of a route SHALL see relays and, for reads, the filters for each relay. They SHALL NOT see router identities, the number of routers, coverage, fallback status or reasons. Publications SHALL store only relay URLs. Installing a different router SHALL require no change in the publication or subscription owners.

#### Scenario: A custom router is added
- **WHEN** an app adds its own router to the list
- **THEN** publications and routed reads use its relays without any change to how they read routes or store destinations

### Requirement: The outbox router picks relays from relay lists
The outbox router SHALL keep up to 1000 parsed relay lists and SHALL keep them current with every kind-10002 event accepted into the local cache, whatever brought it in. It SHALL answer reads with authors' write relays and publications with the author's write relays and each recipient's read relays. It SHALL consider all authors of a request together, preferring relays that serve several of them, and SHALL keep its earlier picks for a live request. It SHALL ask indexer relays only about pubkeys with no cached relay list, in one combined request.

#### Scenario: Ten authors, five known
- **WHEN** a read names ten authors and relay lists are cached for alice {r1, r2}, bob {r1, r3–r10}, carol {r1, r5}, damon {r5, r9} and sussie {r2, r7, r9}
- **THEN** the outbox router covers those five on r1, r5, r2 and r9, each with a filter naming only the authors it serves
- **AND** it asks the indexers once about the other five authors

#### Scenario: A newer relay list arrives through an unrelated subscription
- **WHEN** an app subscription brings in a newer relay list for a pubkey the outbox router already knows
- **THEN** the outbox router's next answer uses the newer list, with no indexer request

#### Scenario: Warm start
- **WHEN** fava restarts and a pubkey's relay list is already in the local cache
- **THEN** that pubkey's relays are in the first answer, with no indexer request

### Requirement: Router lookups are never routed and cache lookups stay local
A router's own lookups SHALL name the relays they use, or none to read only the local cache, and SHALL never be routed. A lookup that names no relays SHALL open no relay connection.

#### Scenario: Relay hints stay local
- **WHEN** the relay-hints router looks up where referenced events were seen
- **THEN** it reads only the local cache and opens no relay connection, fetching nothing that is missing

### Requirement: Releasing routes and Fava frees router work
Dropping the last handle to a route SHALL stop every router's work for it and release the requests that work opened, while requests shared with other routes or subscriptions stay open. Dropping `Fava` with routers installed SHALL release every owner.

#### Scenario: Dropping a route during discovery
- **WHEN** the last handle to a route is dropped while the outbox router is still asking the indexers
- **THEN** the indexer request closes and another subscription sharing a relay request keeps it open

#### Scenario: Dropping Fava
- **WHEN** an app drops `Fava` with routers installed
- **THEN** every owner and relay connection is released
