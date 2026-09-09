# Fava API exploration

an app describes what it wants, retains the answer, and observes it change. it does not assemble query plans, drive publication stages, or translate relay messages into application truth.

this document follows one small TUI app: switch sessions, change feed filters, read threads and groups, edit follows, publish, and deal with unavailable signers and relays. rendering is deliberately incidental.

**proposed API throughout.** the Rust examples illustrate a proposed DSL, not today's production API. a subset is now compiler-checked in `spikes/api-contract/combined/`; this entire document is not claimed to compile. imports, error return types, and repeated setup are omitted. `draw`, `ui`, and configuration loading belong to the example app, not a hidden Fava package. protocol namespaces introduced here are proposed names, not a commitment to a crate per NIP. struct literals and fluent calls demonstrate intended behavior; only the linked spike cases provide Rust type proof. this document is exploratory; it does not authorize implementation or amend OpenSpec. agreed portions are recorded in `API-EXPLORATION-CONVERGED.md`; proposals below must not override that record.

concrete resolutions for the remaining contract areas are proposed in [`API-CONTRACT-PROPOSAL.md`](API-CONTRACT-PROPOSAL.md), with implementation and OpenSpec revision mapping in [`API-IMPLEMENTATION-PLAN.md`](API-IMPLEMENTATION-PLAN.md). they are proposed decisions, not retroactive user agreement or a claim that this entire exploration is implementable unchanged.

## 1. What the app should have to learn

| operation | meaning |
| --- | --- |
| `fava.query()` | construct an unretained query in this Fava view; it starts no work |
| `fava.subscribe(query)` | retain a changing answer and start the work its current description requires |
| `observable.snapshot()` | read what is true now |
| `observable.live()` | get a live reference for composition or observation |
| `fava.with_session(session)` | bind actions to that session without switching the app |
| `fava.publish(builder).await` | durably enqueue publishing work using the selected session |
| `fava.publish_queue()` | inspect queued work and observe it change |
| `fava.with_session(session).sign(builder).await` | obtain a signature without publishing |
| `fava.scoped(scope)` | derive a configured view that shares this Fava's owners; its `.query()` and `.publish(builder)` use the applicable scope settings |
| protocol functions such as `followed_by` and `metadata_of` | express Nostr meaning using ordinary query/building primitives |

all queries are reactive. fixed keys and kind numbers are constant inputs, not a different query category. no `ReactiveQuery`, `EventSelection`, `EventSelectionTemplate`, `ValueField`, `tag_scalar`, or `ValueSet` appears in the app DSL.

`Query<T>` describes results of type `T`; `Subscription<T>` retains them. most callers never write either type parameter. `Input<T>` is an app-owned changing value. `Live<T>` is an independently observable reference to a changing value, not another owner of it.

protocol functions return ordinary queries or event builders. they do not configure global defaults, acquire signers, start subscriptions, or hide a mandatory runtime. a developer can use a protocol function, alter its query, or write the ordinary query directly. `fava.scoped(scope)` is a lightweight configured view, not another assembly: configured and unconfigured views share the same Events, subscriptions, relays, publish queue, check records, and lifetime. Building a query through either view is inert; only `subscribe` retains it and creates demand.

## 2. Init: explicit choices, one assembly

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

`event_cache` and `publish_queue` are app-selected implementations with different responsibilities. accepted-event storage retains event knowledge; the queue retains unfinished publishing work, not a permanent archive of delivery history.

factory functions return a common router value so heterogeneous implementations fit a Rust array without boxing at every app call site. they do not select policies for the caller. the typed `Stores` struct supplies named configuration without pretending Rust has JavaScript object literals.

implementations can be organized as `crates/routers/outbox/`, `crates/routers/fallback/`, `crates/stores/event-cache-redb/`, and `crates/stores/publish-queue-redb/`. public module paths are `fava::routers` and `fava::stores`, optionally re-exporting implementations. a Rust type named `Fava` cannot contain namespaces such as `Fava::Routers`. backend features must not force every implementation into every application.

current Fava has `RedbEventStore` and `RedbPublicationStore` with explicit `create`/`open` operations. the latter implements the older publication-history contract; it is not already a `PublishQueue` backend. the new queue contract and its backend names are proposed. first installation explicitly creates stores; failing to open an existing store must not silently create an empty one. SQLite is a possible backend, not an implementation claimed by this document.

router contribution class determines fallback behavior, not arbitrary first-success order:

- the outbox router discovers authors' write relays and recipients' read relays from accepted NIP-65 relay lists. `Outbox` retains its established Nostr meaning.
- hints use supplied references and known event occurrences.
- fallback contributes when ordinary policies have no chosen destination, including while discovery is pending.
- app-relay routing can contribute configured relays as ordinary destinations for every automatically routed operation.

adding nonempty app relays means fallback generally has no work to do. the library must not quietly treat app relays as fallback or indexers as destinations.

this example targets native Rust inside an active Tokio runtime with I/O and time enabled, normally supplied by `#[tokio::main]`. synchronous `.build()` validates that requirement before starting work and returns `BuildError::NoRuntime` if it is absent. it never returns an apparently functional instance with inert background work. opening databases can block; initialization happens before the interactive screen starts.

normal networking starts automatically from retained work. the native build defaults to the WebSocket implementation from `fava-transport-websocket` and native HTTP(S) execution for NIP-11 documents. an alternative transport remains selectable; a build without the native backend requires an explicit selection. browser/executor portability is outside these examples.

an app does not install a codec or drain an effects queue. no default relay set, authentication consent, signer, or storage path is invented by a standards package. section 12 defines the ordered constructable authentication policies supplied as `policies`.

## 3. Sessions: snapshot, live binding, fixed action

keys are identities, not accounts. a session represents this app's access to an identity, including read-only access or an attached signer. login is local; it does not automatically authenticate to relays.

```rust
let alice_session = fava.sessions().login(
    PrivateKey::parse(alice_nsec)?,
)?;
let bob_session = fava.sessions().login(
    ReadOnly::parse(bob_npub)?,
)?;

let alice = alice_session.public_key(); // a key for event predicates
let bob = bob_session.public_key();

fava.sessions().switch(&alice_session)?;

let key_now = fava.sessions().current().public_key().snapshot();
let selected_key = fava.sessions().current().public_key().live();
```

`key_now` is `Option<PublicKey>` captured now. `selected_key` follows the selected session's public key. the app owns persistence of login choices and signer/secret material; Fava does not persist secret keys on the app's behalf. the exact login-input and session-handle types remain proposed.

```rust
let alice_actions = fava.with_session(&alice_session);
fava.sessions().switch(&bob_session)?;

let publication = alice_actions.publish(builder).await?; // still Alice
```

switching sessions changes live queries, not existing publication authors. unscoped `fava.publish(builder)` captures the selected session when the operation is created, not at an arbitrary later future poll. publishing a new draft through a read-only selected session fails immediately, before creating a publish-queue entry. an unsupported operation is distinct from temporarily unavailable signing access.

```rust
let signed = fava.with_session(&alice_session).sign(builder).await?;
```

signing creates no publish-queue entry, network delivery, or accepted local event. this ephemeral operation reports unsupported, unavailable, refusal, and operation failure distinctly. a durable queued publication can wait for temporarily unavailable supported signing access. a read-only session must not be described as a signer that will eventually become ready.

signer capabilities are operation-specific: event signing, NIP-44 encryption, and NIP-44 decryption are separate capabilities. applications can inspect support and current availability, and observe availability changes. neither capability support nor a `can_*` result guarantees that a future invocation succeeds or that a user consents. the complete operation enum/method spelling is not settled here.

submitting an already signed event preserves its author/id/signature and does not require a logged-in session for that author:

```rust
let publication = fava.publish(signed_event).await?;
```

no selected session makes an unscoped unsigned submission fail before acceptance. switching sessions later never rewrites the key fixed in accepted work. publishing a new unsigned draft through read-only access fails before enqueueing with an unsupported-operation result, not a transient availability state.

