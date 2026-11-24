# Event acceptance and storage ownership review

Reviewed at `c64ee034`. `fava-events` decides what an arriving event changes. The application
cache in `fava-event-store` makes those changes readable even while physical writes are pending.
The two physical stores retain and retrieve records. `fava-event-model` holds the common types
and calculations these parts exchange.
[Event owner](../../../docs/specs/events.md#L1628-L1669) ·
[Cache owner](../../../docs/specs/event-store.md#L1289-L1344) ·
[Boundary map](../../../docs/specs/boundaries.md#L1423-L1431)

## Findings

- [A large SQLite filter can exceed its own limit](../findings/storage/sqlite-filter-splitting-multiplies-the-limit.md) was reproduced through the public store trait.
- [Event admission copies relay sets it already owns](../findings/storage/event-admission-copies-relay-sets.md) is avoidable work on every accepted event's path.
- [A SQLite removal reconstructs the entire event](../findings/storage/sqlite-removal-reconstructs-the-event.md) reads and decodes fields the operation cannot use.
- [Stored and live reads have separate relay admission rules](../findings/storage/stored-and-live-reads-repeat-relay-admission.md) repeats a common decision at the boundary.
- [A pending write reverses the shared merge order](../findings/storage/pending-writes-reverse-the-merge-order.md) can change which signed copy the cache shows when the write lands.
- [Cache reads use the intentions lock even without a relay restriction](../findings/storage/unrestricted-cache-reads-lock-intentions.md) is unnecessary work and potential contention.

Four earlier findings were checked again. The backend limit contract names an ID tie-break, but
SQLite uses its integer row number so an existing time index can serve the limit. The distinction
is documented and still visible in the code, alongside a disagreement with the trait's promise.
The cache still discards storage failures, even though its spec and README say it counts them.
Pending state and both physical stores still derive deletion targets from a raw event. Finally,
looking up versions of one address still reads all events of its author and kind, then discards
other addresses. An `a` filter matches references to an address. An indexed `d` filter can narrow
part of the problem, but its tag matching differs from the event's own identifier selection.
[Same-time ordering](../../events-and-reading/cache-backends-disagree-about-equal-times.md) ·
[Failure counts](../../events-and-reading/cache-failures-are-invisible.md) ·
[Deletion dependency](../../events-and-reading/deletion-rules-travel-with-the-raw-event.md) ·
[Wide version lookup](../../events-and-reading/version-lookup-reads-a-wider-set.md) ·
[Filter meanings](../../../crates/fava-primitives/src/filter.rs#L120-L139) ·
[Event address](../../../crates/fava-primitives/src/lib.rs#L56-L72)

## Source and operation coverage

The [source inventory](../inventory.md#rust-source-checklist) and the authored Rust syntax list
reconcile to **94 production functions or methods in ten source files**, including the optional
SQLite Swift entry point. Counts include trait methods and explicit implementation methods.
The Swift cache marker has no authored methods. The syntax list excludes generated trait and
binding code. Six inline test modules and four separate test files contribute **154 test or
test-support functions and methods**. The test modules were separated from the product operations
below. Existing cases were checked where they explain or limit a conclusion.

### fava-event-model · seven operations

| Source | Operations and owned facts | Judgment |
| --- | --- | --- |
| [Event, callbacks, and change fields](../../../crates/fava-event-model/src/lib.rs#L13-L86) | `EventWithRelays::id` and the shared `EventWithRelays`, event input, continuation, stop and intention callback types, and `EventChange`. | No mutable owner here. The relay input and publication callbacks let those producers use the same processing worker without importing its implementation. Keeping confirmed relays and intended relays distinct serves different facts. The `EventContinuation` result is too coarse to distinguish rejected verification from a valid event excluded from normal visibility, as the earlier [relay count finding](../../connections-and-delivery/invalid-event-total-is-unbuilt.md) records. |
| [Record and coordinate rules](../../../crates/fava-event-model/src/lib.rs#L88-L144) | `merge`, `pointer`, `EventRank::{of,newer_than}` and the coordinate state and deletion target types. | Comparing rank and extracting the pointer are shared calculations. The fact that one writer supplied a rank and two physical representations apply it is no reason to create a second rank choice. Pending merge reverses its arguments. |
| [Protocol facts](../../../crates/fava-event-model/src/lib.rs#L146-L175) | `deletion_targets`, `expired`. | The deletion parser is already a single pure operation. The problem is how many layers are asked to interpret its input and clear markers. The expiry predicate itself is likewise shared. |

### fava-event-store · 33 operations

| Source | Operations and owned facts | Judgment |
| --- | --- | --- |
| [Physical and logical contracts](../../../crates/fava-event-store/src/lib.rs#L16-L85) | `StoreBackend::{write,stop,read,latest,is_deleted,count}` and `EventCache::{query,latest,versions,is_deleted,count,set_intended_relays,intended_relays,write,stop}`. | These are two actual boundaries. A backend may wait for its physical lock and report an error. Logical visibility answers over pending work and applies policy once for both backends. The public count intentionally measures only stored rows, and it has no separate facade method. The write and stop contracts distribute knowledge of protocol deletion markers. |
| [Queue input and pending state](../../../crates/fava-event-store/src/lib.rs#L87-L248) | `Write::{record_ids,metadata}`, `Pending::{insert,complete}`. | `Pending` owns per-ID records and markers and ordered coordinate edits. Queued completion must leave a newer operation visible. The sequence tokens and retained coordinate operations each serve that job. Completion computes the affected keys from the raw input again. Treat this as part of the shared deletion-effect boundary problem, rather than another independent owner. |
| [Writer and handle](../../../crates/fava-event-store/src/lib.rs#L250-L310) | `EventStore::{new,submit}`, `EventStore::clone`, and `names_ids`. | New handles share the pending data, writer and current relay projection. One physical writer preserves order. The short exact-ID shortcut helps both pending retrieval and avoiding unnecessary coordinate reads. Ignoring physical failures matches the accepted loss policy, while the promised diagnostic path is absent. |
| [Read and final selection](../../../crates/fava-event-store/src/lib.rs#L312-L467) | `EventStore::stored` and `EventCache::query` implementation. | `stored` combines the pending snapshot and backend results. `query` applies defaults, discovers elapsed expiry, and selects versions and relay admission. Matching again after the backend union assigns results to the correct filters for final limits. Sorting all resulting candidates, then doing a filter-by-candidate scan can be expensive. No current profile establishes a need for another matching path. The SQL backend's over-limit split, duplicated live-admission rule, and unrestricted intentions lock are concrete issues. |
| [Metadata and writes](../../../crates/fava-event-store/src/lib.rs#L469-L575) | `EventCache::{latest,versions,is_deleted,count,set_intended_relays,intended_relays,write,stop}` implementations. | Metadata overlays answer only targeted questions. `versions` currently applies a wider physical read. Intentions are a replaceable in-memory projection of publication plans. Absent entries match an empty set. The cache's one ephemeral exclusion keeps such records out of both backends. |
| [Optional Swift boundary](../../../crates/fava-event-store/src/uniffi.rs#L1-L15) | `AnyEventCache` and marker implementation. | No Swift copy of cache policy. The marker hands the ordinary cache to Swift and wraps no second storage behavior. |

### fava-event-store-memory · seven operations

| Source | Operations and owned facts | Judgment |
| --- | --- | --- |
| [Capacity and physical operations](../../../crates/event-store/memory/src/lib.rs#L15-L125) | `MemoryStoreBackend::new`, `write`, `stop`. | The adapter owns the single retention budget for records, coordinate metadata and deletion markers. It uses the common merge helper and supplied rank. Mirroring cutoff application in the pending state and SQLite is required by today's write contract. Similar physical state keeps different lifetimes. Applying already-calculated edits could make all three tables simpler. |
| [Physical reads](../../../crates/event-store/memory/src/lib.rs#L127-L200) | `read`, `latest`, `is_deleted`, `count`. | The direct ID branch and shared predicate serve data in this adapter. `count` scans only on request, counts records, and does not keep items alive. Retaining a record when selected follows the adapter's eviction rules. No different matching or expiry engine here. |

### fava-event-store-sqlite · 25 operations

| Source | Operations and owned facts | Judgment |
| --- | --- | --- |
| [Schema, typed errors, connections](../../../crates/event-store/sqlite/src/lib.rs#L21-L176) | `SqliteStoreError::{fmt,source,from}`, `SqliteStoreBackend::open`, `coordinate_state`. | SQLite controls its format, opening connections, typed decoding and transaction strategy. File reads use a separate WAL reader. For ordinary marker checks, the in-memory exact-key index avoids the database connection. SQLite's persistent and in-memory marker copies have distinct storage and acceleration jobs. The package's tests deliberately cover their agreement after transaction failure and reopen. |
| [Physical writes and reads](../../../crates/event-store/sqlite/src/lib.rs#L178-L355) | `StoreBackend::{write,stop,read,latest,is_deleted,count}` implementations. | Writes apply record and metadata changes together, then update the marker index before completion. `stop` uses the same conditional pointer update documented for the overlay. SQLite implementations can implement the existing ordering and metadata rules in SQL. Backend-specific physical code belongs here. |
| [Record encoding, decoding, removal and associations](../../../crates/event-store/sqlite/src/records.rs#L14-L52) · [decoded records and associations](../../../crates/event-store/sqlite/src/records.rs#L226-L311) | `write`, `event_fields`, `remove`, `hydrate`. | Parsed fields and separate, additive associations belong to the adapter. A read transaction must cover both selection and hydration to keep one snapshot. A removal unnecessarily rebuilds a full event. |
| [Physical query construction and partitioning](../../../crates/event-store/sqlite/src/records.rs#L54-L224) | `read`, `alternatives`, `query`, `split`, `split_set`. | SQL translates the shared filter semantics so indexes can reject nonmatches before the event is decoded. The shared empty-set check is used. Query equivalents in SQL and Rust serve different storage mechanisms, so require common behavioral checks. The splitting branch violates the limit when fragments each have a match. |
| [Column values](../../../crates/event-store/sqlite/src/values.rs#L1-L31) · [Swift opener](../../../crates/event-store/sqlite/src/uniffi.rs#L1-L15) | `timestamp`, `read_timestamp`, `optional_timestamp`, `blob`, `uniffi_sqlite_event_store`. | Encoding the full unsigned timestamp range and passing the same backend and cache through Swift stay inside the adapter. No replacement format or second startup path surfaced. |

### fava-events · 22 operations

| Source | Operations and owned facts | Judgment |
| --- | --- | --- |
| [Weak lookup and live copies](../../../crates/fava-events/src/lib.rs#L24-L72) | `Interner::{intern,get,record}`. | One weak pointer per live ID is the approved identity lookup. It cannot keep events alive and is not a searchable cache. Selecting a signed live copy is the same preference the shared merge uses. Avoid conflating this in-process identity guarantee with physical retention or relay-set merging. |
| [Construct and connect the worker](../../../crates/fava-events/src/lib.rs#L74-L188) | `FavaEvents::{new,on_change,accept,event_callback,input,stop_callback,intention_callback,query,event}`, `Inner::send`. | The input, producer callbacks and local `accept` all use one channel and the same event intake. Existing `EventInput::settled` supplies observable ordering. `query` delegates selection and arranges expiry for returned events. `event` looks up a live pointer without doing a cache query. Neither a separate producer queue nor another store would serve these uses. |
| [Ordered processing and admission](../../../crates/fava-events/src/lib.rs#L190-L311) · [Verification criterion](../../../crates/fava-events/src/verify.rs#L1-L33) | `Worker::{run,accept}`, `verify_event`. | One worker owns the sequence for input, timers and output. `accept` resolves incoming rank, marker admission and affected targets. Verification uses the shared event verification method where required by the source contract. The cache receives just accepted contributions and explicit removals. The two relay-set copies are unnecessary around this processing. |
| [Undo, intention, and notification](../../../crates/fava-events/src/lib.rs#L313-L412) | `Worker::{stop,intended,emit}`. | The no-confirmation test and choice of restoration belong where the resulting live change can be emitted in order. The cache keeps a projection of the publication owner's intended set. `fava-events` applies the update in arrival order but chooses no destination. Live notifications carry the required facts. Clearing shared deletion effects remains the existing narrower behavior. |
| [Expiry scheduling](../../../crates/fava-events/src/lib.rs#L414-L453) | `Worker::{schedule,expire}`, `expirations`. | Worker deadlines remove held events without another arrival. Logical queries discover elapsed events even after reopening. The shared predicate is strict, so the worker schedules the next second. Both can submit an idempotent removal. Distinct discovery triggers justify the two entry paths. No background polling of the store is involved. |

## State and caller cross-check

| Fact or decision | Writers and readers | Ownership judgment |
| --- | --- | --- |
| Accepted event and identity | `fava-relay` and `fava-publications` send ordinary arrivals through callbacks set by `fava`. `fava-events` admits the event, interns live pointers, stores an additive record and emits a change. `fava-observations` and scoped queries consume those outcomes. [Assembly](../../../crates/fava/src/lib.rs#L178-L200) · [Admission](../../../crates/fava-events/src/lib.rs#L222-L310) · [Observation](../../../crates/fava-observations/src/lib.rs#L63-L72) | Keep one admission and one logical cache. No field representing a request is required for event policy. |
| Current version and deletion effects | `fava-events` chooses the rank, finds the affected held IDs, and resolves undo. `fava-event-store` answers pending queries using the metadata, and both backends apply it in the required representation. `fava-observations` acts on explicit IDs. [Version and target resolution](../../../crates/fava-events/src/lib.rs#L240-L310) · [Cache selection](../../../crates/fava-event-store/src/lib.rs#L401-L466) · [Live application](../../../crates/fava-observations/src/selection.rs#L139-L191) | Keep version selection in the cache for reads and in fava-events for the arrival changing it. Historical and live readers use distinct state and could benefit from one shared admission predicate. Storage should need the specific edit rather than the raw deletion rule. |
| Relay confirmation and current intended destinations | Producers contribute confirmed relays and `fava-publications` supplies planned destinations. The physical backends retain confirmations. `fava-event-store` owns the temporary projection and `fava-observations` retains its own already-confirmed membership. [Intention decision](../../../docs/specs/event-store.md#L921-L930) · [Read predicate](../../../crates/fava-event-store/src/lib.rs#L429-L445) · [Live membership](../../../crates/fava-observations/src/selection.rs#L152-L187) | Keep the plans, projection, and prior membership separate. Consolidate only the pure rule for whether current evidence qualifies. |
| Matching and order | `fava-primitives` supplies the filter rule to pending reads, memory and live observation. SQLite translates it for indexed reads. The backfill uses a chronological result order while the current pointer uses the winning version. [Predicate](../../../crates/fava-primitives/src/filter.rs#L231-L276) · [Shared rank](../../../crates/fava-event-model/src/lib.rs#L105-L123) · [SQL](../../../crates/event-store/sqlite/src/records.rs#L118-L182) | Keep a single meaning across SQL and Rust. Correct version rank cannot repair a backend choosing different candidates before its limit. |

## Tests, evidence limits, and retained tradeoffs

- Fresh default `tools/bazelw test //crates/fava-event-model/... //crates/fava-event-store/... //crates/event-store/... //crates/fava-events/... --nocache_test_results --repository_disable_download --keep_going --test_output=errors` passed **12 of 12** test targets, including documentation and behavior targets. `tools/bazelw build --//:uniffi //crates/fava-event-store:lib //crates/event-store/sqlite:lib --repository_disable_download --keep_going` passed, checking feature-enabled compilation. This did not generate Swift or run a phone.
- Test source counted separately: model `lib.rs` has one test function. The memory store has nine
  test callables. SQLite has 12 in `lib.rs` and 13 in `records.rs`. The cache has seven in `bdd.rs`,
  20 in `read_visible.rs`, and eight in `support/mod.rs`. `fava-events` has 58 in `lib.rs`, seven
  in `verify.rs`, and 19 in `tests/bdd.rs`. Counts include test helpers and test trait implementations.
  Representative tests check physical transaction recovery, boundary ordering, expiry, exact
  markers, and early reads while a backend is blocked. [SQLite tests](../../../crates/event-store/sqlite/src/lib.rs#L434-L725) ·
  [Early reads](../../../crates/fava-event-store/tests/read_visible.rs#L83-L126) ·
  [Input ordering and expiry](../../../crates/fava-events/src/lib.rs#L569-L689)
- The staged SQLite candidate reproduction is recorded in its [finding](../findings/storage/sqlite-filter-splitting-multiplies-the-limit.md).
  Other new findings are source-confirmed or specifically qualify an open runtime consequence.
  No run measured lock contention, tag-removal cost, database saturation or relay-set allocation.
- The review found no reason to reintroduce a second event cache, queue-wide scans for metadata,
  or read-ahead solely to make the event worker suit SQLite. The earlier timing measurements do
  not cover the writer at saturation. Losing overlapping deletion effects on undo, global rather
  than per-relay version selection, and returning fewer than a limit after filtering are already
  accepted or deferred project choices. [Worker measurements](../../../docs/specs/events.md#L1561-L1595) ·
  [Undo tradeoff](../../../docs/specs/events.md#L1177-L1196) ·
  [Selection and read limits](../../../docs/specs/event-store.md#L932-L936) ·
  [Permitted short read](../../../docs/specs/event-store.md#L969-L995)
