# implementation foundations

build the settled read, observation and relay primitives while keeping unresolved publication and session decisions out of their contracts.

status: implementation of these four foundations and their E2E demos is now authorized. Tracker delivery `fava2.deliver-the-four-foundations-and-real-da` owns acceptance; workflow #4 drives ordered implementation, independent review, corrections and verification. OpenSpec task files record implementation completion. preserve the captured preexisting work; do not introduce compatibility paths or defer required behavior as technical debt.

all 16 planning artifacts were reconciled and the four changes passed strict validation plus a bounded cross-plan consistency check. these are planning checks, not compiler/runtime results. `API-CONTRACT-PROPOSAL.md` and `API-IMPLEMENTATION-PLAN.md` still contain disputed whole-app integration proposals; this authorization does not silently approve those deferred decisions.

## planning packets

| change | what becomes true | implementation prerequisite |
| --- | --- | --- |
| `uniform-live-observation` | a shared `Value<T>` / `Live<T>` primitive and the existing memory-backed account owner provide independent current-value observation and real producer closure | none of the disputed domain decisions |
| `autonomous-relay-io` | retained relay read/send/document work drives its own transport, acceptance ordering and teardown without an app-drained effect loop | `uniform-live-observation` |
| `extract-query-descriptions` | apps and routers use one inert typed language and an accepted-result view with factual source outcomes | observation plus `autonomous-relay-io` for retained documents and complete read/acceptance history |
| `extract-pure-routing` | router implementations declare supporting reads and calculate attributed destinations without owning subscriptions or tasks | `extract-query-descriptions` |

these packets replace the corresponding portions of the unimplemented `unify-query-routing-lifecycle` plan, not add a second implementation of them. do not apply that monolithic change alongside these packets. its publication integration work remains deferred. preserve all unrelated uncommitted work and all existing stored intent; no compatibility aliases, storage resets or performance refactors are part of this work.

## fixed cross-packet boundaries

- keep `snapshot()` and `live()` as the public observation vocabulary. each live observer has an independent cursor; current state, not replayed notifications, is the answer. the common primitive returns shared immutable `Arc<T>` snapshots, has one `Closed` result and readable closure state. reads do not consume notifications, so a later wake can correspond to a revision already read.
- separate producer lifetime from readable state. live views never retain the producing owner merely to read it. a work-retaining view retains an existing registration, not another operation; explicit shutdown releases execution resources despite retained readable views.
- the observation packet is intentionally narrowed to the common mechanism and one existing memory-backed production consumer in `fava-accounts`. it does not rename every owner or promise infallible final data from a failed store. query handles are adapted by the query packet, new relay handles by relay I/O. full store-backed owner observation and whole-Fava shutdown/reopen remain deferred.
- query descriptions are inert. fixed keys mean those keys, not their follows. arrays of author-producing inputs union/deduplicate; absent selected-session identity cannot create an unrestricted author filter. nested queries retain independent source choices.
- typed `filter_map`/`flat_map` transformations preserve input/source associations. event interpretation sees accepted events, never drafts; fixed/live and document-derived values retain their own associations. clones share callback identity; independently constructed callbacks need not be semantically comparable. no universal executable-query serialization or equality requirement on arbitrary outputs.
- query descriptions do not own network work, publication work, subscriptions or background tasks. routers and apps use the same typed description API in `fava-queries`, not a relocated legacy language beneath a future app language. do not make apps register projections/codecs or use `EventSelection*`, `ValueField`, `ValueSet`, or scalar plumbing. routing vocabulary belongs with routing, not query descriptions.
- the query packet supplies `Query<T>` and `QueryResult<T>`, including values, source associations and factual outcomes, without choosing the final mixed pending-result container. ordinary subscription snapshots preserve their existing pending portion while supplying their accepted portion to routers. initial response endings, subsequent interruption and failed local acceptance remain distinct. no unnamed later executor prerequisite or blanket ban on transitive notification libraries.
- a pure router declares an ordered vector of `Query<Self::Input>` and receives matching `QueryResult<Self::Input>` slots, including unfinished/failed slots. routing owns the associated-input Router trait and private heterogeneous erasure; it imports the query/result definitions unchanged. the old retained routing dependency remains during query migration and is removed by the routing packet.
- the query packet must not settle the final mixed accepted/pending snapshot representation, public `Scope` field names/defaults, attachment-specific receipt-only membership, or pending origin rules. move/migrate existing semantics where needed without presenting them as newly approved app contracts. it is production work, not another API-only mock.
- routing is pure calculation over supplied accepted knowledge. it declares ordinary supporting queries; it never runs a private reader. retain destination reasons, contributor attribution, accepted-list-only discovery and the established fallback rule. explicit destination selection bypasses routers; app-boundary empty-selection validation is not redesigned here.
- router calculation must not decide when a publication is complete or impose a global successful-discovery requirement. source failures remain factual and distinct from an empty successful answer. pure composition selects ordinary destinations when any exist for the request, otherwise fallback; each contributor's proposals remain separate from that selected set. retained initial-work accounting is not a pure selection or publication-completion policy.
- relays own connections, protocol frames, retained read/send/document operations, actual EOSE/rejection/authentication outcomes and network progress. callers submit concrete operations and retain their handles; Relays does not read subscription/publication demand through owners, traits or closures. consumers read public operation snapshots, not a shared relay mutex.
- the relay packet defines frame/transport contracts and the retained handles it needs. the WebSocket implementation depends on Relays, never the reverse. stale attempts cannot mutate current work. EOSE is recorded as a wire fact but cannot erase pending or failed preceding acceptance. external I/O must not hold state locks or block unrelated connections behind one acceptance.
- relay work uses explicitly supplied authentication/signing choices through the existing boundary; this packet does not redesign session identity, signer capability admission, or publication completion/removal. necessary caller migration must preserve current behavior rather than silently settle those questions.
- the existing durable-delivery attachment retains each send handle until recording its result commits. retain small terminal state, not active socket work or an unbounded global receipt queue. replacing the effect loop must not discard results or introduce a second active execution path; volatile uncommitted receipts are not crash-durable.