## 4. A feed whose filters come from the TUI

```rust
let visible_kinds = Input::new(vec![1_u16, 6, 16]);

let other_pubkey = carol_session.public_key();
let feed_query = fava.query()
    .kinds(visible_kinds.live())
    .authors([
        nip02::followed_by(fava.sessions().current().public_key().live()),
        nip02::followed_by(other_pubkey),
    ])
    .limit(100);
let feed = fava.subscribe(feed_query)?;
```

when the user changes the kind selector:

```rust
visible_kinds.set(vec![1, 1111]);
```

when the user changes sessions:

```rust
fava.sessions().switch(&bob_session)?;
```

the app does not reopen the feed in either case. an accepted update to Bob's follows also changes the author set automatically.

`Input` exists because the TUI owns the kind selection. it is not required for fixed values:

```rust
let alice_posts = fava.subscribe(
    fava.query().kinds([1]).authors([alice]),
)?;
```

an omitted `authors` predicate means unrestricted authors. an explicitly supplied empty author set means no matches. the array above unions its `followed_by` branches and deduplicates resulting public keys while retaining each branch reactively. a missing selected session empties only the current-session branch, so Carol's branch continues to contribute authors; if it is the only branch, the feed has no authors and never becomes a global feed. an empty selected kinds list likewise means no matches rather than all kinds.

if follows discovery is still pending, an empty feed reports that outstanding dependency. if the session is deliberately unset, there is no session-dependent work to acquire. neither situation is inferred merely from `items().is_empty()`.

### What happens internally

```text
selected session + kind input
  → follow-list query
  → understood p-tag public keys from accepted follow-list winners
  → feed query
  → relay-list supporting queries on explicit indexers
  → current destinations
  → concrete relay reads
  → Events acceptance
  → updated feed snapshot
```

this describes dependencies, not a serial pipeline. cached results and usable destinations are available while other discovery is unresolved. queries for the same supporting work share retained evaluation with app-created queries. route computation has no private relay-query door.

following someone while offline can update this feed once a local signer produces the new list and Events accepts it locally; relay acknowledgement is not required. if signing is unavailable, the follow action is pending, and the accepted follow list still drives the feed. pending list drafts do not masquerade as accepted discovery answers.

## 5. Render current items and factual sources

```rust
let snapshot = feed.snapshot();
draw_feed(snapshot.items());
draw_sources(snapshot.sources());
```

`items()` presents one entry per visible action. an entry is either an accepted typed value with its underlying event, or a pending publication with known draft fields and publication identity. pending content does not become a fake signed `Event` or relay-authored metadata.

the publish-queue store also supplies queryable local pending records: a stored kind-1 draft can match an ordinary subscription while offline and waiting for a remote signer. it does not need to enter the accepted-event cache or become a signed event first. subscriptions combine eligible accepted and pending items; the app does not merge two subscriptions. `PublishQueue` owns pending changes and notifications; adapter matching/indexing details remain to be designed. after signing and Events acceptance, the accepted event may be cached before relay acknowledgement while the queue retains unfinished delivery work, without duplicating the displayed item.

there is no library `Loading`/`Ready`/`Incomplete` reducer. the app receives source state and decides how to present it. the ordinary source report identifies:

- current chosen relays and outstanding routing discovery;
- connection attempts and reads awaiting initial EOSE;
- EOSE received for each current effective request;
- authentication waiting, decisions, and protocol outcomes;
- exact relay `CLOSED`/REQ rejection messages;
- local store failure, query preparation failure, or explicitly skipped acquisition.

these are current readable facts, with independently observable changes. an EOSE is qualified by the query's effective filter/work revision and connection attempt; it is not a permanent property of the relay URL. a source skipped under recent-check reuse must say which earlier completed check justified skipping, rather than inventing a new EOSE.

cached items remain visible when a source disconnects or refuses work. empty items do not establish completion or absence. no selected session means the corresponding author input is empty, while unresolved follow-list discovery remains visible as a separate dependency.

source inspection exposes query structure, declared live dependencies, exact supporting inputs, route choices/reasons, and actual transformation inputs/outputs. callback bodies remain opaque. queries containing live references or callbacks are not promised serializable.

if relay1 returns an event for a coordinate at timestamp 1 and relay2 returns timestamp 2, relay1 returned an older version than the app now knows. that statement is valid; it need not be weakened into speculation. it still does not establish a permanent assertion about the relay's later contents. per-relay novelty/superseded counters are not part of the required API.

## 6. One observation pattern, including a minimal TUI loop

```rust
let mut feed_updates = feed.live();
let mut session_updates = fava.sessions().current().public_key().live();
let mut condition_updates = fava.condition().live();

// This fragment is the app's run_screen, returning Result<Exit, AppError>.
loop {
    let condition = fava.condition().snapshot();
    if condition.is_failed() {
        return Ok(Exit::StorageFailed(condition));
    }
    draw_feed(feed.snapshot());
    draw_session(fava.sessions().current().public_key().snapshot());

    tokio::select! {
        changed = feed_updates.changed() => {
            if changed.is_err() { return Ok(Exit::Closed); }
        }
        changed = session_updates.changed() => {
            if changed.is_err() { return Ok(Exit::Closed); }
        }
        changed = condition_updates.changed() => {
            if changed.is_err() { return Ok(Exit::Closed); }
        }
        command = ui.next_command() => {
            match command {
                Command::Kinds(kinds) => visible_kinds.set(kinds),
                Command::Session(session) => fava.sessions().switch(&session)?,
                Command::Quit => return Ok(Exit::Quit),
                other => dispatch_app_action(&fava, other)?,
            }
        }
    }
}
```

`ui.next_command` and `dispatch_app_action` represent the app's normal command handling, not proposed Fava facilities. the latter schedules the asynchronous action examples below and reports their result to the app; it does not wait for durability/signing inside this rendering loop. a real app must keep processing input while an action is awaiting a store or signer. no routing or recovery logic belongs in that dispatcher.

`.live()` attaches observation before the initial `.snapshot()`. each live handle owns its own notification cursor; cloning one must not make observers steal updates from each other. `.changed()` awaits a signal, not a timer. channel closure means the observed lifetime ended.

coalesced changes are fine: a fresh snapshot supplies the latest complete state. snapshots carry revisions and relevant input revisions for diagnostics, without claiming an atomic snapshot of the whole application. no idle redraw or periodic refresh loop is necessary.

dropping one subscription handle releases only its interest. another feed, profile pane, or route can retain shared reads. dropping the last observer does not necessarily drop the subscription itself; retained subscription handles determine work lifetime.

## 7. Typed queries without codecs or projection registration

```rust
let followed = nip02::followed_by(
    fava.sessions().current().public_key().live(),
);

let people = fava.subscribe(
    fava_nip01::profiles_of(followed.clone()),
)?;

let saved_groups = fava_simple_groups::saved_by(followed);
let group_metadata = fava.subscribe(
    fava_simple_groups::metadata_of(saved_groups),
)?;
```

`profiles_of` proposes `Query<Profile>`; `metadata_of` proposes `Query<GroupMetadata>`. the compiler infers the corresponding subscription types. no app-supplied codec, projection registration, or kind/type string is needed.

metadata for a NIP-29 group is authored by its relay. the followed people in this example identify whose saved groups to read, not the authors of metadata events. the group query supplies the host occurrence restriction and current relay-author qualification.

queries remain composable:

```rust
let friends_in_group = fava.subscribe(
    fava_simple_groups::messages_in(selected_group.live())
        .kinds(visible_kinds.live())
        .authors(nip02::followed_by(
            fava.sessions().current().public_key().live(),
        )),
)?;
```

here `selected_group` is an app-owned `Input<Option<SimpleGroup>>`. no selected group means no matches. the protocol function supplies group meaning; the caller supplies additional predicates. `.kinds` and `.authors` do not silently remove group identity or provenance restrictions.

