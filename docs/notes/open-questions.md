# Consolidated questions: cross-area conflicts in the 15 resolution reviews

Checked against local `master` ebd9e30 (no remote configured; `git fetch` has nothing to fetch). Reviews read from
`docs/notes/resolution-reviews/*.md`. His words were searched in `fava2-person.jsonl`, `predecessors-person.jsonl`,
`family-predecessors-person.jsonl` (`lens2/merged.json` holds the same predecessor and family rows; it adds none).
The fava2 corpus ends 2026-09-24 19:57; nothing he said after that is covered.

## Part 1. The conflicts

### 1. A cache-off scope: does it still write to the cache?

Reviews: events says SETTLED, don't write (M, inside `fava-events`); event-store and scope say OPEN, recommend "the
flag controls reading only".

> 10 no. Also, ephemeral events should never be written to the cache. One ray REQ serves several subscriptions but it’s not the event cache the one that multiplexes to active observers like I said a million times! It’s fava-events the one that matches and delivers to active subscribers.

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Item 10 was "`cache: false` affects reads only, and every event is still written to the cache: **yes**. One relay REQ serves several scopes, so "don't store" can't be per scope." He said no and rejected the reason given.

> 6 no

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Item 6: replacements and deletions still reach the cache with the cache off.

> "selected": ["Adopt side-thread design"]

2026-09-14 11:05, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The option text covers save order ("store-before-notify") and where the rules live. It says nothing about the cache flag.

> sources.cache = query the cache?

2026-09-17 10:09, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. This defines what the flag reads. It does not withdraw the 09-11 answers.

Searched every message of his after 2026-09-17 10:22 for `cache`: no hits.

Verdict: SETTLED. The events are not written. He answered "no" twice and rebutted the reason the agent gave for writing
them. The 09-14 choice changed the order of save and delivery, not this. The scope review's cost estimate is wrong.
It said this needs REQ provenance in `fava-relay` (L). But every watch already carries `include_history` inside
`fava-events` (`crates/fava-events/src/lib.rs:69,107,738`), and `fava-events` matches each arriving event against the
watches. So the decision fits inside `fava-events`, as the events review says: save the event unless every watch it
matches opened with the cache off. Do it after event-store A4 (`save` returns nothing, SETTLED), because today delivery
waits on the store's `Retention::Held` (`crates/fava-events/src/lib.rs:649-686`).

Tell him when it lands; he does not need to decide. His rule is "if I say "we need X" and it makes the design for "Y"
more awkward, it's much better to be aware of it" (2026-09-03 08:03). The awkward parts: a later feed does not show an
event that only a cache-off feed wanted until a relay sends it again, and a second copy of that event from another
relay has its signature checked again.

### 2. `Fava::accept`: delete (events) or keep (fava)

> created with actual, real events signed by our own code (no need to publish them to a relay)

2026-05-18 06:29, Claude Code session `8bf75c78-7949-4fc2-a5af-85d70cfd568f`. From NMP's showcase app. It is an app job: show signed events without publishing them.

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> publish with relays=false or empty on_relays and routing false should immediately error out for publication

2026-09-18 14:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

Verdict: RULE-DECIDED: keep it. The rules are "an unused public API gets an e2e app" and "one door". `accept` is not a
second door. Publishing with nothing to send to fails on master
(`crates/fava-publications/src/lib.rs:1320-1321`, `NoDeliveryPath`), so `accept` is the only way to put a signed
event from outside the relays into the event level. Work: reword its doc (`crates/fava/src/lib.rs:247`); add
`/event accept` to the account REPL (already in the e2e-apps plan). The events review's point that `Source::Local`
labels a stranger's event as the app's own is a naming detail for that change, not a question for him.

### 3. The live wait helper (e2e-apps) vs "keep the combinators out" (subscriptions)

> no, we can keep the combinators thing out

2026-09-15 09:57, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. He was declining `wait_until`, `wait_true()` and `stream()` on `Live`, which is the helper e2e-apps proposes.

> we might add the syntax sugar later

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

