# app-facing API contract proposal

**review status: unresolved structural choices remain.** this draft is not ready for promotion. pending-result composition, origin eligibility across signing, event-field preparation, completion policy and interruption rules are under review. [`API-FOUNDATIONS.md`](API-FOUNDATIONS.md) identifies work that does not depend on settling them.

an app can describe reads and publications once, observe their current state, and recover from failure without driving Fava's internal work.

this completes the five open contract areas with explicit architectural choices. it preserves the agreements in `API-EXPLORATION-CONVERGED.md`; the resolutions below are proposals for approval, not claims of earlier user agreement. the combined Rust spike proves the common calling shapes, not every signature below or their runtime implementation. performance findings do not change this contract.

## 1. scope is a complete value, not an overlay

use the existing explicit argument: `fava.scoped(Scope { ... })`. a configured view shares the original Fava and changes no existing query or publication.

| field | proposed default | meaning |
| --- | --- | --- |
| `relays` | `None` | automatic routing; `Some(relays)` bypasses all routers |
| `from_stores` | `true` | include qualifying accepted events and pending publications already stored locally |
| `use_relays` | `true` | permit this read to acquire events from relays |
| `reuse_checks` | `None` | no recent-check reuse unless an age is supplied |
| `only_those_relays` | `false` | do not restrict accepted items by their received-relay origins |

`from_stores` replaces `with_cache`; there is no alias. `relays` remains `Option<Vec<RelayUrl>>`. relay order is not meaningful and duplicate URLs do not create distinct destinations.

applying `scoped` again replaces the complete scope. omitted struct fields take `Scope::default()`, not values from the previous view. `with_session` preserves scope; `scoped` preserves the bound session. this removes field-by-field inheritance and unset/false distinctions from the API.

queries capture their own scope when constructed. an outer query never rewrites a nested query, including a default-scoped follows query. changing or dropping a configured view does not change descriptors already built from it. construction and cloning start no work.

operation boundaries apply these rules:

- relay-enabled reads and publishing reject `Some([])` before retaining or enqueueing work. automatic discovery returning no destinations is not this error.
- local-only reads may use `Some([])` or omit relays entirely.
- `only_those_relays = true` requires an explicit relay set for reads. with an explicitly empty set and relay acquisition disabled, nothing has a qualifying origin. automatic routing does not silently define a changing origin restriction.
- publishing uses only `relays`. the other fields govern reads and neither suppress delivery nor alter publication completion.
- `from_stores = false` excludes old stored results and all unsigned pending items. it does not create another accepted-event store. new qualifying receipts after attachment can admit an already-known event ID.
- disabling this read's relay acquisition does not stop it observing qualifying receipts acquired by other work. both source switches off therefore means no initial stored items and no own relay requests, not a permanently frozen empty result.

store-disabled read membership begins at attachment. two attachments at different times may have different item membership while sharing the same relay work. an event's earlier receipt is not transferred to a newer replacement event. only Events' current winners are eligible; receipt tracking does not expose superseded versions.

**trade:** scope replacement is less convenient than cascading overrides, but has one predictable meaning. explicit origin restrictions avoid tying stored-item eligibility to a changing routing result.

## 2. accepted values and pending publications remain distinct

retain the compiled result shape: `QuerySnapshot<T>` contains `QueryItem::Accepted(T)` or `QueryItem::Pending(Publication)`, plus source state. pending entries are publication handles, never fabricated signed events or fabricated values of `T`.

pending matching uses only fields already fixed for that publication:

- every constrained field must be known and match. an unknown constrained field does not match; an unconstrained unknown field does not matter.
- the captured author, kind, content and caller-supplied tags can be matched before signing.
- no timestamp is invented to satisfy a time filter. an event ID is usable only after a complete unsigned candidate fixes the fields from which that ID is calculated.
- a kind/author query can show an unsigned offline post. a `since` query cannot show it while its timestamp is unknown. an ID lookup does not show unrelated drafts merely because their IDs are unknown.
- pending matches do not supply author values or routing discoveries. `filter_map` and `flat_map` callbacks interpret accepted events only; their source queries can still expose pending publication handles separately.

an event limit applies to accepted-event selection, not the number of values produced by a projection or the number of pending publications. eligible pending entries do not consume accepted-event slots. the combined snapshot is not a promised chronological feed; the app orders its presentation without Fava inventing timestamps for drafts.