### The escape hatch is the same query language

```rust
let custom = fava.subscribe(
    fava.query()
        .kinds([9999])
        .tag("t", ["rust"])
        .authors([alice]),
)?;
```

`.tag` here means an actual Nostr tag predicate, not an internal scalar operation. an app implementing its own event kind can add a pure typed interpretation with `Query::filter_map`; malformed/unrecognized content can produce no typed item while the underlying accepted event remains available to ordinary queries. this is optional extension work, not mandatory setup for established protocols.

### Prove that a protocol package has no private door

this is the proposed implementation shape of `followed_by`, not code every app writes:

```rust
pub fn followed_by(
    authors: impl Into<Query<PublicKey>>,
) -> Query<PublicKey> {
    Query::new()
        .kinds([3])
        .authors(authors)
        .flat_map(|record| {
            record.event().tags.iter().filter_map(|tag| {
                let row = tag.as_slice();
                if row.first().map(String::as_str) != Some("p") {
                    return None;
                }
                PublicKey::from_hex(row.get(1)?).ok()
            }).collect::<Vec<_>>()
        })
}
```

`Query<PublicKey>` can describe constant keys, a live optional/set input, or keys derived from accepted events. proposed `From` conversions for fixed arrays and live optional/collection values make the call sites above possible. `.authors` consumes that typed query; it does not need to know which form produced the keys.

`flat_map` is a pure per-accepted-event interpretation. Events has already selected accepted replaceable winners. subscriptions keeps outputs associated with their source event, removes them when that winner is replaced/deleted, and deduplicates values when materializing an author predicate. the callback does not fetch, store, sign, retain a subscription, or run for an unsigned draft. it must not capture mutable app state; pass that state as a declared live dependency instead.

the parsing here is genuinely NIP-02 meaning, not generic execution plumbing concealed in another package. another protocol author has exactly the same public `Query`, `filter_map`, and `flat_map` primitives.

this deliberately gives up universal query serialization and semantic comparison of callbacks. a closure cannot become serializable or comparable merely because it is pure. ordinary filter/value nodes normalize structurally; a callback node instead has a process-local identity retained by cloning its query. clones share that transformation's execution. independently constructed closures are not assumed equivalent, even if their source text looks identical. they can still share normalized underlying event queries and relay work, but may perform duplicate local transformation work.

inspection shows the node, its declared dependencies, source events, outputs, and revisions—not a structural description of arbitrary Rust code. an app restores saved UI settings and rebuilds its queries on startup rather than persisting executable query objects. require deterministic callbacks as an API contract; do not pretend purity can be enforced by the type system. the API-only spike checks the common input conversions and independent scopes. retained source associations and custom interpretation lifecycle still need runtime work; neither compilation nor those future checks make closures serializable.

## 8. per-query scope: stores, relays, and check reuse

the scoped-view shape is agreed; local-store input defaults on, while the remaining defaults and execution semantics remain exploration. `from_stores` is the suggested replacement spelling for the earlier `with_cache`, not an independently confirmed public name. source settings belong to each constructed query, not to `subscribe` as a global switch for a dependency graph. `subscribe` retains and executes the already-described graph.

```rust
let selected = fava.scoped(Scope {
    relays: Some(vec![relay1, relay2]),
    reuse_checks: Some(hour),
    from_stores: true,
    use_relays: true,
    only_those_relays: true,
    ..Default::default()
});

let feed_query = selected.query()
    .kinds([9999])
    .authors([
        nip02::followed_by(fava.sessions().current().public_key().live()),
        nip02::followed_by(other_pubkey),
    ]);
let feed = fava.subscribe(feed_query)?;
```

`selected` is a configured view over the original Fava, not another runtime or mutable configuration owner. it shares all owners and retained work with `fava`. `selected.query()` remains inert; `subscribe` is the operation that retains it. an outer configured view never rewrites any nested query scope, whether default or explicitly configured. the fixed-key and live-key forms follow the same rule.

relay selection applies to read acquisition and to publication delivery. `from_stores` (suggested spelling), `reuse_checks`, and `only_those_relays` are read settings: publishing through `selected.publish(builder)` uses its relay selection, but does not read local stores or suppress delivery because of a completed read check. the combined spike compiles the same scope object for both operations; publishing consults its relay selection, not its read settings.

the compiled candidate uses `Option<Vec<RelayUrl>>` for the relay field; the field spelling and complete scope contract remain proposed. an omitted relay choice means automatic routing and remains distinct from discovery temporarily finding no relays. an explicitly empty relay set is an error whenever relay acquisition is enabled or the scope publishes; it is only a deliberate no-acquisition read input when acquisition is disabled. scope replacement/override rules, including interactions between nested scopes and convenience setters if any remain, are not settled.

### The axes are different

| axis | meaning |
| --- | --- |
| `from_stores` (suggested; earlier spelling: `with_cache`) | whether local accepted matches and pending drafts are eligible |
| `relays` | which relays to acquire from, explicitly or through automatic routing |
| `only_those_relays` | whether results need an observed occurrence on the selected relay set |
| acquisition mode / `reuse_checks` | whether and when a request is made, including possible reuse of a sufficiently recent covering check |

all network events still go through signature verification and Events acceptance. disabling cache use is not permission to bypass storage or create a second event truth. a successful `OK` acknowledgement is not a received-event occurrence.

for concrete explicit relay sets, the candidate behavior is:

| configuration | intended behavior |
| --- | --- |
| local stores on, no acquisition, only R | reactive local accepted matches whose occurrences include a relay in R; no REQ; pending matching under relay restrictions is only the conditional proposal below |
| local stores on, acquire now, not only R | local accepted matches plus acquisition from R; local matches need not originate in R |
| local stores on, reuse if recent, only R | eligible local accepted matches; independently reuse or refresh relay/filter coverage |
| local stores off, acquire now, only R | no preexisting local replay or pending drafts; admit qualifying responses received for this selection after attachment |
| local stores off, no acquisition | deliberately no event acquisition/result input and no pending drafts, not a validation error |
| local stores off, check reuse | may yield no items; neither check reuse nor local-store availability silently overrides the caller's choice |

local-store-only queries remain reactive to local changes caused elsewhere. local-store-disabled queries exclude pending drafts and need a different accepted-event membership rule: a known event received again for this read must be eligible even if Events acceptance is idempotent and increments no revision. that requires retaining receipt membership for the read, not just filtering by the event's original insertion time. this is additional state, not free boolean sugar, but can refer to Events-owned records rather than copy events into another store.

pending drafts remain local intent, never received provenance. conditional on an acceptable matching/indexing cost, the user proposes admitting a pending draft under `only_those_relays` when its intended destinations intersect the selected relay set. that is a proposed convenience rule, not a claim that any selected relay received the draft, and it does not apply when local-store input is disabled. accepted-event interpretations and discovery continue to exclude unsigned drafts.

**Current-source finding, not agreement or implementation of the proposal.** Publications already supplies pending projections and revision notifications to Subscriptions. `PublicationState::destinations()` already exposes acquired intended destinations, but `PendingProjection` does not carry them; the current pending matcher rejects every `OnlyFrom` selection. Implementing the conditional intersection proposal would therefore expose/use that existing destination state and add a match condition, rather than introduce another event store or notification subsystem. Current recomputation scans raw query selections against every pending projection; the added matching cost is unmeasured.

the scoped object is the sole illustrative form for explicit relays in these app examples. a nonempty `relays` list is an explicit bypass of automatic routing; its behavior is agreed only at that level. the explicit-empty error above is settled; remaining defaults, acquisition modes, scope replacement, and override rules remain open and must not be filled in by implicit flag merging.

### Reusing a broader completed check

suppose relay1 completed this initial request 30 minutes ago:

```text
kinds: [0], authors: [pubkey1, pubkey2]
```

