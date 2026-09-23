## MODIFIED Requirements

### Requirement: The outbox router picks relays from relay lists
The outbox router SHALL pick relays from what it knows about each pubkey's relay list, kept as its own bounded memory. It SHALL answer reads with authors' write relays and publications with the author's write relays and each recipient's read relays. It SHALL consider all authors of a request together, preferring relays that serve several of them, and SHALL keep its earlier picks for a live request. For pubkeys it holds nothing for, it SHALL first take the relay lists that the public one-event level gives in hand, and SHALL ask indexer relays only about the rest that no other route is already looking up, in one request per indexer. With a store that does not answer at once, it SHALL NOT wait for stored history before asking, and SHALL add the current relay list as soon as the event level supplies it.

#### Scenario: Ten authors, five known, with a store that answers at once
- **WHEN** a read names ten authors the router holds nothing for, relay lists are cached for alice {r1, r2}, bob {r1, r3–r10}, carol {r1, r5}, damon {r5, r9} and sussie {r2, r7, r9}, and the store answers at once
- **THEN** the outbox router covers those five on r1, r5, r2 and r9 in its first answer, each with a filter naming only the authors it serves
- **AND** it asks the indexers once about the other five authors

#### Scenario: Ten authors, five known, with a store that does not answer at once
- **WHEN** the same read is made and the store does not answer at once
- **THEN** the indexers are asked once about the ten authors
- **AND** once the cache answers, the outbox router covers alice, bob, carol, damon and sussie on r1, r5, r2 and r9

#### Scenario: A newer relay list arrives through an unrelated subscription
- **WHEN** an app subscription brings in a newer relay list for a pubkey the outbox router already holds
- **THEN** the outbox router's next answer uses the newer list, with no indexer request

#### Scenario: A queued relay list updates routing before acceptance
- **WHEN** the app queues a kind-10002 publication with an all-zero signature for a pubkey the outbox router holds
- **THEN** that queued `EventRecord` replaces an older held list or a record of none by the ordinary one-event-level rules
- **AND** the router's next answer uses its relays without waiting for signing or accepted-event storage

#### Scenario: Warm start with a store that answers at once
- **WHEN** fava restarts, a pubkey's relay list is already in the local cache, and the store answers at once
- **THEN** that pubkey's relays are in the first answer that names it, with no indexer request

#### Scenario: Warm start with a store that does not answer at once
- **WHEN** fava restarts, a pubkey's relay list is already in the local cache, and the store does not answer at once
- **THEN** the first route naming that pubkey asks the indexers about it once, and gains its relays as soon as the cache answers

## ADDED Requirements

### Requirement: The outbox router remembers each pubkey's relays
The outbox router SHALL keep, in memory, one entry per pubkey it has looked up:
that pubkey's relay list, or that none was found. Once a pubkey has an entry,
routing SHALL use it and SHALL NOT read that pubkey's relay list again, from the
indexers or from the local cache. A pubkey SHALL have no entry until it is looked
up, and the router SHALL hold no relay list for a pubkey it has not looked up.

The router SHALL get relay lists as `EventRecord`s through the same public event
level used by applications. Its held observation and in-hand reads SHALL use
`watch`, which SHALL place no relay or route demand. Its lookups SHALL use
`subscribe` with relay work enabled, routing disabled, and exactly the fixed
indexer relays. All three observations SHALL enable stored history and clear
account and exclusive-relay admission, regardless of Fava's default Scope.
Only the fixed-indexer lookups SHALL create relay demand. A pubkey already being
looked up SHALL NOT be looked up again by another route. With no indexers, the
router SHALL open no lookup and SHALL record nothing.

A relay list found for a pubkey SHALL become its entry as soon as it arrives.
When an indexer sends EOSE for a lookup, each pubkey of that lookup that has no
entry and received no relay list during the lookup SHALL be recorded as having
none. A CLOSED from an indexer SHALL record nothing. A pubkey that received a
relay list during its lookup SHALL NOT be recorded as having none by that lookup,
even if its entry was removed meanwhile. Dropping a route SHALL NOT remove any
entry. When the last route that needs a lookup is dropped before any indexer's
EOSE for it, nothing SHALL be recorded for its pubkeys, its indexer request SHALL
be released, and the next route naming them SHALL look them up again.

A relay list that enters the current event level later, whether from the
publishing queue or accepted Events, SHALL replace an older held list and SHALL
replace a record of none. When a held relay list is deleted or expires — whether
it reached the router from stored history, an indexer, the publishing queue, or
any other subscription — that pubkey's entry SHALL be removed, and the next
route naming it SHALL look it up again.

Opening the router's retained held observation MAY fail with
`SubscribeError::Store`; `Outbox::new` SHALL return that error. A failure to
open a later in-hand watch or fixed-indexer subscription SHALL NOT panic or
record `NoList`; the affected pubkeys SHALL remain unknown so a later route may
retry them.