for `only_those_relays`, use intended-destination overlap for pending eligibility. the queue's current committed intended destinations must intersect the explicit permitted set. unknown destinations and an empty intersection do not match. this is not received-relay provenance, and must not be displayed as receipt by a relay.

this adopts the requested overlap rule as a proposed contract: use the destinations already owned by the publication, not another discovery mechanism or store. expose a derived pending record to subscriptions and add one intersection check. the completed benchmark establishes ordinary pending fan-out only; it does not measure this intersection. an unexpectedly expensive implementation is grounds to revisit that implementation, not quietly broaden matching.

Events owns accepted-event truth; the publish queue owns drafts, signed candidates and intended destinations. subscriptions combine their readable states. a derived pending record may contain a publication ID, handle, known fields, intended destinations and candidate event ID; apps do not construct or register that record.

once the signed event is accepted locally, the query replaces the pending representation without a duplicate frame. the signed candidate ID is recorded before Events acceptance, so the merge can recognize the same publication even if the two owners' notifications arrive in either order. independently incoming events remain subject to ordinary Events rules.

**trade:** unknown-field matching is deliberately conservative. it avoids speculative matches and a third public result category, at the cost of hiding a draft from a filter it cannot yet satisfy.

## 3. reuse means a qualifying earlier check, not completeness

reuse can avoid starting covered relay requests. it never synthesizes a new EOSE, proves global absence, or prevents an otherwise live query from observing qualifying incoming events.

a retained check records the actual relay, normalized wire filter, applicable authentication view, completion time and any known truncation. record it only after EOSE and after all preceding event-acceptance work has resolved successfully. a rejection, failed connection, failed acceptance or interrupted initial response is not a completed check.

proposed first-version eligibility:

1. the relay and currently applicable authentication view match. unresolved or incompatible authentication does not qualify. never infer current authentication from a missed or historical notification.
2. the check finished within the caller's allowed age. age is measured from that completion, not from an event timestamp.
3. the response was not explicitly reported truncated or otherwise unsuccessful. reaching the requested `limit` alone is not a failed check of that exact request.
4. either the normalized wire filter is identical, including any limit/search/extension fields, or one broader checked filter covers it under the rules below. do not combine partial records to invent broader coverage.

exact-filter reuse means only “we asked this same question recently.” it remains available for limited filters; it does not assert that every matching event was returned.

broader-filter reuse is stricter: the checked request must have no effective limit known from either the request or relay description, and neither filter may contain search or unsupported extensions. containment then means the new filter implies every constraint of the checked filter:

| constraint | required relationship |
| --- | --- |
| authors, kinds, IDs | the new allowed set is a subset of the checked allowed set; an omitted checked constraint is unrestricted |
| tag predicates | every checked tag constraint exists in the new filter with a subset of its allowed values |
| `since` | the new lower bound is no earlier than the checked lower bound |
| `until` | the new upper bound is no later than the checked upper bound |
| search or unsupported extensions | identical whole-filter reuse only; do not infer broader coverage |

an explicit empty author input is match-none, never an omitted author constraint. multiple wire filters are assessed separately; uncovered work still runs. callback identity is not a wire-filter constraint and does not prevent sharing its underlying read.

reuse is evaluated on attachment and changed effective inputs, including relevant authentication changes. age alone causes no refresh. a change of inputs can make an earlier decision inapplicable; the new inputs receive their own decision. already-running compatible relay work remains shareable independently of this cache.

retain checks only for work whose consumers opted into reuse. retained records may outlive those consumers so reopening a view can benefit. one finite weighted cache per Fava bounds this memory; use an existing cache implementation. eviction forgets a check, not an event, and may cause a repeat request sooner than the supplied age. no minimum retention or guaranteed cooldown is promised. the cache crate and numeric budget are implementation choices, not additional app configuration required by this contract. records need not survive restart.

source snapshots distinguish an earlier check reused from a request that actually reached EOSE now. report the earlier check's time and scope, not an invented completion of new network work.

**trade:** limited and extended filters can reuse an identical check, but cannot establish broader coverage in this version. this retains the inexpensive exact-match case without pretending a capped answer covered a narrower author's results.

## 4. publication completion and removal have a cutoff

### admission and identity