No later words on combinators or waits: searched `combinator|wait_(for|until|true)|wait until|boilerplat|sugar`
after 09-15 09:58. The only hits are about scope shorthands.

Verdict: SETTLED: no wait helper in the library. The e2e-apps "fava should provide it" rule does not override his
explicit no on this exact API. Allowed: one shared helper in app code, `e2e_repl::wait_until` in
`examples/crates/e2e-repl` (`e2e-support` has no library and no fava dependency; e2e-apps A10 gives shared
plumbing to `e2e-repl`). Drop e2e-apps step 7's "live wait helper".

### 4. `/profile` in the account REPL

> That’s way too big of a surface for a single e2e app.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> Yes

2026-08-30 11:52, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. He was answering a plan that said "remove profile, contacts, relay lists, NIP-05/NIP-11, bookmarks, and HTTP-provider work entirely".

> no content kind should be treated special

2026-08-28 13:01, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

His 2026-09-24 19:55 "start building that e2e-account-repl thing; all the way" approved a plan whose message to him did
not mention `/profile`. The agent kept `/profile` on its own (`docs/specs/e2e-apps.md` A21). Verdict: SETTLED: drop
`/profile` and `scripts/profile.txt`. Publishing as the selected account and reading it back from the relay moves to
the kind-agnostic `/event publish|read --kind`.

### 5. Tests that an old stored layout is refused

The reviews disagree on one point. Publications keeps one test with a synthetic layout. Product and verification
delete all six tests.

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless -- there's literally nothing to be migrated so what's the point of testing how they perform under seeing a schema that will never be seen? those tests and, if there is any, the code that ensures that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. This session ran in `~/Work/fava`, the first Fava. His "Keep it" four minutes later was about that codebase's `validate_schema` version stamp. fava2 has no such stamp.

> this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`.

> Positive or negative awareness are both awareness.

2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

Verdict: SETTLED: delete all six refusal tests, the `.hex` fixture, the `"reasons"` assertion and the decode-time "no
delivery path" branch. The synthetic-layout test publications keeps is "testing how they perform under seeing a schema
that will never be seen", so it goes too. The spec's older "not settled" line (verification A16) is wrong.

One residue, for the agent to decide: `#[serde(deny_unknown_fields)]` (`crates/fava-publications/src/lib.rs:2488,2494,2513`)
is itself "code that ensures that seeing a wrong schema fails". Remove it in the same change as the redb → JSON-file
store (publications A18b), since that change rewrites the wire structs anyway.

### 6. Other contradictions between reviews

- **Connection state without demand.** e2e-apps says the library needs work (M). relays says it is done. Relays is
  right: `Relay` "creates no connection demand" and `connected()` returns a `Live<bool>`
  (`crates/fava-relay/src/relay.rs:238-243,399-402`), and the pool's `relay(url)` just returns that stable identity
  (`crates/fava-relay-pools/src/lib.rs:39`). RULE-DECIDED ("nothing should poll"): the two apps hold `connected()` and
  await `changed()` (`examples/e2e/simple-groups/main.rs:314`, `reactive-feed/main.rs:415`). Size S, app code only.
- **Nested scope reach.** Scope and protocols say SETTLED, with the agent picking the mechanism. Subscriptions says
  the mechanism is OPEN. Subscriptions is right. His words:

> (this scope applies to the two fava.queries inside the subscribe

2026-09-10 08:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. In his sketch the inner call is a plain `fava.query`, so no handle is passed.

> if I don't know about the tradeoff then I can't assess whether things are worth the trouble.

2026-09-10 11:45, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

  The small mechanism (A: the app passes the scoped handle to the helper) does not do what his sketch literally does.
  The literal one (B) is L. That trade-off is his to weigh: Q3 below.
- **Unsigned note through `fava-events`.** Events says OPEN (recommends yes); publications says SETTLED as master
  (no). His words settle it for events:

> when a new fava-publication happens fava-publications sends it to fava-events accept() thing, yes, even before its fucking signature arrives.

2026-09-15 11:27, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> there is no special path for watch/query/count.... everything is the same!

2026-09-19 07:26, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

  SETTLED. He described the new dependency himself (`fava-events` asks Publications for matching events), so he has
  seen the cost. His 09-07 point that the unsent note is not in the event cache still holds: it is delivered, never
  stored. Master does the opposite. Subscriptions blends publications in (`crates/fava-subscriptions/src/lib.rs:421`
  `PublicationEvents`, `:495` `support_filters`, `:508` `merge_sources`, `:519` `EventRank`), and `fava-events` has no
  publications dependency (`git grep publications master -- crates/fava-events/Cargo.toml crates/fava-events/src` exits 1;
  the control `crates/fava-subscriptions/Cargo.toml` hits). Work is L, after the held-copy change. Drop it from the
  questions.
- **Forged event from a relay.** Events says OPEN.

> if the relay provides us with an invalid signature that relay is evil and we'll flag this to the app in some way, perhaps disconnect from the relay or something

2026-07-11 08:00, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`.

  RULE-DECIDED. "Let the app know" is his every time; banning is "perhaps … or something". The smallest thing that
  meets it is a per-relay count of bad ids and signatures on the relay's state, with no automatic ban ("build the
  smallest coherent product"). Drop it from the questions.
- **Where the cache-off decision is made.** Scope says `fava-relay` REQ provenance (L); events says inside
  `fava-events` (M). Events is right; see conflict 1.
- **OpenSpec scenarios.** misc A6a deletes `openspec/specs/`. Verification A18 says the scenarios written before a
  build live there. They are compatible: A6a may go ahead, but the scenarios must then be written in the area spec's
  Design section before code. Where proposals live is Q5.
- **nextest.** Product pad-18a keeps nextest and drops `result = "fail"` (one line). Verification makes Bazel the only
  test runner and deletes nextest. Both are agent decisions. Land the one line now; verification's change replaces it
  later.
- **Misquote.** `scope.md:127` puts "no local-only publication" in quote marks. His text reads "there is "local-only"
  publication" (2026-09-18 14:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`), almost certainly a typo for
  "no". Fix the quote before it reaches a spec.
- **Account vs session.** Accounts says OPEN. Scope says `Scope::account` is a key (SETTLED, the type). These don't
  conflict: one is about the name, the other about the type. His words on the name do conflict with each other: Q6.