The memory SHALL hold at most 10,000 entries; when full, the least recently used
entry SHALL be removed, and the next route naming that pubkey SHALL look it up
again. An entry SHALL NOT expire by age, and the memory SHALL NOT outlive the
router. No store, no other owner and no other router SHALL hold it or be asked
for it.

#### Scenario: A held relay list is not read again
- **WHEN** a pubkey's relay list has reached the router and a second route names that pubkey
- **THEN** the second route asks no indexer and reads nothing from the local cache for it

#### Scenario: A dropped route keeps what its lookup found
- **WHEN** a route's lookup finds a pubkey's relay list and the route is then dropped
- **THEN** the pubkey keeps that entry, and a later route naming it asks no indexer

#### Scenario: An indexer sends EOSE with nothing
- **WHEN** a route names a pubkey with no cached relay list and an indexer sends EOSE without one
- **THEN** the pubkey is recorded as having none
- **AND** a later route naming it asks no indexer and reads nothing from the local cache for it, leaving it to the routers that follow

#### Scenario: A slower indexer answers while the route is held
- **WHEN** one of two indexers sends EOSE with nothing for a pubkey, and the other, while the route is still held, then sends that pubkey's relay list
- **THEN** the pubkey's entry becomes that relay list

#### Scenario: A slower indexer after the route is dropped
- **WHEN** one of two indexers sends EOSE with nothing for a pubkey, the route is then dropped, and later an unrelated subscription brings that pubkey's relay list into fava
- **THEN** the pubkey stays recorded as having none until that list arrives, and then its entry becomes that list

#### Scenario: One indexer never answers
- **WHEN** one of two indexers is unreachable and the other sends EOSE with nothing for a pubkey
- **THEN** the pubkey is recorded as having none

#### Scenario: No indexers
- **WHEN** the outbox router has no indexers and a route names a pubkey with no cached relay list
- **THEN** no lookup is opened, no relay is asked, nothing is recorded, and the pubkey stays without an entry

#### Scenario: An indexer closes the request
- **WHEN** the only indexer answers a lookup with CLOSED
- **THEN** nothing is recorded for its pubkeys

#### Scenario: An indexer asks for authentication
- **WHEN** routes under accounts Alice and Bob share a lookup, and the indexer asks that lookup's connection to authenticate
- **THEN** the app's authentication policy is asked with no account, neither Alice nor Bob
- **AND** if the indexer then closes the request, nothing is recorded

#### Scenario: A route dropped before any EOSE
- **WHEN** the last handle to the only route naming a pubkey is dropped before any indexer has sent EOSE for its lookup
- **THEN** nothing is recorded for that pubkey, its indexer request is released, and the next route naming it looks it up again

#### Scenario: Two routes for the same unknown pubkey
- **WHEN** two routes naming the same pubkey with no entry are opened before its lookup's EOSE
- **THEN** each indexer is asked about that pubkey once

#### Scenario: Eviction during a lookup
- **WHEN** a pubkey's relay list arrives during its lookup, the entry is evicted, and an indexer then sends EOSE for that lookup
- **THEN** the pubkey is not recorded as having none

#### Scenario: A relay list published after "none"
- **WHEN** a pubkey is recorded as having none and an unrelated subscription later brings its relay list into fava
- **THEN** the pubkey's entry becomes that relay list and the router's next answer uses it, with no indexer request

#### Scenario: Hostile app defaults do not constrain metadata
- **WHEN** the app's default Scope disables cache history, selects an account, and restricts admitted relay sources before installing Outbox
- **THEN** Outbox still observes eligible stored and queued relay lists through account-free, unrestricted `EventRecord`s
- **AND** only its fixed-indexer lookup subscriptions create relay demand

#### Scenario: Held observation fails to open
- **WHEN** the event store fails while `Outbox::new` opens its retained held watch
- **THEN** construction returns `SubscribeError::Store`
- **AND** no partially constructed router is installed

#### Scenario: A held relay list read from the cache is deleted
- **WHEN** a pubkey's relay list reached the router from the local cache, and later that list is deleted by its author or expires
- **THEN** the pubkey has no entry, and the next route naming it looks it up again

#### Scenario: A relay list for a pubkey never routed
- **WHEN** a stored or queued relay list exists for a pubkey no route has named
- **THEN** the router holds no entry for that pubkey

#### Scenario: Lookups are never routed
- **WHEN** the outbox router looks up a pubkey
- **THEN** only the indexer relays are asked, no router is consulted, and keeping its entries current opens no relay request

#### Scenario: Past the bound
- **WHEN** entries for more than 10,000 pubkeys have been recorded
- **THEN** the least recently used pubkeys are looked up again by the next route that names them, and the most recently used are not

#### Scenario: A new router does not inherit the memory
- **WHEN** an outbox router is replaced by a new one with the same indexers
- **THEN** the new router looks up a pubkey the old one had an entry for
