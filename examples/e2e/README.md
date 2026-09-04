# fava2 consumer API, by example

These five apps are the API the rewrite is aiming at, recovered from what the repository owner actually asked for across 190 sessions of `fava` — not from `fava`'s code, which is the accretion he is walking away from. None of it compiles yet, by design: it is the target, and every directory is a scenario an app has to be able to express.

Each directory holds a `main.rs` and a `README.md`. The harness convention throughout is his own, at line 34407 of the corpus: the runner "simply receives ordinary repl command lines and executes sequentially without a pty; any omitted promptable input fails, proving the script broken. […] no separate scenario format, terminal automation, or prose assertions."

## Topics

| Directory | What the app does |
| --- | --- |
| [`publish-as-account/`](publish-as-account/) | Publishing and accounts. Publishes as whoever is logged in, switches acting account for one call, and signs as one key while sending over another's connection. |
| [`reactive-feed/`](reactive-feed/) | Subscribing: one closed declarative query with reactive inputs. Opens synchronously, renders current state immediately and rereads the same handle after changes; account, follow-list and group-list changes update and retract dependent work. |
| [`relay-auth/`](relay-auth/) | NIP-42: one asynchronous app policy, current physical-Connection state, account isolation, reset and stale-result rejection. |
| [`simple-groups/`](simple-groups/) | Simple groups: read, post into several at once, manage, and read saved groups. Observes group content and authoritative state, posts one event into two groups, runs NIP-29 management operations, and reacts to kind-10009 winners. |
| [`publication-progress/`](publication-progress/) | Publication progress: exact event-qualified delivery and live Route facts without an invented aggregate terminal. |

## Superseded

Shapes he asked for earlier and then killed. Later beats earlier; do not rebuild these.

**Account selection.** Everything collapses into `fava.with_account(x)`. His proposal at 40222, confirmed at 40274 ("yes => .with_account()"), closed at 55353: "Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account."
- `fava.by(author)` — 21 appearances, dead. He killed it on redundancy first, 9275: "the `.by(my_public_key)` is OBVIOUSLY completely unnecessary, right????"
- `fava.to(relays)?.by(author).publish(...)`, both orderings (22682, 33843).
- `fava.authenticated_as(other).observe(query)` — proposed and dropped inside one turn (40208 → 40274).
- `Query::with_relay_access(access)` — 41068: "no Query::with_relay_access at all; that was the whole point of fava.with_account, right?"
- `fava.add_signer` / `replace_signer` / `remove_signer` (33882, 39470) — signer vocabulary, replaced by account vocabulary. `fava.set_active(pubkey)` was never wanted; it appears at 33867 only as a thing that is absent.
- `fava.with_account(alice).publish(builder.by(bob))` (40276, 46453) → `let evt = fava.with_account(bob).sign(builder); fava.publish(evt)` (55361). `EventBuilder::by()` is itself a way of specifying an account, so 55353 reaches it — but he never ruled on it explicitly. Treated as gone; flagged as inference.

**Event construction.** `EventBuilder::new(author, kind)` → `EventBuilder::new(kind)`, authorless — 46427: "the removing author being required from event builder is wanted." Protocol-crate constructors lose their author argument too. `builder.tag(Tag)` alone → the four `.tag()` overloads he specified at 32189-32196; the `Taggable` implementation that landed on `fava` main was reverted (cfa0e773) and is not what he asked for.

**Reads.** `fava.observe(query).await?` → `fava.subscribe(query)`, opening synchronously; only `changed().await` waits (21565) — every later `.await?` sketch in the corpus is agent-written. The array-of-queries feed he proposed at 3783 he reversed at 21532; the replacement is one declarative `Query` with reactive `ValueSet<T>` inputs and union/intersection/difference. `then_each_followed_person` / `then_each_saved_group` were an agent's invention, rejected at 3883: "is this then_each_followed_person and then_each_saved_group something you made up now???" `follows_of(snapshot)` as a pure projection (22752) → a live `ValueSet<PublicKey>` feeding the next query's `.authors(...)`. Mandatory `.limit()` → optional and absent from examples (3911: "remove all these fucking .limit() bullshit"). `group.observe()` / `SimpleGroupSnapshot` / `.project()` / `.at(relay)` → `fava.subscribe(...)` is the single subscription lifecycle; protocol crates return `Query` and pure decoders (3444-3455, 21502). `ContactList*` → `FollowList` / `FollowListError` / `follow_list`, no aliases (6326); any public name containing "Evidence" is banned (12594), leaving `relay_occurrences`. `group.records(kinds)` → `group.meta_events(kinds)` (12583); `group.hosts()` → `group.relays()` (21557).

**Groups and publishing.** `group.prepare(event)` + manual sign + `fava.to(group.hosts()).publish(signed)` → chained `builder.simple_group(&a)?.simple_group(&b)?` then `fava.publish(builder)`; he called the one-event-one-group premise broken (25726 region). A wrapper or publish-plan return type from `.simple_group()` was refused twice in identical words (25846, 25852). `simple_groups::publish(myPost)` → `fava.publish(builder)`; fava is the sole publication door (25842, 25912). Requiring `.to()`/`.to_relays()` when the builder already carries routes is unnecessary, and a routed builder handed to `.to(...)` refuses rather than merging (25842, 26334). `Fava::builder().applier(...)` / `.capability(...)` / `.materializer(...)` as app-facing config → nothing app-visible; 9273: "anything that requires an app calling `.materializers` is a failure -- just fyi."

**Publication outcomes and auth.** Current architecture keeps one `EventDelivery` per exact relay and materialized event id: `Waiting`, `Accepted`, `Refused` or locally `Stopped`. Authentication remains current physical-Connection state and supplies the exact stop reason; it is not copied into a Publication. There is no aggregate `Finished` while a live Route or later rebase can add work. A policy future is the only deferral, and stale policy, signer or wire results naming an ended Connection settle nothing.

**Not superseded, just absent.** No statement of his exists for outbox/NIP-65 write routing, for `CancelWrite` (it appears only inside vocabulary-audit lists he pasted, 15662/17105), or for a public "this query is complete"/EOSE signal. Do not invent them.
