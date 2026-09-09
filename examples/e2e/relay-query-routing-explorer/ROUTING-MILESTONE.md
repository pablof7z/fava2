# routing and attribution milestone

## boundary

implemented against the tested `extract-pure-routing` handoff using only public Fava, query, routing, router, publication, and live-observation APIs. the app does not construct route results, execute support queries, inspect read demand, directly insert events, read stores, drive transport, or reproduce composition. constructing a fresh `MemoryEventStore` as part of each normal Fava assembly remains allowed.

all writes remain explicit and target disposable loopback relays. optional public inputs retain the existing read-only kind-1, one-hour, limit-20, ten-second bounds and are not part of routing proof.

## bounded fixture

extend the directory-owned launcher to create three active isolated `nostr-rs-relay 0.8.12` instances from the existing prepared binary:

- indexer: explicit support source for NIP-65 lists;
- ordinary: destination named by an accepted NIP-65 list;
- fallback: configured fallback destination.

start an owned failure endpoint that reserves and remains bound to its loopback address for the complete run while deterministically refusing the required WebSocket acquisition. client-reset write errors are contained per connection. readiness is bounded, then a forced reset and a subsequent HTTP 503 response prove listener survival and refusal. an unused or formerly bound port is not proof. one Python launcher owns preparation, each fixture, and the app in separate process groups. required child exits are observed event-first and terminate the app as failures; TERM/INT enters terminal cleanup and cannot resume execution. one monotonic 300-second deadline includes preparation and execution. cancellation during `create_subprocess_exec` waits for creation and registration before terminal cleanup. every controlled command and descendant preserves an inherited ownership descriptor; EOF witnesses descriptor closure for that controlled tree, not generic process-group emptiness. ownership remains registered after preparation or app leaders exit successfully. cleanup signals every owned group, allows two seconds before `SIGKILL`, and waits at most one further second for event-loop-observed descriptor closure without a blocking worker. this narrow POSIX contract does not support descriptor-scrubbing descendants or detached sessions.

## controlled real data

one run generates three disposable authors and signs four events with explicit timestamps from one captured base value:

1. ordinary author's kind-1 note, published explicitly only to ordinary;
2. ordinary author's kind-10002 NIP-65 list with ordinary as a `write` relay, published explicitly only to indexer;
3. empty-discovery author's kind-1 note, published explicitly only to fallback, with no list published for that author;
4. failed-discovery author's kind-1 note, published explicitly only to fallback, with support directed only to the reserved failure endpoint.

publication completion is checked only as delivery evidence for fixture seeding. seeding uses a dedicated Fava assembly that is shut down and dropped before routing starts. every routed-read case uses a fresh `MemoryEventStore`, so no note or relay list can arrive through the seeder's local cache. no routed publication is part of this milestone, so no accidental public or fallback write can occur.

## retained routed-read cases

use the public NIP-65 outbox router and fallback router through a public Fava assembly/configuration path. each case opens an ordinary routed kind-1 query constrained to exactly one generated author and retains its returned subscription and routed-source inspection view.

| case | support fact | ordinary proposal | fallback proposal | final selected | accepted occurrence |
|---|---|---|---|---|---|
| ordinary | accepted kind-10002 from indexer names ordinary | ordinary, outbox reason | fallback, fallback reason | ordinary only | ordinary only |
| successful empty response | indexer processes EOSE with no accepted list for the author | no destination; list not seen in processed response | fallback, fallback reason | fallback only | fallback only |
| failed discovery | reserved failure endpoint produces a factual failed attempt or interruption before processed EOSE | unresolved/failed, never successful empty | fallback, fallback reason | fallback only | fallback only |

for the ordinary case, capture the settled post-list route state. fallback may have been selected while support was unfinished; the claim is that the inspected final selected set suppresses it while its contributor proposal remains visible. for the two fallback cases, use separate fresh routed Fava assemblies and wait for their distinct support outcomes before capturing the final state. EOSE means only that no accepted list was seen in that processed response, never that the relay contains no list.

## required assertions and output

for each captured state, assert from public inspection rather than app reconstruction:

- contributor proposals remain separate and identify ordinary versus fallback contribution;
- every proposed and selected relay includes its public reason and contributor attribution;
- final selected destinations obey request-wide ordinary-before-fallback composition;
- the suppressed fallback remains a proposal but is absent from the ordinary case's final selected set;
- successful no-list-in-response and failed initial discovery expose different factual support outcomes;
- failure does not disappear when fallback is selected;
- the final query returns exactly the seeded note for that author;
- `QueryValue` associations yield an `accepted_record`, and its actual `occurrences` equal the relay that supplied the note, independently of selected destinations.

print only case, support outcome category, contributor identity, proposal relay/reasons, selected relay/reasons/contributors, event role/id/timestamp, and factual occurrences. do not print event content, public keys, secret keys, or existing credentials.

## tested public API handoff used

the implementation uses the delivered compiled public surface for:

- constructing a Fava assembly with a heterogeneous ordered set containing the public outbox and fallback routers, without app-side erasure or owner wiring;
- constructing a routed native-filter `Query<Event>` while preserving the exact author/kind filter and any routing context;
- the `RouteRequest` read shape and the final `Router` associated-input `reads`/`choose` contract using ordered `QueryResult<T>` slots;
- retaining a routed query through ordinary `Fava::subscribe`, with `snapshot()`/`live()` access to both accepted values and the exact retained route inspection state;
- inspecting each contributor's proposal independently, including contributor identity, ordinary/fallback classification, proposed destinations, and reasons;
- inspecting the composed selected destination set, including merged reasons and contributing identities, without an aggregate completion verdict or a second misleading target summary;
- inspecting heterogeneous routing in declaration order, correlating every declared slot with its retained source facts and revisions and with accepted-record associations needed for attribution;
- distinguishing accepted applicable list, accepted list with no applicable relay, no accepted list in processed responses, unfinished support, and failed support from those factual slot records;
- inspecting the built-in event-support associations used by this app without requiring universal rendering, serialization, or downcasting of arbitrary custom `QueryResult<T>` values;
- observing retained route changes with the common live primitive and knowing when a captured route state supersedes an earlier one;
- reading final `QueryValue::value`/associations and `ValueAssociation::accepted_record` for factual `EventRecord::occurrences`;
- the public built-in NIP-65 outbox and fallback constructors and their stable reason/attribution vocabulary.

no old `Routing` execution owner, subscription-defined routing vocabulary, compatibility re-export, `read_demand` inspection, private route handle, manual support subscription, or app-side proposal/selection calculation is an acceptable handoff.

## verification

real local and bounded read-only public runs completed all prior relay/query behavior and all three routing cases. the public run returned 20 kind-1 events and performed no public writes. failure evidence requires an actual source failure or interruption; closure alone is tested as insufficient. the launcher performs a bounded disconnect-resilience check. `check-fixture-lifetime.sh` verifies required-fixture death, while `check-supervisor-lifetime.py` proves cancellation during subprocess creation, a preparation deadline, an exited successful leader with a resistant bound descendant, terminal cancellation, and bounded failure for an unclosed descriptor; controlled-process cases release owned PIDs and ports. rerun evidence is recorded beside this document. no correcting-core API gap is currently known.
