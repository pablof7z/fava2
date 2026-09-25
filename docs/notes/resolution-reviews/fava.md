# Resolution review: fava

Reviewed against local `master` 40187b4 (`git show master:docs/specs/fava.md`, `crates/fava/src/lib.rs`,
`docs/specs/{misc,product,accounts,authentication,events}.md`, `AGENTS.md`, pad `fava2/loose-ends`
`default.md` and `questions-from-specs.md`). The corpus was searched in full (`fava2-person.jsonl`,
`predecessors-person.jsonl`), not only `areas/fava.jsonl`. Line numbers are `git show master:<path> | cat -n`.

### fava Not-met 1: stores given at construction (`.stores(..)`), not prebuilt owners (A1, A2 first half; pad item 10 "fava-assembly")

Today: the app builds the owners and hands them in. `Fava::new(accounts: Accounts, events: Events, publications: Publications<P>)`
(`crates/fava/src/lib.rs:84`); every app and README first writes `Accounts::new()`, `Events::new(store)`,
`Publications::new(store, accounts.clone(), events.clone())?` (`crates/fava/README.md:10-19`;
`git grep -n 'Fava::new(accounts, events, publications)' master` hits 6 READMEs and 5 examples, e.g.
`examples/crates/e2e-repl/src/run.rs:67`). Because Publications exists before the relay pool and Routing,
`assemble` installs them afterwards with `publications.install_relays(..)` and `install_routing(..)`
(`crates/fava/src/lib.rs:124-125`; the setters are `crates/fava-publications/src/lib.rs:1113` and `:1142`).
The pad's item 10 is the same finding: "`Fava::new(accounts, events, publications)` still hand-wired".

His words:

> 2. I think I prefer .routers([ router1, router2... ]).stores({ event_cache: ...., unpublished_queue: .... })

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 2/3. Perfect. We're in convergenace on that point. Mark this part as settled in a file of API-EXPLORATION-CONVERGED.md so we track the things we've agreed on.

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The agent had answered "yes to `.routers(...)` and `.stores(...)`" (quoted in `docs/specs/fava.md:138-141`).

> IMPORTANT: these are just wild ideas, and perhaps completely NON rust idiomatic, so don't try to humor me at the expense of creating something that feels unnatural, or that will have bad architectural consequences down the line in anyway or bad performance implications or anythig like that.

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The spelling is delegated; the shape is not.

> … the rust code should be more rust pseudocode -- it's borrowing from current fava words and decisions way too closely
> …
> let fava = Fava::new()
>    .cache(FavaSomeCacheAdapter())

2026-09-03 09:13, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> I wanted that installing routers should be done at fava construction, no "install_routers" thing just like Fava::new().routers([ router1, outbox, whatever ])