and the new query asks both relay1 and relay2 for:

```text
kinds: [0], authors: [pubkey1]
```

with a proposed “asked within one hour” policy, relay1 may reuse the earlier check if that completed request covers the new predicate under the reuse rules. relay2 is queried unless it has its own matching check. receiving zero events followed by EOSE still establishes that the initial request phase ended; it is not the same as timeout, `CLOSED`, or disconnection before EOSE.

for a retained live query, a satisfied reuse check skips creating a relay subscription for that relay/filter. the query remains reactive to qualifying incoming events delivered through other subscriptions, including a query with acquisition disabled. reuse is evaluated on attachment and changed inputs. aging alone does not start a skipped relay subscription. reuse must not be silently treated as a permanent completed source, a timer-polling loop, or proof that the relay holds all matching contents.

this is request suppression based on a recent check, not proof of complete relay contents. NIP-01 EOSE does not guarantee every stored matching event was sent; NIP-11 permits default caps, and NIP-67 optionally reports `finish`, `more`, or `auth`. a policy demanding completeness would need stronger conditions. requiring NIP-67 `finish` for every recent-check reuse would solve a stronger problem than the user's example and exclude ordinary relays; it is not proposed as a mandatory dependency. reports must preserve the actual hints received instead of upgrading plain EOSE to complete coverage.

the record is per relay and effective filter, with completion time and the applicable authentication/visibility conditions. record completed initial acquisition only after preceding incoming events have finished acceptance. the check-reuse decision is separate policy: it compares that fact to the caller's requested age. no permanent flag saying “this pubkey is fresh” belongs on the event itself.

`limit` matters. a broad author query capped at a small result count may have filled its limit with another author's events. its EOSE does not prove the narrower author's answer was acquired. exact-filter recent-check reuse remains meaningful as “we asked this same question”; broader-filter reuse should initially exclude effective limits known from the request or relay document unless sufficient coverage can be established. include kinds, ids, tag predicates and time bounds in containment, not just authors. unknown internal relay caps still prevent a completeness guarantee even for a request with no explicit limit. do not reuse a check from an incompatible authentication view merely because relay and filters match.

### Cost and bounded support

a useful first implementation needs retained per-relay completed-check records and a conservative filter-containment predicate. one Fava assembly shares a bounded record-memory budget across its configured views and can scan candidates initially, adding author/kind indexes only if measurement justifies them. storage cost scales with the number and size of retained normalized filters; lookup cost scales with candidate records and predicate size. eviction forgets the check and can cause an earlier requery; it never makes a false recent-check claim. use a suitable existing cache implementation for retention and eviction rather than implement an eviction algorithm in Fava, but the cache crate and budget remain unresolved.

arbitrary query-DAG equivalence, proving coverage of every limited filter, and permanent acquisition-history storage are not necessary for the example. if local event-cache eviction invalidates records needed by the intended reuse, invalidate the check or reacquire rather than suggest that a recent check guarantees an available local answer.

the agreed time contract evaluates reuse when the query attaches or its inputs change. there is no age-expiry refresh and no timer that starts a skipped relay subscription merely because a remembered check has aged. observation of qualifying incoming events continues independently.

### Automatic routing remains independent

ordinary queries without an explicit scope continue to route automatically. router-declared support uses the same query machinery with explicit acquisition, so discovery cannot recursively require its own undiscovered destinations. recent-check reuse can suppress eligible support requests without changing that bootstrap rule.

when newer accepted relay lists arrive, feeds adjust acquisition and queued publications may gain destinations. publication completion is an app-defined predicate over current publication state, rather than permanent retention of every acquired destination. its default requires successful acceptance by two distinct relays, or the sole explicitly provided relay, and never completes with zero successful relays. automatically routed work also waits for a finished result from its current routers; the outbox example is EOSE for the relevant kind-10002 supporting queries. that does not imply global completeness. the stated interpretation retains the explicit-only one-relay exception; accepting one automatically discovered relay after discovery finishes is a different policy.

fallback remains usable while discovery waits. a chosen destination, an accepted empty relay list, absence from queried sources, and failed discovery remain different reported outcomes. NIP-65 routing is not authentication consent, encryption, or proof that content is private.

## 9. Publish: immediate local intent, observable later outcomes

```rust
let publication = fava.with_session(&alice_session).publish(
    EventBuilder::new(Kind::TextNote, "hello from the train"),
).await?;
```

the proposed `publish` is asynchronous because committing durable intent can block. the await covers committing the intent to `PublishQueue` and registering its routing work, not signing, Events acceptance, network discovery, authentication, or delivery. current Fava publication methods are synchronous; this is a deliberate proposed change, not a claim about existing code. durable I/O runs outside the TUI's rendering task, and the app uses the returned handle for subsequent progress.

success means the complete publishing intent was committed to `PublishQueue`. it does not mean signed, accepted by Events, or accepted by a relay. a matching subscription can immediately show the pending draft with its stable publication id.

while work remains unpublished, the queue retains its intent and enough progress to resume remaining obligations, including the fixed author and exact signed candidate once one exists. it is not a permanent log of every send attempt. the app supplies one app-wide completion predicate at Fava construction; after restart, the newly supplied function also governs recovered queue work. no per-publication closure is persisted. the default requires successful acceptance by two distinct relays, or the sole explicitly provided relay, and never completes with zero successful relays. automatic routing must also have produced a finished current result before completion. once those conditions are met, the item leaves durable queue storage and can retain an in-memory receipt. an app can choose a stronger acceptance criterion without changing recorded relay outcomes.

```rust
let mut publication_updates = publication.live();
draw_publication(publication.snapshot());
```

the TUI adds this live handle to its normal event selection when a delivery screen is open. publication progress continues if that screen closes.

publication snapshots expose, without collapsing them:

- the fixed author and original intent;
- waiting for signer, materializing, locally accepted, or failed materialization;
- the signed event when available, without inventing one beforehand;
- destinations and current relay outcomes for unfinished work;
- an in-memory receipt after the queue item is retired as published;
- storage failure separately from relay refusal.

accepted and pending representations correlate through publication id and materialized event id. a feed does not display both or flicker through a gap. malformed external tags remain preserved in the original event rather than disappearing during typed interpretation.

explicit destinations are selected through the same scoped view used for reads:

```rust
let selected_relays = fava.scoped(Scope {
    relays: Some(vec![relay_a, relay_b]),
    ..Default::default()
});
let publication = selected_relays.publish(builder).await?;
```

the view retains the selected relay settings and shares Fava ownership; it does not modify the builder or add event tags. perform content/tag edits before `publish`. the selected session is still captured for an unsigned publication; a session-scoped and a relay-scoped view must compose without a second publication path, though the exact Rust receiver/type spelling remains unproved.

a signed event can likewise be published through the scoped view without altering its signature. relay selection is shared source/destination configuration, not a claim that reads and publications have the same Rust input type.

### The pending-publishing button and queue screen

```rust
let queue = fava.publish_queue();
let mut queue_updates = queue.live();

draw_pending_count(queue.snapshot().entries().len());
draw_queue(queue.snapshot().entries());

// On a queue change, read the same snapshot again.
// A selected entry uses the ordinary publication handle:
let selected = queue.entry(publication_id);
```

`entry` returns the retained publication handle when that work is still queued. its snapshot exposes why it is waiting or stopped: signing support/availability, route discovery, connection, authentication, refusal, or store failure. the queue's notifications update the count and list; the app does not reconstruct membership from an event log.

an explicit removal is proposed:

```rust
queue.remove(publication_id).await?;
```

successful removal durably removes the pending item and prevents new work from it. it is not a published receipt and cannot retract a write already sent or undo a remote acceptance. failed removal remains visible; it must not disappear only from the UI. retry/resume actions for specific local stops still need named transitions rather than a generic retry that blindly republishes.