`publish` accepts an unsigned `EventBuilder` or an exact signed `Event` and asynchronously returns a retained `Publication`. draft authorship is captured when the future is created, before its first poll. later session selection cannot change it. signed input preserves its author, ID and signature and requires no selected session.

successful admission means queue intent is committed, not that signing, local event acceptance or relay delivery has completed. routing can start after admission; destination changes commit before their corresponding sends. the queue, not its observers, retains unfinished work.

use one `PublicationState` for `Publication::snapshot()`, its live value, and the completion function's argument. do not keep a separate reduced callback state that disagrees with the displayed state. it includes:

- stable publication ID and captured author;
- original draft or exact signed candidate, and any locally accepted event ID;
- publication lifecycle and current signing state;
- explicit selection or the current routing result and its input revision;
- committed intended destinations and per-relay attempt/outcome state;
- distinct relays known to have accepted this exact signed event;
- any local failure or uncertain commit, without converting it into relay rejection.

these are current state, not an unbounded attempt-history archive. relay success for this event is not erased by unrelated failures. a new delivery attempt is explicit state; it does not mint a new publication identity.

### routing and the completion function

routing reports `Pending`, `Finished`, or `Failed` for its current inputs, with each contributor's result and failure available. cached discoveries may supply destinations while required initial reads are pending. a contributor finishes after its declared initial work finishes; a qualified reused check can satisfy that initial read. failure is not an empty successful discovery.

automatic publication completion requires `Finished` for the current routing inputs. `Failed` does not satisfy that requirement, even if fallback delivery succeeded. this is the conservative proposed resolution: fallback may deliver early, but cannot conceal failed discovery. the cost is retaining some partly delivered work until an explicit resume, relevant input change, or removal.

one build-supplied `PublishSettings { done_when: ... }` function applies to current and recovered work. it receives `&PublicationState`, returns `bool`, and uses immutable captured configuration. it is reevaluated on relevant state changes, not by a timer. it does not perform I/O or mutate publication state. Rust's struct-level function bound preserves the demonstrated inline closure inference; private erasure keeps `Fava` non-generic.

the default requires two distinct successful relays, or the sole explicitly selected relay, and never completes with zero successes. automatic discovery finishing with one relay does not acquire that exception. a custom function owns its acceptance criterion; do not impose the default threshold on it or reinterpret its decision as a relay acceptance. every completion function still waits for successfully finished current automatic discovery.

completion is a state transition, not a callback notification:

1. evaluate against one publication revision and, where applicable, one current routing-input revision.
2. if either changed before the cutoff, discard the stale decision and process the changed state. do not retry on a timer.
3. reserve `Finishing`. no new signing, destination additions, event-acceptance submissions or delivery attempts may begin for this publication.
4. settle owned in-flight storage operations and durably retire the queue entry. only a known committed retirement makes it `Completed`.

input changes accepted before the cutoff invalidate the old routing result. changes after the cutoff cannot extend that publication's destination set. sends already issued may still succeed; retiring the entry cannot retract them. callbacks or late results cannot resurrect retired work.

### removal and resume

keep one removal operation: `publish_queue.remove(publication_id).await`. do not add a competing removal method on the observation handle.

removal reserves `Removing`, prevents new work and detaches the publication's discovery and send demand. already-issued external work may finish; its completion loses permission to start new publication work. serialize durable deletion after earlier owned storage writes so a late write cannot recreate the entry.

success means the entry is known not queued and cannot originate new work. removal is idempotent when it is already absent. it does not prove the entry never existed, retract accepted events, or turn a previously completed publication into an unpublished one. an existing handle ends in `Removed` only when this removal retired its unfinished work; a previously `Completed` handle stays completed.

use `publish_queue.resume(publication_id).await` for an explicit new attempt at a stopped local step, not a new publication. it preserves author, intent, fixed candidate and publication ID. it may ask again after signing rejection, or restart failed discovery/delivery still needed by that publication. it does not resend to already successful destinations, reopen retired work, or repair a failed store owner in place. changing signed content, timestamps or tags requires a new deliberate publication.

stop/resume decisions required after restart are publication state and must commit before renewed work begins. a prepared signing attempt whose outcome was lost is stopped as interrupted after restart; explicit resume may issue a new ephemeral signing request for the same fixed candidate. no signing future, request ID or remote request association is persisted or reconstructed. unsigned work known only to be waiting for access can still wake automatically when that access returns.