- **Items reviews left OPEN that his words or the rules decide:**
  - event-store A3 (store gets the scope or only the source set): RULE-DECIDED, keep the source set. His "I think the
    store should use this same scope" (2026-09-11 14:10) was about one vocabulary for the app. It is met, because the
    source set is taken from `Scope`. His 09-14 pick ("dumb store (query + save)") and his crate rule back it.
  - scope A17 (subscribe with relays on and nothing to ask): SETTLED by his own "empty relay set and a use_relays:
    true or .publish() is a failure, right?" (2026-09-07 10:09). Nothing contradicts it. Fail on `subscribe` only.
  - routing R7 ("why this relay" text): it is on his own requirements list ("this stuff is very cherry-on-top and
    shouldn't add much complexity or code at all", 2026-09-10 10:31), so build it. When is order of work, which the
    agent decides.
  - protocols A21b (next protocol crate): RULE-DECIDED, none until an app needs one (smallest product). Ask him only
    when one is proposed, since it is a new boundary.
  - protocols 10009 (same group id in two rows): RULE-DECIDED, two groups, one per row. The app combines them, per
    his "I want to be able to provide multiple relays as part of a single group" (2026-07-29 11:00), and this invents
    no product surface.
  - authentication "blocked relays from follows" policy: deferred, not built until he defines it. Ask only when that
    policy is next.

## Part 2. Questions for him

**Q1. A relay that allows only 20 open requests.** Some relays (primal, nos.lol) say in their NIP-11 document that
they accept at most 20 open subscriptions. When fava already has 20 open there and needs a 21st: should the 21st
wait until one closes, or be sent anyway so the relay refuses it and the app sees the refusal? Replacing or merging
an already-sent request is not an option: he ruled that out ("Once a subscription fucking executed IT IS NOT DUCKING
REPLACED!!!!", 2026-09-14 12:03).

```text
wait:  REQ #21 shows Pending; written when any of the 20 closes
send:  REQ #21 sent; relay answers CLOSED "too many subscriptions"; the feed shows Closed(...)
```

Recommendation: wait. The limit comes from the relay's NIP-11 document, and the queue is the pending set that already
exists.

**Q2. A relay that never answers a publish.** You post; relay1 and relay2 accept; relay3 is down for weeks. Today
fava keeps trying forever. You said "give up after a while" (2026-08-18 21:01). After how long, and what does the
publication show for relay3?

```rust
enum Sent { Accepted { message: String }, Refused { message: String }, GaveUp }
```

Recommendation: 7 days from when the post was queued, counted across restarts, then `Sent::GaveUp`. That settles
relay3 like an answer. The relay itself never gives up while something holds it; only the publication stops waiting.

**Q3. Does a scope reach the reads nested inside a read on its own?** Your sketch
`fava.scoped({account: bob, relays: [r1, r2]}).subscribe(fava.query({kinds:[0], authors: [follows_for(bob)]}))` says
the scope also applies to the inner follow-list read.

```rust
// A (small, M): the app passes the same scoped handle to the helper
let bob_view = fava.scoped(scope)?;
let feed = bob_view.subscribe(LiveFilter::from(profiles).authors(fava_follows::follows(&bob_view, [bob])?))?;
// B (large, L): nothing is passed; inner reads become descriptions the outer read opens under its scope
let feed = fava.scoped(scope)?.subscribe(LiveFilter::from(profiles).authors(fava_follows::follows_of([bob])))?;
```

B reworks `LiveFilter` and every protocol helper. Recommendation: A. It is one parameter change, and an app that
wants the inner read under a different scope passes a different handle.

**Q4. Is the author's own list of write relays capped at 2?** Reads use at most 2 relays per author. You said reads
and writes use the same criteria (2026-09-10 11:01). Alice lists 6 write relays: should her note go to all 6 or only
2? Recommendation: all 6. Readers pick 2 of her write relays, possibly different ones, so writing to only 2 means some
readers miss her notes. Cap only other people's relays (the `p`-tagged recipients) at 2, as you asked on 2026-08-11
because of DoS.

**Q5. How a design is written down before code.** Your done criteria (2026-09-17 15:10) include "the openspec
proposal has been written by a fucking subagents". Your 2026-09-24 goal says "review how specs are stored/produced in
~/Work/dig/docs/specs and modify fava2 to do exactly the same", and DigDig has no proposal step: the area spec and the
code change in one commit. Example: the account REPL landed as an OpenSpec change plus an archive folder; the DigDig
way is one commit that edits `docs/specs/e2e-apps.md` Design and adds `examples/e2e/account`. Recommendation: the
DigDig way, with "proposal" in your done criteria read as "the area spec's Design section, written by a subagent and
checked against your words before code".

**Q6 (low priority, blocks nothing). "account" or "session"?** On Sep 7 you said "Keys are NOT accounts" and agreed
to converge on "sessions". On Sep 17 you said not to rename things just because you used the name loosely, and to keep
that change minimal. Should `Accounts` / `account` become `Sessions` / `session`?

```rust
fava.accounts().select_account(alice)?;   // today
fava.sessions().select(alice)?;           // renamed
```

Recommendation: rename, as its own mechanical change after the passthrough and signing cleanup, so those changes don't
grow.

Taken off the list, because his words or the rules decide them: unsigned note through `fava-events` (settled, yes),
forged-event relay (the rules decide: a per-relay count only), cache-off (settled: not written; tell him the cost when
it lands), `Fava::accept` (keep), `/profile` (drop), wait helper (none in the library), old-layout tests (delete all),
store gets the scope (the source set), subscribe with nothing to ask (fails), "why this relay" (build it later),
next protocol crate (none yet), 10009 rows (one group per row).