retirement after publication removes the durable queue row, then exposes its memory-only receipt and closes that item's further publishing work according to the completion rule. failure or uncertainty committing removal cannot be hidden by showing the item as safely absent. after restart an accepted event remains in Events if that backend retained it, but a receipt for its finished publishing operation need not exist.

### Sign, but do not publish

```rust
let signed = fava.with_session(&alice_session).sign(builder).await?;
```

routing does not apply to signing. a scope is not carried in the event builder, so signing uses the ordinary builder rather than silently treating relay selection as signing configuration. whether a scoped view exposes `sign` or requires the unscoped/session view remains an API-shape question; either form must not make a read check or destination choice affect a signature.

### Inspect the route without forcing every screen to do so

```rust
let route = fava.publication_route(publication.id())
    .expect("this publication uses automatic routing");

draw_route(route.snapshot());
let route_updates = route.live();
```

this proposed lookup returns the same retained route, not a second discovery operation. an explicit-destination publication has no automatic route. the routed publication's handle is registered before `Fava::publish` returns, including while unsigned; discovery can still be unresolved or failed.

a durable acceptance cannot be undone merely because route preparation fails. the publication remains inspectable with its route failure. how this immediate registration integrates with the lower-level publication API is an unresolved ownership detail listed in section 17, not permission to add a privileged publication path.

### A stressful but ordinary sequence

Alice publishes while offline and her remote signer is unavailable. fallback relays are already known. her intent and fallback destinations commit; the draft appears locally; no wire event exists yet. switching the TUI to Bob does not change Alice's author.

when Alice's signer becomes available, the event signs and enters Events. the feed replaces its draft representation without waiting for a relay. while the item remains queued, an indexer can reveal Bob's inbox and Alice's outbox, adding destinations. each usable relay progresses independently. authentication on one connection does not block the other relays. automatically routed work waits for a finished current routing result before the app-wide completion rule can retire it. the function supplied when rebuilding Fava applies to recovered work; no per-item closure recovery is needed. final work-cutoff mechanics still need definition. the older permanent routed-publication lifetime is not assumed.

if a relay accepts but committing required pending-progress or queue removal fails, the publish queue freezes. Fava retains that already-terminal send result for inspection, stops publication route execution and withdraws unfinished publication send interests; retaining a completed result must not keep new transmission alive. independently retained app reads can continue if Events is healthy. a socket write already in flight cannot be undone or described as definitely unsent.

no further signing, event-acceptance submission, destination commit, or delivery retry originates from the failed publish queue. stale completions cannot restart it. after explicit shutdown/reopen, an unrecorded acknowledgement can lead to resending the same signed event id; this is not an exactly-once network guarantee. section 14 specifies how the app replaces failed handles rather than assuming they heal.

## 10. Read a thread; reply, quote, repost

an event selected in the feed is an accepted target, including its exact event and known occurrences. the user selects a snapshot of that target; a later session or feed change cannot quietly change what the composer replies to.

```rust
let thread = fava.subscribe(
    fava_nip10::thread_of(target.clone()),
)?;

let reply = fava.with_session(&alice_session).publish(
    fava_nip10::reply(&target)?
        .content("this is the point I wanted to answer"),
).await?;

let quotation = fava.with_session(&alice_session).publish(
    fava_nip18::quote(
        &target,
        "worth reading alongside this discussion",
    )?,
).await?;

let repost = fava.with_session(&alice_session).publish(
    fava_nip18::repost(&target)?,
).await?;
```

these are protocol construction functions, not alternate publish methods. the normal session, durability, routing, pending display, authentication, and delivery rules still apply.

NIP-10 text-note replies and NIP-22 comments are not interchangeable. `fava_nip22::reply` supplies comment semantics for those targets. a future generic reply operation must explicitly dispatch according to the target rather than pretend every event is a kind-1 thread. the NIP-10 example intentionally starts from a text note.

quoting adds the appropriate NIP-18 `q` tag and a visible `nostr:` reference alongside the caller's text. it is not a reply and does not inherit reply-thread `e` markers. this is why `quote` takes the text as an argument rather than constructing a reference which a later content setter silently replaces. addressable references and references to one exact event version remain distinguishable.

reposting uses kind 6 for kind-1 notes and kind 16 for other kinds. protected events are referenced without copying their contents into the repost. an addressable repost can refer to the coordinate; reposting a specific version without that coordinate requires the full event content under NIP-18. this must not become a way to leak a protected version: refuse construction when the requested combination cannot satisfy both constraints.

relay hints are hints, not a choice of publication destinations. if construction genuinely requires a hint and no unambiguous one is known, ask the caller for one:

```rust
let target = target.with_relay_hint(chosen_hint);
let builder = fava_nip18::repost(&target)?;
```

this does not mean `fava.scoped(Scope { relays: Some(vec![chosen_hint]), ..Default::default() })`: one describes where to find the referenced event; the other chooses where to publish the new one. never pick an arbitrary observed relay merely to conceal ambiguity.

pending draft entries cannot serve as accepted targets. an app can keep a reply draft while the target is missing, but it must resolve the target before deriving protocol-required fields. deleted or replaced targets retain their identity in already accepted replies; current display policy can report their status.

## 11. Follow and unfollow without rewriting someone else's tags

follow mutation needs an explicit accepted base. a missing list is not automatically an empty list.

```rust
let follow_list = fava.subscribe(
    nip02::follow_list([alice]),
)?;

// Capture the exact list shown by the editor.
let snapshot = follow_list.snapshot();
let Some(base) = snapshot.latest().cloned() else {
    ui.show_missing_list(snapshot.sources());
    return Ok(()); // end this command without publishing
};
```

`latest()` here selects the accepted replaceable winner for the single author, not the last notification received. if no base is available, the app shows discovery status. creating a first list is a separate deliberate action; a relay timeout must not erase existing remote follows by authoring a fresh empty base.

once the editor has a base:

```rust
let followed = fava.with_session(&alice_session).publish(
    nip02::follow(&base, [bob])?,
).await?;

// A later action, using the latest accepted base shown by the editor.
let unfollowed = fava.with_session(&alice_session).publish(
    nip02::unfollow(&latest_base, [bob])?,
).await?;
```

`latest_base` is resolved in a later editor invocation using the same snapshot/missing-list branch. it is not the stale pre-follow list. `show_missing_list` is app UI, not a Fava operation that creates or selects a base.

following adds the intended public-key tag idempotently. unfollowing removes the intended follow entries. unrelated tags, unrecognized values, relay hints on other entries, and content survive. neither operation rebuilds a kind-3 event solely from the keys the parser understood.

read `followed_by` from accepted local event truth, so offline local signing can update dependent feeds immediately after local acceptance. a pending unsigned list remains a pending edit, not routing or follow-list truth.

### First-contract boundary for list edits

this initial design is an explicit-base edit, not an automatic multi-device merge. two edits built from the same base can replace each other's intent. ordinary edits must losslessly preserve unrecognized tags/content; lossless list-edit `CONFLICT` handling, conflict UX, rebasing, and merge design are explicitly out of scope.

batch editing may use one builder for the editor's selected additions/removals and must preserve unknown content. its precise mutation spelling remains proposed, but ordinary lossless preservation is required in this first contract.

a newer remote winner can arrive during editing. Fava cannot guarantee knowledge of the newest remote version or prevent another device from publishing concurrently. the first contract neither requires a conflict UI nor selects an automatic rebase/merge policy. no generic `follow(bob)` facade silently chooses a base and overwrites the rest.

## 12. Authentication: ordered policies and plain decisions

```rust
let policies = [
    auth::blocked_relays(blocked_relays),
    auth::nip65_relays(),
    auth::prompt(ui.clone()),
    auth::reject(),
];
```

these are proposed constructable policy values, not hardwired application rules. common factories return one policy value type, while custom implementations remain possible. policies execute in order: a decision ends evaluation, no decision continues, and an asynchronous policy is awaited before its result determines whether to continue. the explicit final reject is a fallback. a reject policy placed after an accepting policy cannot veto it.