2026-09-10 10:49, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`. Said of routers; the same objection applies to `install_relays`/`install_routing`, which exist only because the app builds Publications first.

No later message of his reverses `.stores(..)` (searched `Events::new|Publications::new|Accounts::new|construct|assembl|hand-?wir|Fava::` in his messages after 2026-09-07 08:59: hits are only router-list sketches, f00273, f00324, f00331, and pasted agent text).

Verdict: SETTLED. The app names its stores when it builds `Fava`; `Fava` builds Accounts (which has no store, accounts A3), Events and Publications itself. The exact Rust spelling is the agent's, by his own hedge.

Work: code + simplify. Replace `Fava::new(accounts, events, publications)` with one constructor that takes the stores, for example

```rust
let fava = Fava::new(Stores {
    event_cache: SqliteEventStore::create("events.sqlite", Default::default())?,
    publish_queue: MemoryPublicationStore::new(),   // field name follows publications A18
})?
.routers(|fava| Routers::new().with(Outbox::new(fava, [indexer])));
```

`Fava` passes the relay pool and Routing into `Publications::new`, which deletes `Publications::install_relays` and
`install_routing` and their replace-the-previous logic (A10). Files: `crates/fava/src/lib.rs`, `crates/fava-publications/src/lib.rs`
(constructor, the two setters, their tests at `:3400`, `:4931-5498`, `tests/owner_transitions.rs:218,319`),
`crates/fava-publications-redb/src/lib.rs:443,521,765`, every `Fava::new` caller (READMEs of fava, fava-routing,
fava-router-{app,fallback,hints,outbox}; examples e2e-repl, publication-progress, reactive-feed,
relay-query-routing-explorer, replaceable-update; fava tests). Size M. Risk: low-medium (mechanical, many callers;
Publications' constructor contract changes). Depends on: nothing; do it together with Not-met 3 (AUTH at construction)
since both change the one constructor, and before or with A12 (the `P` parameter). Plain change, no OpenSpec needed.

### fava Not-met 2: crate folders grouped by purpose (A13)

Today: all 22 crates sit flat under `crates/` (`git ls-tree -d --name-only master crates/`: `crates/fava-router-app`,
`crates/fava-router-fallback`, `crates/fava-router-hints`, `crates/fava-router-outbox`, `crates/fava-event-store-sqlite`,
`crates/fava-publications-redb`, …); workspace members list them flat (`Cargo.toml:4-25`).

His words:

> 3. I don't know if it's idiomatic to organize crates this way, but wouldn't it be nicer to have crates/routers/outbox/ which defines Fava::Routers::Outbox.new(), for example? or crates/stores/event-cache-sqlite which defines Fava::Store::EventCacheSqlite.new()

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 2/3. Perfect. We're in convergenace on that point.

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The agent had said "nested directories are fine", with Rust modules instead of `Fava::Routers::…`.

Searched his later messages for `crates/|crate names?|folder|subdir|nested|fava-router-`: no reversal (hits are pasted agent text with file paths).

Verdict: SETTLED for the directories. The `Fava::Routers::Outbox` namespace part was not agreed (the agent proposed Rust modules instead) and cannot be done through `fava` without `fava` depending on its router crates, which his 2026-08-13 06:24 and 2026-08-29 19:06 words forbid (quoted in `docs/specs/fava.md:25-60`). Package names stay.

Work: code (mechanical move). `git mv` into `crates/routers/{app,fallback,hints,outbox}` and `crates/stores/{event-store-sqlite,publications-redb}`; the agent decides whether signers, transports and protocol crates get their own folders (`crates/signers/local`, `crates/transports/websocket`, `crates/protocols/{follows,simple-groups}`); a half-grouped tree is less coherent, so group all by purpose. Update workspace `Cargo.toml`, path dependencies, every `BUILD.bazel` label (`//crates/fava-router-outbox` → `//crates/routers/outbox`), `//:all`, `.symbol-gate/policy.toml`, docs/specs links. Size M. Risk: low (build-only; Bazel labels are the likely breakage). Depends on nothing; do it when no other branch touches many crates (it conflicts with every open branch). Plain change.

### fava Not-met 3 / A2 (open half) and A4: how the AUTH policy is given at construction

Today: two constructors. `Fava::new` hardwires the WebSocket transport and `Decline` (`crates/fava/src/lib.rs:84-90`);
`Fava::with_transport_and_authentication(accounts, events, publications, transport, policy)` (`:93-113`) is the only way
to give a policy, so every app that wants one must also name the transport: `examples/e2e/relay-auth/src/main.rs:131-136`,
`examples/e2e/publish-as-account/main.rs:108-113`, `examples/e2e/simple-groups/main.rs:160-164` all pass
`Arc::new(WebSocketTransport::new())`. One policy only, no chain (authentication "Requested, not met").

His words:

> … the execution of a policy at the query level is kinda weird; that means we'd have a separate policy for the publishing path -- I think the policy should be something at the fava engine level and the app decides when to say yes

