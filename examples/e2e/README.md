# fava2 consumer API, by example

all nine apps below are runnable examples of the current public Fava APIs. each app's README describes its scenarios and run instructions. automated Cargo and Bazel tests execute the same apps.

the shared [fixture instructions](../crates/e2e-support/live/README.md) describe the isolated relay profiles and required executable inputs. fixtures are prepared before tests, not downloaded or built by test bodies.

## implemented proofs

| Directory | What the app does |
| --- | --- |
| [`account/`](account/) | the account vertical's REPL on the shared `e2e-repl` engine: generates keys, adds, selects, removes, watches and signs as accounts through `Accounts`, and sets and reads a profile on an owned fixture relay, driven by checked-in scripts. |
| [`relay-query-routing-explorer/`](relay-query-routing-explorer/) | observes NIP-11, performs a disposable signed-event round trip through an owned local relay, and optionally performs bounded read-only relay reads. |
| [`publish-as-account/`](publish-as-account/) | Publishing and accounts. Publishes with the current or one-call account, signs directly without creating work, and publishes signed Events without changing their authors—including an author absent from Accounts. |
| [`reactive-feed/`](reactive-feed/) | Subscribing: account, follow-list, and saved-list composition stays live. After each saved-list level settles, the app drops the prior group-dependent `state_of` operation and starts a replacement from a fixed snapshot; subscription results and captured hosts' NIP-11 documents remain live. |
| [`relay-auth/`](relay-auth/) | NIP-42: one asynchronous app policy, current physical-Connection state, account isolation, reset and stale-result rejection. |
| [`simple-groups/`](simple-groups/) | Simple groups: read, post into several at once, manage, and read saved groups. Observes group content and authoritative state, posts one event into two groups, runs NIP-29 management operations, and reacts to kind-10009 winners. |
| [`publication-progress/`](publication-progress/) | Publication progress: fixed-destination terminality, exact success, and routed work that remains open. |
| [`replaceable-update/`](replaceable-update/) | Replaceable updates: build once from the app-selected current `EventRecord`, publish one complete event, and accept optimistic races without hidden rebasing. |

## historical request notes

these notes preserve the original survey of 190 `fava` sessions, not current callable Rust API signatures. current foundation contracts and the implemented apps describe the accepted API; the earlier illustrations below remain provenance, not compatibility promises.

the ordinary-command-line harness convention is met by the shared REPL engine in [`../crates/e2e-repl/README.md`](../crates/e2e-repl/README.md); the account vertical's REPL, [`account/`](account/), is its first app.

### superseded shapes

shapes requested earlier and later rejected. later decisions beat earlier ones; do not rebuild these.

**Account selection.** Everything collapses into `fava.with_account(x)`. His proposal at 40222, confirmed at 40274 ("yes => .with_account()"), closed at 55353: "Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account."
- `fava.by(author)` — 21 appearances, dead. He killed it on redundancy first, 9275: "the `.by(my_public_key)` is OBVIOUSLY completely unnecessary, right????"
- `fava.to(relays)?.by(author).publish(...)`, both orderings (22682, 33843).
- `fava.authenticated_as(other).observe(query)` — proposed and dropped inside one turn (40208 → 40274).
- `Query::with_relay_access(access)` — 41068: "no Query::with_relay_access at all; that was the whole point of fava.with_account, right?"
- `fava.add_signer` / `replace_signer` / `remove_signer` (33882, 39470) — signer vocabulary, replaced by account vocabulary. `fava.set_active(pubkey)` was never wanted; it appears at 33867 only as a thing that is absent.
- `fava.with_account(alice).publish(builder.by(bob))` (40276, 46453) and `let evt = fava.with_account(bob).sign(builder); fava.publish(evt)` (55361) split authorship from Connection authentication. The user called that capability narrow and explicitly allowed it to be delayed at 46429. Current send demand requires a Connection compatible with the event author; direct `sign` creates no Publication or relay work.

**Event construction.** `EventBuilder::new(author, kind)` → `EventBuilder::new(kind)`, authorless — 46427: "the removing author being required from event builder is wanted." Protocol-crate constructors lose their author argument too. `builder.tag(Tag)` alone → the four `.tag()` overloads he specified at 32189-32196; the `Taggable` implementation that landed on `fava` main was reverted (cfa0e773) and is not what he asked for.

**Reads.** `fava.observe(query).await?` → `fava.subscribe(query)`, opening synchronously; only `changed().await` waits (21565) — every later `.await?` sketch in the corpus is agent-written. The array-of-queries feed he proposed at 3783 he reversed at 21532; the replacement is one declarative `Query` with reactive `ValueSet<T>` inputs and union/intersection/difference. `then_each_followed_person` / `then_each_saved_group` were an agent's invention, rejected at 3883: "is this then_each_followed_person and then_each_saved_group something you made up now???" `follows_of(snapshot)` as a pure projection (22752) → a live `ValueSet<PublicKey>` feeding the next query's `.authors(...)`. Mandatory `.limit()` → optional and absent from examples (3911: "remove all these fucking .limit() bullshit"). `group.observe()` / `SimpleGroupSnapshot` / `.project()` / `.at(relay)` → `fava.subscribe(...)` is the single subscription lifecycle; protocol crates return `Query` and pure decoders (3444-3455, 21502). `ContactList*` → `FollowList` / `FollowListError` / `follow_list`, no aliases (6326); any public name containing "Evidence" is banned (12594), leaving `relay_occurrences`. `group.records(kinds)` → `group.meta_events(kinds)` (12583); `group.hosts()` → `group.relays()` (21557).

**Groups and publishing.** `group.prepare(event)` + manual sign + `fava.to(group.hosts()).publish(signed)` → chained `builder.simple_group(&a)?.simple_group(&b)?` then `fava.publish(builder)`; he called the one-event-one-group premise broken (25726 region). A wrapper or publish-plan return type from `.simple_group()` was refused twice in identical words (25846, 25852). `simple_groups::publish(myPost)` → `fava.publish(builder)`; fava is the sole publication door (25842, 25912). Requiring `.to()`/`.to_relays()` when the builder already carries routes is unnecessary, and a routed builder handed to `.to(...)` refuses rather than merging (25842, 26334). `Fava::builder().applier(...)` / `.capability(...)` / `.materializer(...)` as app-facing config → nothing app-visible; 9273: "anything that requires an app calling `.materializers` is a failure -- just fyi."

**Publication outcomes and auth.** Current architecture keeps destination URLs and only factual relay answers: `Accepted`/`Refused` with the relay's message, always qualified by the Publication's one event id. A destination absent from the answer map is unanswered; there is no retained waiting state. A fixed Publication is terminal once its event fails or every destination answers. A routed Publication remains open to destination growth until stopped; stop commits one publication-level fact, releases its signing, route, and unanswered sends, and preserves its Event, destinations, and existing answers. Only a fixed, non-empty set accepted everywhere is `all_destinations_accepted()`. Authentication remains current physical-Connection state and supplies the exact stop reason; it is not copied into a Publication. A policy future is the only deferral, and stale policy, signer or wire results naming an ended Connection settle nothing.

**Not superseded, just absent.** No statement of his exists for outbox/NIP-65 write routing, for `CancelWrite` (it appears only inside vocabulary-audit lists he pasted, 15662/17105), or for a public "this query is complete"/EOSE signal. Do not invent them.