“user's relays” here means entries in that user's accepted NIP-65 relay list. each policy must document which session it uses, whether it considers read/write entries or both, and how unavailable list knowledge is handled. those details are policy implementation choices, not properties hidden in the general policy chain.

### What authentication reveals

a plain relay read such as “give me these posts” does not prove who is operating the client. if the relay asks for NIP-42 authentication and Fava signs the challenge using Alice's key, **that relay learns that the client on this connection can act as Alice**. it does not learn Alice's private key. that proof of identity was what “disclose” meant.

a read without an explicitly chosen acting session has no predetermined signing identity. that was what “unbound read” meant; the app should not need this term in its ordinary API. a policy may intentionally select the current session, use another known session, ask the user, or reject. selecting the current session is valid when it is the policy the app chose, not something the library silently adds.

for publishing, the accepted event's author constrains which signing identity can satisfy that work. switching the TUI to Bob does not make Bob's authentication satisfy Alice's already accepted publishing intent. a delayed decision captures and retains its chosen session identity; stale connection/challenge completions cannot act on newer work.

`auth::prompt` invokes an app-owned asynchronous prompt callback. the app queues the question to the TUI and resolves it with a decision or no decision; a canceled prompt's meaning must be explicit. it must not block the event loop that draws the question. this is the only rendering bridge omitted by the factory above, not a second auth workflow hidden in a package.

while policy or signing waits, cached results remain readable and unrelated relay work continues. the source report shows the actual authentication state. Alice and Bob can require separate authenticated connections to one relay URL; the app still deals with one relay identity. authentication answers are connection-scoped protocol events, not publish-queue entries or feed events.

declining ends the affected auth occasion honestly; it is not an empty relay result or a relay-wide rejection. explicit resumption of locally stopped work after changing policy remains an open publishing/query action, not a polling loop.

## 13. Simple groups: ordinary query and publication composition

### Browse saved groups and select one

```rust
let groups = fava.subscribe(
    fava_simple_groups::metadata_of(
        fava_simple_groups::saved_by(
            fava.sessions().current().public_key().live(),
        ),
    ),
)?;

let selected_group = Input::new(None::<SimpleGroup>);

let messages = fava.subscribe(
    fava_simple_groups::messages_in(selected_group.live())
        .kinds([1]),
)?;
```

`SimpleGroup` identity is the group id plus host relay. a relay-key hint or invite code can change without minting a second group. metadata, admins, members, roles, permissions, and pins can be exposed as typed protocol queries without teaching the app kind numbers 39000–39005.

relay-authored state requires an occurrence at the host and the host's current usable relay key. content reads can still include locally accepted publications before an occurrence is observed. unknown relay identity is unresolved qualification, not proof that the group has no metadata.

### Post, join, leave, and administer

```rust
let alice_group = fava.with_session(&alice_session).scoped(Scope {
    relays: Some(vec![group.host_relay()]),
    ..Default::default()
});
let admin_group = fava.with_session(&admin_session).scoped(Scope {
    relays: Some(vec![group.host_relay()]),
    ..Default::default()
});

let message = alice_group.publish(
    EventBuilder::new(Kind::TextNote, "hello everyone")
        .in_group(&group),
).await?;

let join = alice_group.publish(
    fava_simple_groups::join(&group, invite_code),
).await?;

let leave = alice_group.publish(
    fava_simple_groups::leave(&group),
).await?;

let edit = admin_group.publish(
    fava_simple_groups::edit_metadata(&group, metadata_edit),
).await?;
```

the group builder extension and management functions supply the correct group tags and host identity; the scoped view supplies the explicit host destination. the note example deliberately uses kind 1; the app can choose a different kind supported by its relay rather than accept a hidden default chat kind. they do not create a private publishing runtime. permission decisions remain relay outcomes, not a local claim that the caller is certainly an admin. the exact composition order of session and scoped views is illustrative and remains part of the Rust type proof.

an accepted join request is not proof of membership. the app observes the relay-authored members query separately. a successful metadata command is likewise distinct from the relay publishing updated metadata. do not optimistically mint relay-authored state from a user's request.

an invite is a shareable group reference plus optional invite material, not another session or another group identity. decoding it must not authenticate, auto-join, or overwrite the selected session. join is explicit.

saving/removing a group from the session's saved-group list follows the same lossless explicit-base edit rules as NIP-02 follows. receiving an invite does not silently edit that list. a missing members event is not proof of an empty complete membership list. a join response can indicate pending review or `duplicate:` for someone already joined; that is not equivalent to a generic permanent exclusion.

### Timeline references and offline group posts

NIP-29 `previous` timeline references are out of scope for this first API contract. no automatic selection, construction, or checking of those references is included. `.in_group` supplies group identity and tags, while the scoped view supplies the destination; neither acquires timeline context. caller-supplied tags pass through unchanged. a relay requiring `previous` references may reject a publication, and the ordinary publication report exposes that refusal.

relays can also refuse late group publications. local-first acceptance guarantees a durable local action, not that an old offline message remains admissible to its host. a retry must not silently change an already signed event's timestamp, tags, or id; a revised message is a new deliberate publication.

### The host is not an incidental router hint

a group query carries host identity and provenance constraints. changing acquisition relays cannot change which group it means. fetching a host-authored event elsewhere does not establish an occurrence on the host.

for group actions, `.in_group` and the management constructors supply group tags and host identity; the app selects the host destination through a scoped Fava view. add content and ordinary tags before `publish`. another host means another `SimpleGroup` and another deliberate scoped publication, not an override concealed inside the same group action. raw event construction remains available to an app implementing its own protocol choices.

### A complete reactive group screen

```rust
let friends = nip02::followed_by(
    fava.sessions().current().public_key().live(),
);

let group_choices = fava.subscribe(
    fava_simple_groups::metadata_of(
        fava_simple_groups::saved_by(friends.clone()),
    ),
)?;

let selected_group = Input::new(None::<SimpleGroup>);
let group_kinds = Input::new(vec![1_u16]);

let conversation = fava.subscribe(
    fava_simple_groups::messages_in(selected_group.live())
        .kinds(group_kinds.live())
        .authors(friends),
)?;
```

session switches change whose follows and saved groups are used. selecting another group changes the content query without replacing the handle. changing kind selection changes its event filter. host metadata and authentication can arrive later; snapshots continue to distinguish available content from unresolved state.

the UI decides whether to clear a selected group when it no longer appears among choices. that is app navigation policy, not a hidden automatic side effect of query evaluation.

## 14. Offline startup, recovery, and closing screens

opening a feed reads local Events immediately. matching pending publications are reconstructed from publish queue storage. the app need not subscribe to the publish queue merely to restart delivery. recovered unsigned work waits for its exact signer; attaching that signer wakes progress. already signed inputs keep their exact bytes and never change author on session switch.

initial publication acceptance has three materially different outcomes:

| outcome | app meaning |
| --- | --- |
| committed | publication exists durably and has a handle |
| proven aborted | nothing was accepted; retry is a new deliberate attempt |
| indeterminate | preserve the attempted publication id; reconcile queue state before retrying, without assuming that absence proves an item never completed |

an error after acceptance does not erase prior committed facts. a failed publish queue store does not keep retrying itself on a timer. its routes stop executing, their watches expose a final owner-failed state, and unfinished publication sends lose their demand. app-held route observers can still inspect the final state; they cannot keep the failed publication's discovery running. shared supporting queries remain active only for other independent consumers.

Fava retains an unrecorded terminal send result in memory until shutdown, not an active retrying send. this does not make the result durable or allow the failed store to resume in place. new action requests against that owner fail. ordinary app reads need not stop if Events remains healthy.

### Reopen is an app lifetime boundary, not handle repair