## questions deferred to integration

| question | why it does not block these foundations | where it must be settled |
| --- | --- | --- |
| accepted values versus related pending publications after transformations | inert descriptions and accepted-value operations do not need a mixed result container | public retained-query snapshot and pending integration |
| intended-relay eligibility before and after signing | relay protocol outcomes and accepted-event filters remain distinct facts | publication/query membership integration |
| when unspecified event fields become fixed | pure query and transport work consume supplied records; neither chooses draft contents | publication admission and signing preparation |
| local acceptance versus app-defined delivery completion | relays report outcomes, routers calculate destinations, neither retires queue entries | publication lifecycle and completion policy |
| unknown signer support and lost signing responses | foundations use the current explicit signing boundary without adding admission/recovery rules | session/signing and publication integration |
| durable retirement/removal point and interrupted commits | transport cancellation can be implemented without promising durable queue retirement | publish-queue transitions and persistence |
| one versus multiple signing bindings per identity | no new login/session registry is introduced in these packets | session API contract |
| scope naming, defaults and receipt-only attachment behavior | descriptions preserve per-query choices; the unsettled app-facing policy is not selected here | scoped facade and retained-read membership |
| exact/broader recent-check reuse | actual request outcomes and query descriptions can exist without this optimization | a later bounded reuse change after its policy is approved |
| full store-backed owner observation and whole-Fava shutdown/reopen | the shared primitive has a real in-memory value and does not require a new store cache or failure fallback | a separate owner/store integration contract, not the first observation delivery |

these questions can be delayed, not treated as resolved or hidden behind TODO behavior in an allegedly complete public API.

## proposal requirements

use the supplied `openspec-propose` workflow and configured schema. create all required artifacts in the assigned change only. preserve an existing capability path when reusing it; existing unarchived specs are historical reference, not unquestioned requirements. identify already-implemented pieces rather than manufacture work.

each plan states prerequisites, the real production files it would affect, existing consumers that must migrate, interfaces shared with another packet, and what is explicitly deferred. no new spikes, benchmarks, project-code edits, commits or apply invocation. if the boundary cannot be implemented without choosing a deferred behavior, report that precise blocker rather than choose it.

## review and start order

plans may be drafted concurrently. that does not make all implementations independent.

review the observation contract first, then query descriptions and their relationship to observation. review pure routing against the chosen query interface. review relay I/O against observation and existing durable-delivery integration. resolve duplicate ownership or incompatible shared interfaces before approving either plan involved.

the implementation order is the narrowed observation packet → autonomous relay I/O → query extraction → pure routing. relay I/O supplies document operations and initial-response/acceptance history that the query adapter cannot reconstruct from missed notifications. this order also serializes shared subscriptions/Fava edits; parallel drafting is not parallel uncontrolled implementation. do not apply the old monolithic change alongside these packets or begin the final app/publication/session cutover until its deferred contracts are decided.

the corrected associated-input Router and live-value lifetime are planning contracts, not compiler results from the earlier API spikes. implementation tasks must verify the actual types and runtime behavior. no new mock spike or broad benchmark suite is required by these plans.