2026-08-30 16:02, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> let fava = Fava::new(......)
>  .routers([
> …
>  .auth_policies([
>    AuthPolicy::AcceptUsersRelay.new(),
>    AuthPolicy::RejectUsersBlockedRelays.new(),
>    MyTUIApp::AuthPolicy.new()
>  ])

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 4. authentication policy as a constructable thing would be useful so that fava can ship some normal policies like "auto accept user's relays, etc. etc") and they are executed one by one, if a decision is returned by a policy that's the result, if no decision is made it continues to the next one, if none match it could have an explicit Fava::RelayAuthPolicy::Fallback({ always: 'reject' })

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 4. ok. "user's relay" is up to the policy implementation to define, of course, but what I meant by that was whatever is in the user's nip-65.

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, accepting the agent's revision of item 4.

Verdict: SETTLED. Policies are given where `Fava` is built, as an ordered list asked one by one, first decision wins, explicit fallback. The spec's "Open: only how the AUTH policy is given" is answered by the same hedge as Not-met 1: the spelling is the agent's. Giving a policy must not require naming a transport (one door per job; "no boilerplate" in `docs/specs/product.md`).

Work: code. Fold `with_transport_and_authentication` into the one constructor of Not-met 1, with the policy list as a construction option (for example a `policies: [..]` field next to `Stores`, or `.auth_policies([..])` before the build) defaulting to decline-all, and the transport as a separate option defaulting to WebSocket. Keep the transport option: `Transport` is a real adapter (its own crate `fava-transport-websocket`; `ChannelTransport` appears in 16 files under `crates/`), not a test-only API. The chain type and the shipped policies (NIP-65 relays, follows' blocked relays) are authentication's work; here only the construction slot. Files: `crates/fava/src/lib.rs`, the three examples above, fava/router/simple-groups tests (`git grep -c with_transport_and_authentication master -- crates examples` sums to 27 lines, READMEs included). Size S for the slot, M with the chain. Depends on Not-met 1. Plain change.

### fava A3: routers listed at construction

Today: `Fava::new(..).routers(|fava| Routers::new().with(..))` (`crates/fava/src/lib.rs:183-189`); the closure receives the otherwise complete `Fava`; a second call panics (`.expect("a Fava being built installs its routers once")`).

His words:

> why can't the routers get fava? just change how its fucking built if its necessary....

2026-09-14 18:50, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> can't the routers just call fava.subscribe.... as normal? like I don't get why they can't access everything an app would be able to access

2026-09-10 11:22, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`.

Verdict: NOT-A-THING. Routers are given at construction and get `Fava`; the closure is the "change how it's built" he allowed. No install step exists for routers (`git grep -n install_routers master -- crates examples` returns nothing; `git grep -n 'fn routers' master -- crates/fava` hits `:183`).

Work: none.

### fava A7 / A6: the twelve account passthroughs on `Fava`

Today: `Fava` exposes `accounts()` (`crates/fava/src/lib.rs:191-193`) and also forwards twelve calls to Accounts (`:194-231`): `log_in` (= `add_signer` + `select_account`), `switch_account` (= `select_account`), `log_out` (= `remove_account`), `current_account`, `account_state` (= `snapshot`), `add_account`, `add_signer`, `replace_signer`, `remove_account`, `select_account`, `clear_current_account`, `can_sign_as`. Each body is one call on `self.accounts` except `log_in`. Callers outside `crates/fava`: `examples/e2e/publish-as-account/main.rs:239-324` (`log_in`, `switch_account`, `clear_current_account`, `add_account`, `add_signer`, `account_state`, `current_account`), `examples/e2e/reactive-feed/main.rs:429-642` (`current_account`, `add_account`, `select_account`, `clear_current_account`), `examples/e2e/replaceable-update/src/main.rs:159,253` (`log_in`); inside, `crates/fava/src/lib.rs` tests `:1043-1463` and `crates/fava/tests/scoped_api.rs:45`. The newer code already uses the one door: `examples/crates/e2e-repl/src/account.rs:93`, `examples/e2e/account/README.md:5` ("calls `Accounts` through `Fava::accounts()`"), `crates/fava-follows/README.md:10`, `crates/fava-simple-groups/README.md:15`.

His words:

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way, not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent's message named only `Fava::log_in` as "a second door", and in the same message said the REPL "doesn't wait on deleting the account passthroughs on `Fava`" (full message read from the session transcript, 2026-09-24T17:52Z).

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; all religiously exposed as primitives, flexibility is at the composite level, …

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> … "one door out of eleven"??? that worries me more than anything -- why are there "eleven doors" doing the same thing? …

2026-08-17 10:08, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

His own sketches always put account operations on an accounts object reached from the engine, never on the engine itself:

> engine.sessions.add(signer, active = true)
> engine.sessions.add(remoteSigner, false)
> engine.sessions.add(readOnlyAccount)
>
> /// on llogout
> engine.sessions.remove(signer)
>
> // on account switch
> engine.sessions.switch(remoteSigner)

2026-08-13 09:10, Codex session `019ffa34-cdfe-7171-a6c2-6ad978d61833`.

> 5. I don't like the term "account". Keys are NOT accounts, and that's a philosophical stance. I imagine it more like `fava.sessions.login(Fava::Signer::PrivateKey.new('nsec1.....'))` or `fava.sessions.login(Fava::Signer.ReadOnly.new('npub1....'))`

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> fava.subscribe(Query({ kinds:[9999], authors:[ fava_nip02::followed_by([ fava.session.current_account() ])])

2026-09-06 21:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

Verdict: SETTLED for `log_in` (his words). RULE-DECIDED for the other eleven: each is a second door to an `Accounts` method already reachable as `fava.accounts().<method>()` ("one way of doing things"; AGENTS.md "Keep nothing 'just in case'"), and all three of his sketches place the operations under `fava.sessions`/`engine.sessions`, i.e. `fava.accounts()`. The spec's "Open" (A7, accounts A18) should close: this is not a question for him.

Work: delete. Remove `Fava::{log_in, switch_account, log_out, current_account, account_state, add_account, add_signer, replace_signer, remove_account, select_account, clear_current_account, can_sign_as}`; keep `accounts()` and `Fava::sign` (the scoped signing door, A8). Rewrite the callers listed above to `fava.accounts().…`; `log_in` callers become `add_signer` then `select_account`. Update `docs/specs/fava.md` (A6, A7, Design "Accounts") and `docs/specs/accounts.md` (A18, "From `Fava`", not-met item). Size S. Risk: low. Cross-area note for accounts (not decided here): his sketches `engine.sessions.add(signer, active = true)` and `fava.sessions.login(signer)` read as one call that attaches a signer and makes it current on the accounts object; whether `Accounts` gets that call is the accounts reviewer's item, and deleting `Fava::log_in` does not wait on it. Plain change.

### fava `Fava::accept` leftover (A9; pad "fava-events-crate-relationships" leftover)

Today: `pub fn accept(&self, event: Event) -> Result<(), AcceptError>` hands one event to Events as `Source::Local` (`crates/fava/src/lib.rs:247-254`). An agent design (save-before-delivery) planned to remove it in favour of `PublicationInput::signed`, which never existed (`git grep PublicationInput master -- crates` empty per the 2026-09-24 audit; rechecked: `git grep -n -E 'PublicationInput' master -- crates` returns nothing, while `git grep -n -E 'pub enum EventInput' master -- crates` hits `fava-publications/src/lib.rs:79`). Only `fava`'s own tests call `Fava::accept` (`git grep -n -E 'fava\.accept\(' master -- examples crates` hits only `crates/fava/src/lib.rs:695-1870` test code; `crates/fava/tests/multiplexing.rs:687-689` calls it across a line break; no example, router or protocol crate does).

His words: none on `Fava::accept` as an app door. The one line in the corpus that names it (2026-09-15 12:01, Pi session `01a0a4f1-7973-70af-84a6-cad927c65df2`, "Fava::accept(event) is the separate app-facing local-event entry") is agent text he pasted after `prime-context`, not his statement. His rule on unused public API:

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: RULE-DECIDED: keep it; it is not a second door. The nearest other door, a scoped publish with relays off (`EventInput::Event`, `Sources::relays: Some(false)`), creates a retained Publication with delivery state; `accept` puts an event into the cache as an ordinary event. Different jobs. The removal plan was an agent's and its replacement never existed, so the leftover is stale.

Work: doc + e2e. Reword its doc comment from "originating from this application" (which overlaps publishing) to the job it does: an event the app obtained outside relays (for example pasted or imported JSON) enters the event level with `Source::Local`. Give it an e2e app use (e2e-apps area; pad `questions-from-specs.md:18` lists it among uncalled APIs). Delete the leftover line from the pad. Size S. The events reviewer has the same item; align with it.

### fava A5: owner-versus-View and shutdown

Today: `#[derive(Clone)] pub struct Fava` (`crates/fava/src/lib.rs:38-47`), no `Drop`; `shutdown()` returns a future joining every owner (`:279-289`). No owner/View split exists: `git grep -n -E '\bView\b' master -- crates/fava examples/crates/e2e-repl openspec/specs` returns nothing; the only `View` in code is the private enum in `crates/fava-live/src/lib.rs:242` (unrelated).

His words:

> I never said anything about "shutdown" because I don't give a fuck about it -- so that "its your rule"... I dont know why you think that it's my rule /wtf

2026-09-24 09:15, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`.

> ok

2026-09-24 17:44, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`, to the recommendation to keep master's shape, drop the shutdown follow-ups and delete the directive.

Verdict: SETTLED: keep master. The directive was agent-originated and is already off the pad (`default.md:2`: "The owner-vs-View directive was agent-originated, not the user's; removed Sep 24").

Work: none.

### fava A8: `Fava`'s operations are the default handle's

Today: `sign`, `publish`, `watch`, `query`, `count`, `subscribe` each call `self.default_handle().<op>` (`crates/fava/src/lib.rs:232-273`); `default_handle` is private (`:157`).

His words:

> ok, for now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc.... we might add the syntax sugar later
>
> Like the way I imagine this is that if I do fava.publish() (i.e. no .scoped()) then publish literally takes a FavaHandle with the default values, but .pbulish, sign, query, subscribe, etc, etc don't need to think about whether .scoped() or non-scoped() was used -- it's the same thing.

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

Verdict: NOT-A-THING. Master does this. (The second publish door that bypasses `.scoped()` is in Simplify below.)

Work: none.

### fava A10: `install_relays` / `install_routing` after construction

Today: `crates/fava/src/lib.rs:124-125`; setters at `crates/fava-publications/src/lib.rs:1113,1142`, each replacing a previous value under a lock.

His words: the 2026-09-10 10:49 "no "install_routers" thing" quote under Not-met 1.

Verdict: RULE-DECIDED (falls out of Not-met 1). Once `Fava` builds Publications, the pool and Routing are constructor arguments; the setters and their replace-previous paths are dead ("Keep nothing 'just in case'").

Work: delete, inside Not-met 1. Size S on top of it.

### fava A12: `Fava<P: PublicationStore>` generic

Today: `pub struct Fava<P: PublicationStore>` (`crates/fava/src/lib.rs:39`), while Events already erases its store (`store: Arc<dyn EventStore>`, `crates/fava-events/src/lib.rs:463`). The parameter spreads into every crate built on `Fava`: `fava-follows/src/lib.rs:12,21` (`follow_lists<P: PublicationStore>(fava: &Fava<P>, ..)`), `fava-router-hints/src/lib.rs:27`, `fava-router-outbox/src/lib.rs:29-363` (`Outbox<P>`, `Shared<P>`, `Lookup<P>`, `OutboxWork<P>`, `run_held<P>`, `run_lookup<P>`). `PublicationStore: Clone + Send + Sync + 'static` (`crates/fava-publications/src/lib.rs:827`).

His words:

> … adding that or any kind of artifact code to make a router (or ANY fava crate) need to do ANYTHING special to call onto ANY part of fava is an absolute disaster and we need a better approach.

2026-09-10 11:59, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: RULE-DECIDED. A type parameter every router and protocol crate must carry to take `&Fava` is the artifact code he rejected; the two stores are also treated two ways. Erase it as Events does.

Work: simplify. Publications holds `Arc<dyn PublicationStore>` (drop the `Clone` bound, which `Arc` covers); `Fava`, `FavaHandle`, `Publication`, `Outbox`, `follows`, `RelayHints` lose `<P>`. Files: `fava-publications`, `fava-publications-redb`, `fava`, `fava-router-outbox`, `fava-router-hints`, `fava-follows`, `fava-simple-groups`, examples. Size M. Risk: medium (touches the publication store trait; check the trait is object-safe once `Clone` goes). Do with or right after Not-met 1 (the constructor signature changes anyway). Plain change.

## Simplify / cohesion

- Second publish door past `.scoped()`: `Fava::publications()` returns the whole owner (`crates/fava/src/lib.rs:238-240`), whose `pub fn publish(event, PublishOptions)` (`crates/fava-publications/src/lib.rs:1314`) takes relays, routing and account directly, and `fava` re-exports `PublishOptions` (`crates/fava/src/lib.rs:18`). An app uses it: `examples/e2e/publication-progress/src/main.rs:32-36,665-667,708` (`publications.publish(.., fixed([..]))`). Rule: "I want .scoped() to be the only way of doing this kind of thing" (2026-09-17 07:59, quoted under A8). Fix: `Fava` exposes publication reads only (current state, one publication's handle), stops re-exporting `PublishOptions`, and the example publishes through `fava.scoped(..)`. Cross-area with publications/scope. S-M.
- Two doors for one publication's handle: `Fava::publication(id)` (checks the snapshot, returns `Option`, `:241-246`) beside `fava.publications().publication(id)` (unchecked, `crates/fava-publications/src/lib.rs:1179`). Rule: one way of doing things. Keep one (the `Option` one on `Fava`, if the owner stops being exposed per the item above). S.
- Second signing door past `.scoped()`: `fava.accounts().sign(builder, account)` beside `fava.sign`/`fava.scoped(..).sign`. Accounts A6 owns this; flagged, not decided here.
- NIP-42 split across two crates: `fava` builds the kind-22242 AUTH event (`AccountAuthenticationSigner`, `crates/fava/src/lib.rs:49-79`) while `fava-relay` checks kind 22242 (`crates/fava-relay/src/relay.rs:834`). Rule: "why does fava need to pass around delivery messages, translate things at all???" (2026-09-10 08:21, `docs/specs/fava.md:151`). Fix: `fava-relay` builds the AUTH event and its `AuthenticationSigner` (`crates/fava-relay/src/context.rs:40-48`) signs a given builder for an account; `fava`'s bridge shrinks to calling `Accounts::wait_and_sign`. Authentication area. S.
- Doctests that assert removed APIs: `compile_fail` blocks for the removed `fava.with_account(..)` (`crates/fava/src/lib.rs:30-37`) and the removed `EventInput::Builder(builder, relays)` (`:304-314`) encode awareness of old shapes. Rule: "Positive or negative awareness are both awareness. We should simply delete "legacy" bullshit." (2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, in `docs/specs/product.md:94`). Delete both; keep the `handles_do_not_apply_defaults` one (`:296-302`), which states a current rule, not an old API. S.
- Two constructors for one job (`new`, `with_transport_and_authentication`): covered by Not-met 1 + 3.
- `install_relays`/`install_routing`: covered by A10.
- `Fava<P>` type parameter leaking into routers and protocol crates: covered by A12.
- Twelve account passthroughs: covered by A7.
- Naming drift: `Fava::account_state()` returns `Accounts::snapshot()`, `switch_account`/`log_out` rename `select_account`/`remove_account`; all go with A7.

## Summary

Counts: SETTLED 5 (Not-met 1 stores at construction incl. pad fava-assembly; Not-met 2 crate folders; Not-met 3 AUTH at construction; A7 `log_in` part; A5 shutdown/View). RULE-DECIDED 4 (A7 the other eleven passthroughs; `Fava::accept` keep + reword; A10 installs; A12 erase `P`). NOT-A-THING 2 (A3 routers at construction; A8 default handle). OPEN 0.

Nothing in the `fava` area needs him. The two items the spec left Open (A2's AUTH spelling, A7's other passthroughs) are answered by his 2026-09-07 hedge that delegates spelling and by his one-way rule plus his own `engine.sessions` / `fava.sessions` sketches. The only related decision for him sits in accounts: whether `Accounts` gets a one-call "attach signer and make current".

Order (dependencies, smallest first):
1. Delete the twelve account passthroughs; move callers to `fava.accounts()` (S). Delete the two legacy `compile_fail` doctests (S). Reword `Fava::accept`'s doc and drop the pad leftover (S).
2. Move the kind-22242 construction into `fava-relay` (S, with the authentication reviewer).
3. One constructor taking the stores, with a policy list and a transport option; `Fava` builds Accounts/Events/Publications; delete `with_transport_and_authentication`, `install_relays`, `install_routing` (M). Remove the second publish door (`Fava::publications()` read-only, no `PublishOptions` re-export) and one of the two `publication(id)` doors in the same change (S-M).
4. Erase `P` (`Arc<dyn PublicationStore>`) through fava, routers and protocol crates (M), right after 3.
5. Regroup crate folders by purpose (M, mechanical), last and alone, because it conflicts with every open branch.
6. The policy chain and shipped policies are authentication's; they plug into the slot from step 3.