retained subscriptions also expose `resume()` for failed acquisition still needed by their current query. publication discovery uses that same restart operation, not a private query path. resume does not refresh successfully completed work merely because its age increased; already-active work is not duplicated.

### commit outcomes and interruption

| store outcome | app-visible result and permitted work |
| --- | --- |
| committed admission | return the publication; its unfinished work may progress |
| proven aborted admission | return an error; no work was accepted and no delivery may start |
| uncertain admission | return an error carrying an observation handle with the attempted publication ID; freeze affected work, never claim it was not accepted |
| proven aborted completion/removal | keep the entry visible with the local failure; do not silently resume sends after a requested cutoff |
| uncertain completion/removal | retain visible uncertainty; neither successful retirement nor safe retry may be claimed |

current lifecycle names are `Queued`, `Finishing`, `Removing`, `Completed`, `Removed`, and `Stopped(reason)`. `Queued` means committed unfinished work; its signing/routing/relay states say what is progressing or waiting. failed or uncertain writes stop the affected owner; they are not relay failures. uncertainty identifies the operation whose commit is unknown. a locally known uncertain admission remains visible in the queue's collection as stopped with admission uncertainty, but is not supplied to ordinary queries as an admitted pending draft. its error also carries the observation handle; successful admission cannot be asserted.

dropping an action future after its command has been submitted does not prove cancellation or rollback. the owner resolves the submitted operation and publishes the result when possible. dropping a publication observer never cancels durable work.

store recovery is shutdown followed by a new Fava over reopened stores. old handles retain readable final snapshots and closed observation; they never rebind to new owners. shutdown does not wait for remote delivery or unanswered signer/policy prompts, but cannot report stores released while owned writes are unresolved. app-owned session restoration supplies signing access for recovered authors. signed work is never rebuilt with new bytes.

completed receipts may be memory-only. absence after restart means only that no unfinished entry was found; it does not prove no acceptance, no previous completion, or no explicit removal. there is no automatic republish-on-absence path and no exactly-once delivery promise.

## 5. signer operations are explicit and ephemeral

first-version operation inventory: event signing, NIP-44 encryption, and NIP-44 decryption. each has independently readable/live state: `Unknown`, `Unsupported`, `Available`, or `Unavailable(reason)`. `Unavailable` means support is known but the operation cannot currently be attempted; `Unknown` does not mean unsupported.

proposed public inspection is `session.operations().snapshot()` / `.live()`. its `OperationStates` value has `signing`, `nip44_encryption`, and `nip44_decryption` fields, each an `OperationState`. no operation registry is supplied by the app.

the proposed action signatures, stated in English rather than claimed as compiled declarations, are:

| method on Fava or a session-bound view | inputs | awaited result |
| --- | --- | --- |
| `sign` | native `EventBuilder` | native `Event` or `OperationError` |
| `nip44_encrypt` | native peer `PublicKey` and plaintext string | encrypted payload string or `OperationError` |
| `nip44_decrypt` | native peer `PublicKey` and payload string | plaintext string or `OperationError` |

the returned futures own their inputs, capture the acting session at creation, and can be sent to an app task without borrowing a temporary view. no selected/bound session returns `NoSession`; a closed assembly returns `Closed`. the other `OperationError` cases are `Unsupported`, `Unavailable`, `Rejected`, `InvalidInput`, and `Failed`, as defined below.

| call or condition | contract |
| --- | --- |
| direct signing | takes a complete builder, captures the session before polling, returns a verified signed event; creates no queue entry, event-store acceptance or delivery |
| NIP-44 encryption | takes the peer public key and plaintext; returns the encrypted payload |
| NIP-44 decryption | takes the peer public key and payload; returns plaintext or an explicit failure |
| unsupported operation | return `Unsupported`; a read-only draft publication fails before enqueueing |
| unknown signing support | do not enqueue; return `Unavailable` explaining that support is not known, rather than claiming permanent lack of support |
| known-supported but unavailable signing | a draft publication may be admitted and wait; a direct crypto call returns `Unavailable` rather than creating durable work |
| user rejection | return/report `Rejected`; a queued publication requires explicit resume before asking again |
| invalid operation input | return `InvalidInput`; this is not a reason to reject unrelated event tags or discard caller content |
| other operation failure | return/report `Failed` with its cause; do not silently reinterpret it as unavailable or unsupported |

