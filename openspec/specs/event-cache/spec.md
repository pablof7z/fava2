# event-cache Specification

## Purpose

Keep the Nostr events sent to the cache that are currently visible, apply every Nostr rule to them, expiry included, and answer any NIP-01 filter from indexes, at a cost that grows with the logarithm of the cache, whether the events live in memory, redb or SQLite.

## Requirements

### Requirement: Stores apply the Nostr rules
An event store SHALL keep an event only while it is visible under these rules:
- a replaceable or addressable coordinate shows only its winner, the first event in nostr's `Event` order (newest `created_at`, then lowest id);
- a NIP-09 deletion hides an event with a tagged id only when both have the same author, whether the deletion arrives before or after the event;
- a NIP-09 deletion of an address hides that coordinate's versions whose `created_at` is at or before the deletion's;
- a NIP-40 event is hidden once its expiration has passed by the store's clock, as nostr's `Event::is_expired_at` decides;
- an ephemeral event (kinds 20000-29999) is never stored.

A hidden event SHALL NOT be kept, and SHALL NOT become visible again when it arrives again. An event that arrives already hidden (superseded, deleted or expired) SHALL still apply its own replacement and deletion effects. A store SHALL read coordinates, expirations, deletion targets, order and filter matches with the nostr crate's own functions.

#### Scenario: Two versions with the same timestamp
- **WHEN** Alice's two kind-0 events have the same `created_at`
- **THEN** the one with the lower id is returned and the other is not, in either arrival order

#### Scenario: Deletion before its target
- **WHEN** Alice's deletion of note N is saved and N arrives afterwards, and again later
- **THEN** N is never returned

#### Scenario: Address deletion and a later version
- **WHEN** Alice's kind-30023 `d=post` version from time 40 is stored, she deletes that address at time 50, and then her version from time 60 arrives
- **THEN** the version from time 40 is gone at the deletion and the version from time 60 is returned

#### Scenario: Someone else's deletion
- **WHEN** Mallory's deletion tags Alice's note
- **THEN** Alice's note is still returned

#### Scenario: An expired newer version
- **WHEN** Alice's kind-0 from Tuesday arrives already expired while her kind-0 from Monday is stored
- **THEN** neither is returned, and Monday's does not come back

#### Scenario: An ephemeral event
- **WHEN** a kind-20001 event is saved
- **THEN** no query or count returns it

### Requirement: Stores expire events themselves
A store SHALL NOT return or count an event whose expiration has passed by its own clock, checking each candidate as it reads, and SHALL remove such events during its own saves, without an outside caller asking it to. A store SHALL be constructed with the clock it reads.

#### Scenario: A deadline passes
- **WHEN** a stored note's expiration passes by the store's clock
- **THEN** queries and counts no longer return it, although nothing was saved and nothing asked the store to expire it

### Requirement: Every store gives the same results
The memory, redb and SQLite stores SHALL give the same query results and counts for any sequence of saves and clock readings. A store SHALL affect only speed and durability.

#### Scenario: One history, three stores
- **WHEN** the same sequence of new, repeated and out-of-order events, replaceable and addressable versions, deletions arriving before and after their targets, and expiring events is saved into each store, with the same clock readings
- **THEN** after every step the three stores give identical query results and counts

### Requirement: A save stores one verified event batch
A store SHALL save an ordered batch of verified events in one transaction, completely or not at all. The call SHALL carry one source that applies to the whole batch. A save of an event the store already holds SHALL record the batch's source. A store SHALL record every source of each event it keeps. A later event in a batch SHALL be able to replace or delete an earlier one.

The store SHALL return one retention result per input, in input order. `Held` and `Dropped` SHALL describe whether that input event is held after every event in the transaction has been applied, not whether an insert happened temporarily. Only the event owner SHALL construct verified events, and only the event owner SHALL call the store.

#### Scenario: A note and its deletion in one batch
- **WHEN** one batch holds Alice's note and, after it, her deletion of that note
- **THEN** the note's result is Dropped, the deletion's result reflects its own final retention, and the note is not returned

#### Scenario: The store fails
- **WHEN** the store fails to write a batch
- **THEN** no event or source from the batch is stored and the caller gets the error

#### Scenario: A copy of a held note
- **WHEN** a store holds verified note N received from relay R and saves a verified N from relay S
- **THEN** it keeps one N whose sources are R and S and reports N Held

### Requirement: A store says exactly whether it holds an event
A store SHALL answer exactly whether it holds an event id.

#### Scenario: A saved note
- **WHEN** a store saves note N
- **THEN** it answers that it holds N, including after the store file is closed and reopened

#### Scenario: A replaced note
- **WHEN** a store holds Alice's profile from Monday and saves her profile from Tuesday
- **THEN** it answers that it does not hold Monday's profile

#### Scenario: An expired note
- **WHEN** a store holds note N and N's expiration passes by the store's clock
- **THEN** it answers that it does not hold N

#### Scenario: A note never saved
- **WHEN** a store is asked about note M, which it never saved
- **THEN** it answers that it does not hold M