`fava.condition()` is a proposed readable/live summary derived from owner conditions. it reports which owner failed and why, and whether assembly shutdown is underway or complete. it does not own a competing copy of publication or event truth. the screen in section 6 observes it and returns an app-defined `Exit::StorageFailed` rather than attempting recovery from a feed notification.

an app-owned outer lifetime handles the user's recovery choice:

```rust
loop {
    let fava = open_fava(&settings)?;
    restore_sessions(&fava, &saved_sessions)?;
    let views = open_views(&fava, &inputs)?;

    let exit = run_screen(&fava, &views, &ui).await?;

    // Stop action submission, finish/resolve in-flight local commits,
    // stop owned network work, and release owned database sessions.
    fava.shutdown().await?;
    drop(views);
    drop(fava);

    match exit {
        Exit::StorageFailed(reason) if ui.offer_reopen(reason).await => continue,
        _ => break,
    }
}
```

these are app functions, not a recovery package: `open_fava` repeats section 2's store opens and builder; `restore_sessions` repeats section 3 from app-owned configuration/signers; `open_views` recreates sections 4, 7, and 13's subscriptions using the new session references; `run_screen` is section 6's event selection. `inputs` holds surviving TUI choices such as kind selection and selected group. `offer_reopen` is a small error-screen interaction independent of the stopped graph. reopening occurs only after an explicit user choice, never on a periodic retry.

`shutdown` is a proposed library operation, not an instruction for the app to find internal tasks. it rejects new work, invalidates stale completions, closes this assembly's query/route/network execution, and waits for owned in-flight storage operations to finish or resolve before reporting stores released. waiting for shutdown does not wait for publication delivery or a user's unanswered authentication prompt. unresolved external signing/policy work loses permission to act on this graph. if storage cannot be released safely, shutdown fails and this loop does not reopen the same files.

operation handles from the old graph retain final readable snapshots with closed change streams; they do not retain an active database session or rebind themselves to new owners. independently held raw backend handles outside the assembled Fava remain the app's responsibility to release. old session-scoped action handles reject new actions after shutdown; restore such scopes from their public keys on the new Fava.

app action tasks must observe assembly closure and report their attempted publication ids/outcomes. shutdown does not classify an indeterminate commit as aborted. a queued attempted id can be inspected after reopen, but absence is not a general proof that the operation never happened: it might already have completed or been explicitly removed, with its memory-only receipt lost at restart. the cheaper queue model gives up universal historical reconciliation by publication id. never turn that ambiguity into an automatic new publication; an app needing stronger history can retain receipts itself through ordinary observation.

live session references and queries capturing old owners are rebuilt, not silently redirected; accepted event targets and app-owned UI inputs can remain ordinary values.

this intentionally replaces the whole app graph for store recovery, even when only one owner failed. it costs reopening screens, but avoids a second in-place owner replacement and handle-rebinding protocol. until the user chooses recovery, healthy reads can remain usable in an app that chooses to keep an error banner instead of exiting its screen.

### Closing a screen is smaller than closing the graph

closing a feed releases unshared query/network work. closing a queue or delivery pane releases observation, not queued intent. explicit removal and completion retirement are separate operations. an explicit empty destination set is an error for publishing, never successful remote publication. a routed destination set can grow, but completion requires a finished current routing result plus the app-wide acceptance criterion. the stated default requires two successful relays for automatic routing; the one-relay exception is for a sole explicitly selected relay.

```rust
drop(conversation); // release just this screen's interest
drop(group_choices);

// At application exit or deliberate store recovery:
fava.shutdown().await?;
```

dropping the last Fava handle initiates the same stop process, but only awaiting `shutdown` confirms that owned work and storage have been released. observer clones cannot keep an explicitly shut-down graph running. network teardown never deletes stored intent or accepted events.

explicitly removing queued work is agreed and is not the same as dropping its observer. the removal transition still needs precise behavior for concurrent signing/sending, interrupted awaits, and failed or indeterminate store commits. retry/resume transitions remain separate unresolved work.

## 15. Other ordinary app work and honest limits

| app task | direction / boundary |
| --- | --- |
| profile editor | typed query plus explicit-base replaceable edit; preserve unknown JSON fields; same publish path |
| reactions | protocol event builder referencing an accepted event; aggregate accepted events with ordinary queries; do not silently imply one reaction per human |
| mute/block lists | protocol queries and lossless unknown-tag/content-preserving ordinary list edits; `CONFLICT` UX and merge design are outside this first contract; content filtering is separate from authentication consent and transport prohibition |
| delete own post | publish a NIP-09 deletion request; distinguish local deletion knowledge from remote relay compliance and permanent erasure |
| resolve `nevent`/`naddr` references | carry id/coordinate and supplied relay hints into the ordinary query; do not invent relay occurrences from hints |
| quote missing target | fetch through an ordinary query, show pending resolution; don't invent fields needed for construction |
| bounded timelines | `limit` constrains visible/query results, not a promise of globally complete latest events |
| older history | pagination, including timestamp ties and multiple relays, is explicitly outside this first contract; no fake universal cursor is proposed here |
| full-text search | current local query support must be verified before exposing it; relay search capability and local search are not automatically equivalent |
| media uploads | upload work needs its own lifetime and external server choice; an event can reference the resulting URL, but publish is not secretly upload |
| encrypted DMs | needs encryption/decryption, recipient discovery, and gift-wrap behavior beyond signing; not claimed supported by these examples |
| zaps and payments | need wallet/amount/receipt lifecycles; an observed receipt is not a library guarantee that an invoice was paid |
| read receipts/bookmarks | distinguish local app preferences from explicitly published protocol events |
| group forks/migrations | retain host-scoped identity; observe changed saved-group references and notify the user; never silently retarget existing publications or move membership |
| group hierarchies | current NIP-29 describes parent/child groups with independent membership; not claimed implemented here, and parent membership must not imply child access |

these are part of the breadth review, not automatic additions to this change. the DSL must leave room for them without claiming that a generic event builder already implements them.

## 16. What the design removes, and what must remain controllable

removes:

- manual subscription rebuilding when inputs change;
- a separate raw/reactive query API;
- app-authored tag extraction plans for established protocols;
- read/write relay wrapper types in common call sites;
- router-specific read paths and publication progress pumping;
- mandatory codec/projection registration for supported event kinds;
- preset packages that choose all sessions, relays, privacy rules, and storage for the developer.

retains developer control over:

- storage implementations and durability choices;
- router composition and explicit per-operation destinations;
- snapshot versus live dependencies;
- session selection versus fixed action session;
- authentication consent, selected auth session, and blocked relays;
- unrestricted local matches versus occurrences at the explicitly selected acquisition relays;
- exact edit base and lossless unknown-tag/content preservation for ordinary edits;
- subscription lifetimes, pending-state presentation, and error UI;
- custom kinds and pure typed interpretations through the ordinary query API.

protocol packages earn their existence by implementing protocol meaning. a package that merely installs a fixed bundle of these choices is not the solution.

## 17. Unresolved choices exposed by the examples

these are not settled contracts hidden behind attractive snippets:

1. **custom protocol extraction:** section 7 chooses opaque, process-local callback identity and explicitly declines executable-query serialization. prove source association, replacement, clone sharing, and Rust input conversions for follows and structured group references. do not introduce privileged extraction APIs or claim independently created callbacks are equivalent.
2. **publication route attachment:** immediate route inspection on return must use the same public acceptance path as lower-level publication callers. decide whether the assembled publication handle carries the route or Fava owns the association; do not add competing routes or a special publish door.
3. **accepted versus pending typed values:** an accepted typed value and unsigned draft are not the same type. queryable pending storage is required; define matching when draft fields are not fixed yet, adapter indexing, and an ergonomic `items()` representation without cloning pending truth. local-store-disabled queries exclude drafts. conditional on cost, intended-destination intersection under relay restrictions is proposed without asserting received provenance. accepted-event interpretations and discovery still must not treat unsigned drafts as accepted answers.
4. **destination binding ergonomics:** destination/group binding is terminal and returns the same publication input. verify content and tags can be prepared before that step; do not add foreign-builder forwarding or reopen host overrides to hide an awkward constructor.
5. **removal and retry transitions:** explicit queue removal is required; finish its concurrency, interruption, and store-failure contract. separately define retry/resume transitions for locally stopped authentication/delivery. ordinary connection backoff already has a reason to await; it is not app-level retry policy.
6. **asynchronous acceptance cancellation:** decide how a caller keeps the attempted publication id when it stops awaiting a store commit. dropping a future cannot prove the transaction aborted; blind retry could duplicate intent. memory-only completed receipts also mean absence after restart is not universal proof of nonacceptance.
7. **publish-queue completion edges:** one app-wide predicate supplied at Fava construction applies to recovered work; automatically routed completion waits for a finished current router result. prove the callback signature and routing-result representation, and define final work cutoff. a Rust closure is not durable queue state; retain only necessary pending progress, not permanent completed history.
8. **scope semantics and cost:** automatic selection versus discovery temporarily finding no relays, scope replacement/override, the independent local-store/acquisition/origin axes, receipt membership, conditional pending-item eligibility, safe completed-filter containment, and bounded shared check-record retention still need exact bounds. satisfied recent-check reuse skips creating a relay subscription and is reevaluated on attachment/input changes, not age expiry. exact containment, cache crate and budget remain open.
9. **remaining public signatures:** the API-only spike has compiled scoped literals, fixed and live follows inputs, direct authors, independent nested scopes, configured-view/session composition, signed/draft publishing, and pending-capable result shapes. bare `authors([])` needs an element type. other protocol helpers, live kind input conversions, complete snapshot/source fields, store interfaces, and signer operations still need exact signatures; the larger document is not wholly compiler-checked.

## 18. Review tests for the DSL

these are checks for evaluating the exploration, not implementation tasks or evidence of agreement. checks for unsettled candidates apply only if those candidates are adopted.

- changing kind selection, session selection, or an accepted follow list updates one retained feed without app rewiring.
- a static empty author set cannot accidentally request everybody; unresolved discovery cannot masquerade as known emptiness.
- a profile pane and two feeds share normalized event discovery without coupling their lifetimes; cloned callback queries also share transformation work, while independently constructed callbacks need not.
- an offline unsigned kind-1 publication appears in a matching ordinary subscription directly from publish-queue storage while a remote signer is unavailable; it survives restart, keeps its original author, and becomes one accepted entry without duplication or waiting for relay acknowledgement.
- publishing a new draft through a read-only session fails before enqueueing; supported but temporarily unavailable signing access leaves accepted work queued.
- a new route destination cannot send before its durable acquisition; repeated route wakes cannot duplicate delivery.
- an auth prompt blocks only affected work and cannot disclose a newly selected session or complete on a replaced connection.
- a user's join request cannot fabricate relay-authored membership; group metadata respects host provenance.
- following/unfollowing preserves unfamiliar tags and content and does not silently create an empty base on discovery failure.
- quoting and reposting do not confuse relay hints with destinations or pending drafts with accepted targets.
- closing every relevant handle stops transient work; closing only a view does not discard durable intent.
- build without an active native Tokio runtime fails before work starts rather than returning an inert instance.
- factual reports preserve pending/failed indexers alongside usable fallback, without a library readiness summary.
- if the recent-check proposal is adopted, test narrower-read reuse independently per relay, conservative misses for effective limits and incompatible visibility, the distinction between plain EOSE and complete contents, continued shared incoming-event observation while own acquisition is skipped, re-evaluation on changed inputs, and the absence of age-expiry refresh.
- queue notifications keep a pending-count badge and entry screen accurate; explicit removal is distinct from published completion and completed receipts are not promised after restart.
- publication-store failure stops new publication effects while retaining terminal diagnostic outcomes; shutdown releases stores, closes old handles, and a rebuilt graph resumes only from durable truth.
- every convenient protocol query/building function can be expressed through the same public primitives, without a standards package controlling the app.

## 19. Grounding and status

current Fava has event/publication stores, account-named selection/signing APIs, retained query machinery, router implementations, NIP-29 functions, and event-construction behavior. the sessions vocabulary and finite `PublishQueue` retention described here are proposed replacements, not current implementation claims. the API shown here deliberately replaces its exposed selection/template/value plumbing; those existing names are not aliases to retain.

primary local references: `docs/architecture/local-first.md`, `accounts.md`, `queries.md`, `routing.md`, `authentication.md`, `nip29.md`, `publications.md`; implementations under `crates/fava-*`; and the scenarios in `openspec/changes/complete-architecture-contracts/specs/`. these establish current behavior, not an obligation to preserve bad API names. `openspec/changes/unify-query-routing-lifecycle/` is an earlier planning proposal and is not yet reconciled with this DSL exploration.

compiler-checked subset: [the combined app example](spikes/api-contract/combined/examples/app.rs) and [spike results](spikes/api-contract/README.md). independent verification passed 28 ordinary tests and one compile-fail doc test with Rust 1.90.0 and real `nostr` 0.45.3 types. inline capturing completion closures infer when the `PublishSettings` struct carries the function bound; native custom auth futures can be privately erased; app helpers can accept non-generic `&Fava`. author capture precedes the first future poll, and temporary scoped/session views can yield `Send + 'static` publication futures.

these are type/descriptor and small model checks. the combined spike distinguishes direct authors from follows queries, retains earlier sessions for switching, accepts native signed events without login, and represents pending publications without signed-event fabrication. it does not provide real notifications, matching execution, source reports, routing/EOSE, durable storage/recovery, or performance. queue/result handle layouts are candidates, not approval of every prototype declaration.

external material informing the exploration:

- [NIP-18](https://github.com/nostr-protocol/nips/blob/master/18.md): quote `q` tags, required repost relay references, kind-6/kind-16 distinction, protected content, and exact-version versus coordinate reposting; the current remote text was checked directly.
- [NIP-29](https://github.com/nostr-protocol/nips/blob/master/29.md): late publication, join outcomes, host-authored metadata, and independent subgroup membership; the current remote text was checked directly. its periodic migration-check recommendation is not adopted as polling: this design uses live saved-group dependencies and explicit failure-triggered discovery.
- [Applesauce getting started](https://applesauce.build/introduction/getting-started): documented separation of relay ingestion, accepted-event storage, and reactive typed models. useful precedent for ownership; not proof of Fava's pending/uncertainty contracts.
- [Welshman feeds](https://welshman.coracle.social/feeds/index.html) and [authentication](https://welshman.coracle.social/net/auth.html): documented composable feed descriptions and distinct signature/refusal/auth-response states. these are documentation-level comparisons, not a source-verified claim that its lifetimes match this proposal.
- [NIP-67](https://github.com/nostr-protocol/nips/blob/master/67.md) and [NIP-11](https://github.com/nostr-protocol/nips/blob/master/11.md): plain EOSE versus optional completeness/auth hints and relay default limits. directly checked for the recent-check discussion; “asked recently” is weaker than “all matching contents acquired.”
- [Tokio watch](https://docs.rs/tokio/latest/tokio/sync/watch/): latest-value observation and per-receiver change tracking. it does not provide query dependency evaluation or every intermediate event, and bounded delivery acknowledgements must remain readable separately.

proposed namespaces/functions such as `nip02`, `fava_nip01::profiles_of`, `fava_nip18::quote`, `fava.query()`, `fava.scoped(Scope { .. })`, `thread_of`, `metadata_of`, `Input`, asynchronous publication acceptance, and `live`/`snapshot` observation require implementation or reshaping. current support is not inferred from their appearance in a code block. the linked API-only spike compiles a subset, not these examples as a whole or the proposed runtime. further findings belong in revisions rather than claims of working production behavior.
