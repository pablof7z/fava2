# Fava API convergence

agreed direction for the app-facing API. examples describe proposed Rust interfaces, not production implementations. the compiler-checked subset and its limits are recorded below; other examples remain illustrative. `API-EXPLORATION.md` contains the broader exploration and unresolved choices; this file records agreement rather than every candidate mechanism.

[`API-CONTRACT-PROPOSAL.md`](API-CONTRACT-PROPOSAL.md) now proposes concrete resolutions for the five remaining contract areas; [`API-IMPLEMENTATION-PLAN.md`](API-IMPLEMENTATION-PLAN.md) maps them into implementation and existing OpenSpec revisions. those new choices await approval and do not silently amend this agreement record.

## Compositional initialization

routers are supplied as a collection. stores are configured together, with distinct named purposes. initialization does not force the app into a standards/preset package that chooses its relays, signers, privacy rules, or storage.

```rust
let fava = Fava::new()
    .routers([
        routers::outbox(indexers),
        routers::hints(),
        routers::fallback(fallback_relays),
    ])
    .stores(Stores {
        event_cache,
        publish_queue,
    })
    .auth_policies(policies)
    .build()?;
```

factory functions can return a common router value so heterogeneous implementations fit an ordinary Rust array. this is representation adaptation, not hidden policy selection. custom router implementations remain supported. the typed `Stores` struct is the Rust counterpart of a named object literal.

## Implementation organization and Rust namespaces

implementations can be grouped by responsibility in the repository:

```text
crates/routers/outbox/
crates/routers/fallback/
crates/stores/event-cache-redb/
crates/stores/publish-queue-redb/
```

public module paths are idiomatic Rust: `fava::routers` and `fava::stores`, with optional re-exports of the implementations. `Fava` remains a type; it does not contain nested Rust namespaces such as `Fava::Routers`.

Cargo package names remain explicit regardless of directory layout. optional exports must not force every router/store backend into every application. no SQLite implementation is implied by a proposed path or constructor.

## Sessions, identity, and acting scope

keys are identities, not accounts. the app-facing vocabulary is sessions, login, selected session, and session-scoped actions.

```rust
let alice_session = fava.sessions().login(
    PrivateKey::parse(nsec)?,
)?;

let observer_session = fava.sessions().login(
    ReadOnly::parse(npub)?,
)?;

let alice = fava.with_session(&alice_session);
let signed = alice.sign(builder).await?;
let publication = alice.publish(other_builder).await?;
```

login establishes local session access. it does not automatically authenticate to relays. a session can be read-only. `with_session` binds actions without switching the app's selected session. switching sessions cannot change the author of accepted publishing work.

`snapshot()` reads once; `live()` follows changes to the same underlying value. query dependencies can follow selected-session identity without an alternate reactive-query API.

## Scoped queries and publishing

apps construct query descriptions through `fava.query()` or a configured view made by `fava.scoped(Scope { ... })`. scope settings are supplied together as an argument, not replaced by required chains of per-query setters. the view shares the same Fava, stores, and running work; it is not another runtime or execution API. constructing a query starts no work. `subscribe` retains and executes it.

agreed configuration-argument shape, with a compiler-checked candidate field representation:

```rust
let selected = fava.scoped(Scope {
    relays: Some(vec![relay1, relay2]),
    reuse_checks: Some(hour),
    from_stores: true,
    use_relays: true,
    only_those_relays: true,
    ..Default::default()
});

let sub = fava.subscribe(selected.query().kinds([1]))?;
let publication = selected.publish(builder).await?;
```

relay selection applies to acquisition for reads and delivery for publishing. cache use, recent-check reuse, and received-relay restrictions apply to reads. configuring those together is intentional; publishing does not perform a cache read or use a read check to suppress delivery. cache use defaults on.

the ordinary unscoped form is `fava.subscribe(fava.query().kinds([1]))`. scopes remain per query, not global overrides of the dependency graph. an explicitly empty relay selection is an error when relay acquisition is enabled or when publishing. omitted selection means automatic routing; discovery temporarily finding no destinations is not an explicitly empty selection. local-only reads need not name a relay. exact override rules still need definition. the compiled candidate uses `Option<Vec<RelayUrl>>`: `None` permits automatic routing and `Some(vec![])` preserves the explicit-empty case. a plain vector alone could not represent that distinction.

`from_stores` is the proposed replacement spelling for `with_cache`, reflecting both accepted-event and publish-queue storage. the name is not yet separately confirmed; it is not an additional setting or alias.

## Reactive query composition

fixed and reactive inputs use the same query language. author inputs supplied as an array of author-producing queries form a deduplicated union:

```rust
use fava_nip02 as nip02;

let sub = fava.subscribe(
    selected.query()
        .kinds([1])
        .authors([
            nip02::followed_by(
                fava.sessions().current().public_key().live(),
            ),
            nip02::followed_by(other_pubkey),
        ]),
)?;
```

the retained subscription updates when the selected session changes or either identity's accepted follow list changes. a missing selected session contributes no authors from its branch; it does not erase the fixed identity's branch or create an unrestricted author filter. unsigned follow-list drafts remain pending edits, not accepted follow answers.

the outer query's scope does not overwrite nested query scopes. locally cached follows can therefore determine authors for an outer feed acquired from selected relays. the combined spike compiles the fixed-key/live-key follows union and independent nested scopes. it also accepts direct `.authors([public_key])` without interpreting that key as a follows lookup. bare `authors([])` needs an element type; a typed empty collection compiles. these descriptor/type checks do not prove reactive evaluation or deduplication at runtime.

## Bounded memory for recent checks

when a qualifying recent check is available, that query does not create a relay subscription for the covered work. this does not stop it from receiving matching incoming events acquired by other subscriptions. a query can therefore initiate no relay subscriptions and still update live. its own relay-acquisition decision is separate from observing qualifying changes. neither another query's acquisition nor a later incoming event fabricates a new completed check for this query.

reuse is evaluated when a query attaches and when its inputs change. an age deadline alone does not start a skipped relay subscription or trigger automatic refresh. matching incoming events from other subscriptions still update the query.

a shared memory budget bounds retained recent-check records. filter size and associated bookkeeping matter, not just entry count. eviction forgets a check, not cached events; a later query may ask again even within its permitted check age. reuse is not a guaranteed cooldown.

use an existing suitable cache for retention and eviction rather than implement an eviction algorithm in Fava. the particular crate and budget are not selected. Fava still determines filter coverage and applicable authentication conditions; the cache does not decide those semantics.

## Partial signer capabilities

signing, NIP-44 encryption/decryption, and other cryptographic operations are not an all-or-nothing capability. the app can inspect which operations a session's signer supports and whether supported operations are currently available.

unsupported is distinct from temporarily unavailable. advertised support is not a promise that a future invocation will succeed or that the user will consent. publishing a new draft through a read-only session fails immediately with an unsupported-operation result, before creating a publish-queue entry. a supported signer that is temporarily unavailable instead leaves accepted publishing work queued. read-only access does not masquerade as a signer that will eventually become ready. exact capability method names and the complete operation inventory are not fixed by the examples.

## Ordered constructable authentication policies

Fava can ship independently constructable policies, and applications can supply their own. policies run in declared order:

- a returned decision is final for that evaluation;
- no decision continues to the next policy;
- an asynchronous policy decision is awaited before deciding whether to continue;
- an explicit final fallback can reject when no preceding policy decides.

ordering has real meaning: a reject policy placed after an accepting policy cannot veto that earlier decision. there is no hidden global allow/deny precedence.

“user's relays” in the proposed standard policy refers to the user's NIP-65 relay list. each policy defines which session and which list entries it considers. it does not mean relays belonging to followed users or an arbitrary discovery indexer.

## Factual query reports

queries report actual source state and protocol outcomes, not application judgments such as `Loading`, `Ready`, or `Incomplete`.

a retained query makes its current items and sources observable. source reports can show chosen relays, pending connection attempts, requests awaiting EOSE, EOSE for the current request, authentication state, and exact REQ rejection messages. nested supporting queries remain attributable rather than flattened into misleading relay-wide flags.

EOSE belongs to a request and its connection/work revision, not permanently to a relay URL. cached items can remain visible while some sources are connecting or have refused work. the application decides how to present those outcomes.

per-relay counts of new/known/superseded events are not required. if relay1 returned an older event for a coordinate and relay2 returned a newer one, relay1's response is older than the version now known locally. this observation does not require a remote-cache consistency subsystem or event counters.

## Queued publishing and retention

`Outbox` remains the established Nostr routing term. the proposed publishing responsibility is named `PublishQueue`, with a `publish_queue` store slot rather than another use of `outbox`.

the queue durably retains unfinished publishing work, including enough intent and materialization state to resume it without changing the author or an already signed event. it is not a permanent delivery-history archive. work that is still unpublished remains available for inspection and explicit app removal rather than disappearing silently.

publish-queue storage also supplies queryable local pending records to ordinary subscriptions. publishing a kind-1 draft while offline must make it visible in a matching subscription, including while a remote signer is unavailable. the unsigned draft remains in the publish-queue store, not the accepted-event cache. the app does not separately query and merge the two stores.