### Requirement: Filters support every NIP-01 field
A query SHALL return the stored events that nostr's `Filter::match_event` matches with any of its filters, each once, in nostr's `Event` order: newest `created_at` first, then lowest id. So:
- `ids`, `authors`, `kinds` and each single-letter tag condition each match any of their values;
- the tag conditions of different letters all have to match, and letters are case-sensitive;
- `since` and `until` bound `created_at` inclusively.

The `search` bullet is removed. Fava strips `filter.search` to `None` at every entry point that accepts a `nostr::Filter` (subscription matching, `Events::watch`, `Events::query`, `Events::count`, and relay REQ wire encoding), so no query or count issued through Fava ever carries a non-`None` `search` value.

A filter's `limit` SHALL keep that filter's first matching events in that order and count distinct events. A count SHALL give the number of distinct matching events, ignoring `limit`.

#### Scenario: Two tag letters
- **WHEN** a filter asks for `#e` X and `#p` Bob
- **THEN** it returns events tagging both, and not events tagging only one

#### Scenario: An event matching two tag values
- **WHEN** a filter asks for `#t` `x` or `y` with `limit` 2, the newest event carries both, and an older one carries `x`
- **THEN** the query returns both events

#### Scenario: Limits apply per filter
- **WHEN** a query has two filters, kind 1 with `limit` 1 and kind 7 with `limit` 1
- **THEN** it returns the newest kind-1 and the newest kind-7 event

#### Scenario: An empty author set
- **WHEN** a filter's `authors` is an empty set
- **THEN** it constrains nothing, as `Filter::match_event` treats it

### Requirement: Queries can be restricted to sources
A query or count MAY name a set of sources. It SHALL then return only events received from at least one of them; the app itself counts as a source.

#### Scenario: Only what a relay sent
- **WHEN** note A was received from relay R, note B only from relay S, and note C was accepted by the app itself
- **THEN** a query restricted to R and the app returns A and C and not B, and the same query without a restriction returns all three

### Requirement: Queries read only index ranges
A store SHALL execute each query with its own indexes. A filter with `ids`, `authors`, `kinds`, a tag condition or a source restriction SHALL read only the index entries for those values, within `since` and `until`, in order, and SHALL stop once `limit` events match. It SHALL NOT read the whole cache. A filter with none of those SHALL read the ordered index from `until` and stop at `limit`.

#### Scenario: A limited query on a large cache
- **WHEN** the cache holds 20,000 notes and a query asks for kind 1 with `limit` 50
- **THEN** the store reads 50 index entries, as it does when it holds 1,000

#### Scenario: A thread
- **WHEN** a query asks for `#e` X and three stored events tag X
- **THEN** the store reads those three entries and no others

### Requirement: Saving an event does not grow with the cache
Saving one event SHALL touch only that event's rows and index entries, the winner of its coordinate, its deletion targets and the expirations that have passed. The number of row operations for one save SHALL NOT depend on how many events are stored. No save, query or count SHALL copy, rebuild, encode or decode the whole cache.

#### Scenario: A small cache and a large one
- **WHEN** the same new note with three tags, the same replacement and the same deletion are saved into a store holding 1,000 events and into one holding 20,000
- **THEN** each save makes the same number of row operations in both

### Requirement: Reads see one committed state and hold no storage
Each query and count SHALL reflect one committed state, never part of a save. What it returns SHALL NOT keep the store open.

#### Scenario: Reading during a stream of saves
- **WHEN** one thread saves one new note at a time, each newer than the last, while another repeatedly queries all notes
- **THEN** every result holds a prefix of the saved notes

#### Scenario: A record outlives the store
- **WHEN** an app keeps an event record, drops the store and reopens the same file
- **THEN** reopening succeeds and the kept record is unchanged

### Requirement: A store file reopens after a close or a crash
A redb or SQLite store SHALL, when closed and reopened, give the same results as before it was closed. After a crash it SHALL open, consistent, and answer queries; it MAY have lost saves made shortly before the crash. The contract SHALL NOT promise that a saved event survives a crash. Opening SHALL refuse a file that does not hold the store's current tables and SHALL NOT change that file.

#### Scenario: Close and reopen
- **WHEN** events are saved into a store file, the store is closed and the same file is opened
- **THEN** queries return the same events

#### Scenario: Crash
- **WHEN** a process saving into a store file aborts in the middle of its saves
- **THEN** the file opens, queries succeed, and every event they return was saved before the abort

#### Scenario: A file from the old layout
- **WHEN** a redb file written by the previous one-value layout is opened
- **THEN** opening fails and the file is unchanged

### Requirement: One store contract crosses the event-owner boundary
The event owner SHALL hide the concrete event-store implementation from relay, subscription, publication, and facade types. Store operations SHALL report one store-operation error type that preserves the backend error as its cause. Constructing or opening a concrete store MAY still report its concrete construction error.

#### Scenario: Two store implementations
- **WHEN** two event-store implementations satisfy the store contract
- **THEN** either can be installed into the same event-owner type without changing the types of the relay pool, relay, subscriptions, publications, or app facade

#### Scenario: A backend operation fails
- **WHEN** the installed store fails a save or query with a backend error
- **THEN** the caller receives the common store-operation error and can inspect the backend error as its cause