availability is permission to attempt, not promised success or user consent. after admission, lost, unknown or currently unsupported access leaves the publication waiting for suitable signing access; it does not revoke its durable intent. rejection and other operation failures instead stop that attempt until explicit resume. signer state changes wake waiting queued work; neither the app nor Fava polls availability. an in-flight operation may wait for a response and use an honest deadline. direct crypto futures are ephemeral and get no durable request IDs or restart protocol.

returned signatures and their association with the requested author and fixed event contents are checked before local acceptance or sending. an external signer cannot silently change those contents. once an unsigned candidate has been fixed for signing, resume preserves it; an already signed event is never regenerated.

proposed simplifying session rule: one registered session per public key in a Fava. re-login for that identity deliberately replaces its access in the same session record; selecting another identity never does. logout removes signing access without deleting accepted publishing intent. replacement/logout invalidates outstanding requests using the old access; late answers cannot resume those requests. already persisted signed events remain deliverable without that access. the app restores the appropriate access for that identity after restart. this gives recovered work one unambiguous signing binding, at the cost of not selecting among several simultaneous signers for the same identity. it does not restrict simultaneous work by different identities or persist the app's secrets.

## observation and ownership across the contract

`snapshot()` reads the current value without starting new work. `live()` observes the same value and establishes its initial snapshot and change cursor without an attachment gap. notifications may coalesce; consumers read state rather than reconstruct it by replaying messages. snapshots do not expose a borrowed lock that can hold up writers.

a subscription retains its query and dependencies. its live views retain that subscription while needed. dropping the last retaining view releases only its work; independently retained consumers remain active. publication live views only observe work already retained by the queue. explicit shutdown overrides observation lifetimes.

different publications and relay connections can progress independently. a signer may serialize requests required by its own transport or UI, but an unanswered request does not hold a Fava state lock or stop unrelated identities and relays. external I/O and application callbacks run outside state locks; state revisions decide whether their results still apply.

query source reports keep connection attempts, authentication, request rejection, EOSE and reused checks distinct. do not add `Loading`, `Ready`, `Incomplete` or an event-count reporting subsystem. source failures do not turn a query into proof of absence.

queries describe; routing calculates; subscriptions retain query and route execution; relays own protocol work; Events owns accepted events; the publish queue owns publication intent and progress; Fava assembles these responsibilities. routers consume the same query machinery as applications. supporting reads must supply non-circular acquisition, such as explicit bootstrap relays or store-only queries; no private alternate query executor is introduced.

## deliberate exclusions

no compatibility aliases, automatic list rebasing/conflict handling, pagination, automatic NIP-29 `previous` construction/checking, universal query serialization, semantic comparison of arbitrary closures, permanent publication receipts, exactly-once network delivery, or in-place store-owner healing. ordinary edits preserve unknown tags and content. these exclusions do not authorize data loss.

## implementation acceptance cases

1. nested scopes remain independent; replacing a view's scope resets omitted fields to defaults, while session binding survives.
2. explicit-empty validation differs correctly between publishing, relay-enabled reads and local-only reads. store-disabled attachments do not inherit old receipts.
3. offline unsigned kind/author matches appear; unknown constrained timestamps/IDs do not; pending overlap uses intended destinations without claiming receipt.
4. signing/local acceptance replaces the pending row without duplication regardless of notification order.
5. exact limited-filter reuse is distinguished from broader containment; tests cover every supported constraint, explicit truncation, incompatible authentication, eviction, and unchanged age with no automatic refresh.
6. changed routing inputs invalidate stale completion; failed discovery is not empty successful discovery; automatic one-relay routing does not get the explicit-only exception.
7. completion/removal racing signing, sends and storage cannot resurrect work. proven-aborted and uncertain commits remain distinct through shutdown/reopen.
8. readonly/unknown/unavailable/rejected signing follow the admission table; session switching does not retarget drafts; exact signed inputs need no login.
9. clone/drop/shutdown behavior preserves independent consumers and final readable snapshots without retaining active work after shutdown.

## promotion

`API-IMPLEMENTATION-PLAN.md` records the earlier proposed integration mapping, now held pending resolution of the structural review. the prior agreement record remains unchanged apart from its link to this proposal; disputed choices here are not promoted to user agreement or production implementation authority. the separate foundation plans do not decide these choices by implication.