pending records are identified as pending, not presented as signed events. once signed and accepted locally, an event can enter the event cache before relay acknowledgement; the queue still retains unfinished delivery work. the subscription replaces the draft representation without duplicating the item. disabling local-store input excludes pending drafts. for relay-restricted queries, the user proposes admitting a pending draft when its intended delivery relays overlap the query's permitted relays, provided the implementation cost is modest. that proposed rule is pending-item eligibility, not received-event provenance. adapter matching/indexing APIs, unknown draft fields, and the cost of that eligibility rule remain under examination.

an app can define publication completion with one app-wide function of current publishing state, supplied when constructing Fava. that function also applies to recovered queue entries after restart; the app supplies it again, and no closure is persisted or restored per publication. the default requires successful acceptance by two distinct relays, or all provided relays when only one was provided, and never completes with zero successful relays. an app can instead require acceptance by relay1, relay2, and at least one additional distinct relay. the function decides completion; it does not alter the recorded relay outcomes.

automatically routed work cannot complete before the routers provide a finished result for its current routing inputs. the user's outbox example is EOSE for the kind-10002 supporting reads for the intended recipients. this is completion of the current discovery work, not a claim that relays returned all globally existing events. fallback delivery may progress earlier, but early relay acceptances do not make unfinished discovery complete. the current stated interpretation retains the one-relay exception only for an explicitly selected sole relay; allowing one automatically discovered relay after discovery finishes is a distinct policy, not silently substituted in the spikes.

once work meets the routing and publication-completion conditions, its entry leaves durable queue storage; its completed receipt may be retained in memory only. receipt survival across restart and perfect permanent delivery history are not required. the spike compiles a generic `PublishSettings { done_when: move |state| ... }` literal with a struct-level `Fn(&PublicationState) -> bool` bound, avoiding a parameter annotation for an inline closure. the complete state fields and representation of finished/failed routing work remain design work; callback placement and reinstallation on restart are settled.

the queue exposes a readable current collection and change notifications, plus per-entry observation. an app can show a pending-count button, open the queue, inspect each item's signer/routing/relay outcomes, and provide actions without reconstructing state from notifications. removing pending work is a deliberate operation, not the consequence of closing its UI. it cannot undo an event already sent or accepted remotely. explicit removal is agreed; its exact API, coordination with in-flight work, and failure handling remain to be designed.

## compiler-checked subset

[the combined API-only example](spikes/api-contract/combined/examples/app.rs) compiles with real `nostr` 0.45.3 types and a non-generic app-facing `Fava`. private erasure preserves heterogeneous initialization without public boxed-future signatures for custom async auth policies. publication futures capture draft authorship before polling, are `Send + 'static` from temporary scoped/session views, and return handles with snapshot/live types. query item types distinguish accepted values from pending publication handles. session switching retains earlier logins; native signed-event input preserves its author/id/signature without a selected session.

[the spike results](spikes/api-contract/README.md) record independent verification: 28 ordinary tests plus one compile-fail doc test. names and detailed signatures invented for the prototypes are candidates, not automatically agreed additions. in particular, the example's `Login` wrapper is not approval to replace the simpler login inputs above.

these checks do not establish real notifications/reactivity, routing/EOSE, network authentication, store interfaces/I/O/recovery, queue durability, matching behavior, source reports, complete publishing-state snapshots, every signer operation, or performance. the live values and stores are placeholders. the fresh-build callback fixture proves configuration shape, not recovery. the larger document is not claimed to compile in its entirety.

## Boundary of agreement

the scoped-object and reactive-composition shapes above are agreed. before promoting them to an exact API contract, resolve:

- remaining scope defaults, replacement/override rules, and field representations; the explicit-empty error and distinction between own acquisition and shared incoming events are settled;
- conditional pending-item eligibility under relay restrictions, matching unknown draft fields, and exact accepted/pending item types; disabling local-store input excludes pending items;
- remaining check-containment and retention rules; evaluation on attachment/input changes, no age-expiry refresh, and continued observation of matching incoming events are settled;
- exact completion-callback and routing-result types, final work cutoff, removal/retry transitions, and interruption or uncertainty while committing queued work; one app-wide function applies after restart and routed completion waits for finished discovery;
- remaining operation-specific signer outcomes and Rust types/signatures; immediate rejection of read-only draft publishing is settled.

lossless list-edit conflict handling, pagination, and NIP-29 `previous` timeline references are explicitly out of scope for this first API contract. no automatic selection, construction, or checking of `previous` references is included. caller-supplied tags remain untouched; a relay requiring references may reject a group publication. preserving unrecognized tags/content during ordinary edits remains required; these exclusions do not permit data loss.

the bounded API-only Rust type/inference check is complete for the subset above. it is not approval to implement the production library or its runtime. no compatibility aliases or commits are implied by this record.
