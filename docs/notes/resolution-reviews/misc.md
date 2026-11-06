# Resolution review: misc

Reviewer for `docs/specs/misc.md` at `master` 40187b4 (no git remote; `git remote -v` prints nothing). Inputs read in full: `docs/specs/misc.md`, `AGENTS.md`, `docs/notes/agents-md-rules.md`, pad `/Users/pablofernandez/Work/fava2/pads/loose-ends` paths `directives.md`, `default.md`, `questions-from-specs.md`; `notes-dx.md` and `notes-client-capabilities.md` were audited by two Sonnet agents against master, and I re-checked their disputed claims (below). Corpus searches ran over `fava2-person.jsonl` and `predecessors-person.jsonl` (text, injected goal text, and the preceding agent message where noted).

## OpenSpec (A6)

### misc A6: does OpenSpec stay?

Today: `openspec/` on master holds `config.yaml` (the untouched template), `specs/` with 9 capability specs (`account-app`, `derived-values`, `e2e-repl`, `event-cache`, `event-ingest`, `event-subscriptions`, `observable-states`, `relay-access`, `scoped-fava-defaults`), and `changes/archive/` with 35 archived changes (235 files); `openspec/changes/` has no active change (`git ls-tree --name-only master openspec/changes/` lists only `archive`). The last archive, `2026-09-25-e2e-account-repl`, was made after the 2026-09-24 19:57 DigDig goal. DigDig itself (`~/Work/dig`, 764ded1) tracks zero OpenSpec files (`git ls-files | grep -i -c openspec` = 0) and its AGENTS.md line 43 says "Record material product decisions in `docs/specs/` before or with the implementation." fava2's `AGENTS.md:38` already carries the same rule ("record the decision in `docs/specs/` before or with the implementation"). The pad `directives.md` Process section says the opposite ("Design lands as a change under `openspec/changes/<name>/` … validated with `openspec validate <name> --strict`").

Everything on master that still depends on OpenSpec (`git grep -l -i openspec master`, minus `spikes/` and `openspec/`):
- `docs/testing.md:96`: benchmark results go "in the owning change's `benchmarks.md`" (a change folder).
- `crates/fava/tests/multiplexing.rs:10`: points to `openspec/changes/event-ingest-matching/benchmarks.md`, a path that no longer exists (the change is archived under `2026-09-24-event-ingest-matching`).
- `after-numbers.md:32`: cites `openspec/changes/event-cache-stores/benchmarks.md` (also moved to archive); `docs/specs/verification.md:599` points readers to `after-numbers.md`.
- `API-EXPLORATION.md:9`, `API-FOUNDATIONS.md:57`, `API-IMPLEMENTATION-PLAN.md:56-68`: retired planning documents at the repo root that drive OpenSpec workflows (see Simplify).
- `openspec/changes/archive/*/verification.md` (10 files) and `…/2026-09-15-event-cache-stores/benchmarks.md`: the only record of gate runs and benchmark numbers.
- `docs/specs/*.md`: only quotes of the user's words (not dependencies).
- Outside the repo: the pad directive above; the user-level `openspec-*` / `opsx:*` skills; `questions-from-specs.md` line 29 ("where benchmarks.md lives depends on the OpenSpec decision").

His words:

> use of openspec is approved and openspec is initialized

2026-09-04 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> these openspecs keep growing and growing in scope and no one wants to actually build fucking anything

2026-09-14 19:15, Codex session `01a0a13f-975b-75b0-a3da-b7832f5fe3be`.

> literally the only thing I don't want... I said like a million times I don't want post-EOSE fucking merge... is that shit seriously not persisted in a fucking of this shit openspecs bullshits?

2026-09-14 19:16, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. He expected his decisions to be recorded durably; OpenSpec was then the place.

> I'm not sure why you marked on the tracker most of the items as "done"; the done criteria and subitems for each one of the things should be:
>
> …
>
> * the openspec proposal has been written by a fucking subagents
> * the openspec shit has been validated as not expanding the scope beyond what pablo agreed with
> * implementation of the openspec proposal

2026-09-17 15:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

> I know we were doing some stuff with openspec, pads and stuff

2026-09-23 10:19, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`.

> review how specs are stored/produced in ~/Work/dig/docs/specs and modify fava2 to do exactly the same

2026-09-24 19:57, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. A goal objective; the last word on how fava2 records design. His last OpenSpec mention in the corpus is 2026-09-23 10:19 (searched `open ?spec|opsx`, 60 hits, none after).

Verdict: split.
- **A6a. `openspec/specs/` (9 capability specs): RULE-DECIDED, delete.** Since 3b57f68/40187b4 the design is in `docs/specs/` (AGENTS.md:9-12, "`docs/specs/` is the product as designed"). A second, older design record is two doors for one thing, and "exactly the same" as DigDig has no such directory. Rules: one door per thing; "do you not understand that "just in case" is pollution?" (quoted in misc.md, 2026-08-26 12:46).
- **A6b. `openspec/changes/archive/` (35 folders): RULE-DECIDED, delete after moving the only live facts out.** The live facts are the benchmark numbers (`2026-09-15-event-cache-stores/benchmarks.md`, `after-numbers.md`) that `docs/specs/verification.md` still leans on; everything else is history that git keeps. Same rules, plus DigDig parity.
- **A6c. Whether a design is still written as an OpenSpec proposal before code: OPEN.** His 2026-09-17 done criteria make an OpenSpec proposal a step of every tracked item; his 2026-09-24 goal says do exactly what DigDig does, which records the decision in `docs/specs/` with the code and has no proposal step. He never named OpenSpec when he changed direction, and he typed `/opsx:propose` himself (latest 2026-09-19 07:27), so this is his workflow, not only the agents'.

Work (A6a/A6b): delete; files `openspec/`, `docs/testing.md:96` (say where benchmark results go: `docs/specs/verification.md` or the commit), `crates/fava/tests/multiplexing.rs:1-12` header, `after-numbers.md` (fold its numbers into `docs/specs/verification.md`, then delete), `docs/specs/misc.md` A6 and Design line 1644. Size S-M; risk low (docs only; no build or test reads `openspec/`: `git grep -n openspec master -- '*.rs' '*.bazel' '*.toml' tools` hits only the comment in `multiplexing.rs:10`). Depends on A6c only for A6b's timing: if he keeps proposals, `openspec/changes/` stays as the working area but the archive still goes. Plain commit is enough.

Question (A6c): When you want a design written down before code, should agents still write an OpenSpec proposal (`openspec/changes/<name>/` with proposal, design, tasks, then archive), or do what DigDig does: update the area spec in `docs/specs/` and the code in one commit? Example: the account REPL landed Sep 25 as an OpenSpec change plus an archive folder; the DigDig way would have been one commit that edits `docs/specs/e2e-apps.md` Design and adds `examples/e2e/account`.

Recommendation: the DigDig way. Your 2026-09-14 complaint was that proposals grow and nothing gets built; the spec files already hold the design, so a proposal is a third copy. Keep your done criteria with "proposal" read as "Design section of the area spec updated".

## Unsourced pad rules

### misc Unsourced 1: "Never commit or push without Pablo asking."

Today: pad `directives.md` Process: "Builders work in a git worktree. Never commit or push without Pablo asking." `AGENTS.md:62-63` says the opposite ("Commit and merge finished work yourself").

His words:

> "Your “no commits without explicit authorization” rule prevented committing"
>
> WHAT?! I never said that!

2026-08-25 10:58, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> you can always push -- remove that annoying restriction

2026-08-25 19:38, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> dude, you are in charge of things, so if fucking shit is not committed/merged its on fucking you to do it!

2026-09-09 14:59, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

Verdict: SETTLED. Work: doc (pad): delete the sentence; the pad's whole directives file goes anyway (Pad audit). Size S.

### misc Unsourced 2: "Never touch another agent's worktree."

Today: pad `directives.md` Process. Not in AGENTS.md (`git grep -n -i "another agent" master -- AGENTS.md` empty; `git grep -n -i worktree master -- AGENTS.md` hits line 62).

His words:

> if something is unfinished, unmerged, review + take over

2026-07-13 09:54, Codex session `019f5ae5-2a19-7501-b2a6-d7dc0b788f17`.

> a new PR was just added by another agent; merge it when the time is right

2026-08-15 20:56, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

Verdict: SETTLED (against the rule): unfinished work in another agent's worktree is reviewed and taken over, never left. Work: doc (pad): delete. Size S.

### misc Unsourced 3: "Report faithfully … Stop and ask rather than narrowing, deferring or silently deviating from a spec."

Today: pad `directives.md` Process. AGENTS.md has no such rule (`git grep -n -i -E "faithful|stop and ask" master -- AGENTS.md` empty).

His words:

> track all the tasks of this thing on the tracker and don't let stupid bullshit burocracy like this one from stoping work

2026-09-19 09:13, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> obviously continue, don't stop mid way, give me something I can use to decide what to do next, not asking for permission before investigating further

2026-09-23 11:01, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`.

Verdict: SETTLED for the stop-and-ask half (delete it; AGENTS.md:51 "Keep going to the end" already says the opposite). The "report faithfully" half has no words of his (searched `faithful`, `skipped step` over both corpora: no hits) and nothing in AGENTS.md needs it; it is also Claude Code's own harness rule. Work: doc (pad): delete the whole bullet. Size S.

### misc Unsourced 4: "Never idle waiting for a job. Check whether it is still running; report the moment it ends."

Today: pad `directives.md` Process. AGENTS.md:59 says "wait to be woken".

His words:

> why are you constnatly using mosaico_wait? is it your way of polling without polling? I dont get it, why can't you just wait for the agent to wake up when its done if that's what you're doing?

2026-09-19 10:26, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> is the subagent actually working or is it stuck? -- not sure if its actually doing something

2026-09-15 08:29, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

Verdict: SETTLED: wait to be woken; check on an agent only when a completion notice does not arrive (as AGENTS.md:59 and agents-md-rules #25 say). Work: doc (pad): delete; AGENTS.md already right. Size S.

### misc Unsourced 5: OpenSpec mechanics (`--strict`, tasks marked only when their verification command passes)

Today: pad `directives.md` Process "OpenSpec" bullet.

His words:

> why do the drafts dont pass validation? why dont you fix them then?

2026-09-07 19:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. He asked for drafts that validate; `--strict` and the per-task verification rule have no words of his (searched `strict`: the ten hits are other uses such as "stricter rule" or agent text he pasted; `verification command`: none).

Verdict: RULE-DECIDED: goes with A6. If he keeps proposals (A6c), keep "drafts pass validation" and drop the rest as agent ceremony ("No bureaucracy that stops work", AGENTS.md:68). Work: doc (pad). Size S.

## Assumptions A1-A5, A7, A8

### misc A1: predecessor messages about working with agents still hold

Today: spec text only. Verdict: RULE-DECIDED (his "no matter in which direction I ask you to go, you leave all prior instructions behind...", misc.md 2026-09-09 20:57, already quoted). Work: none.

### misc A2: one-off requests carry no lasting demand

Verdict: NOT-A-THING: a recording convention, nothing to build. Work: none.

### misc A3: what agents decide vs what goes to him

His words:

> Whenever there’s a question for me that I need to rule on because truly it’s very subjective and an answer can’t be extrapolated from prior decisions then add it to the pad with enough context, no jargon, examples and a code sample or two to help me
> Make the call.

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED (with the 2026-08-29 17:51 boundary rule already in misc.md). `AGENTS.md:43-45` states it. Work: none. One flaw: the specs' `questions-from-specs.md` list (68 lines) is not in that form (no context, slugs like "A13", no code samples), so it fails his rule as a pad for him. Work: doc (pad): rewrite it after the resolution reviews as only the OPEN questions, each with context and a sample. Size M.

### misc A4: agents commit and merge; no remote; local path

Today: `git remote -v` prints nothing. Verdict: SETTLED (quotes under Unsourced 1; "… Keep the local path for now …" 2026-09-05 12:18, in misc.md). Work: none.

### misc A5: red build tolerated while work is in progress

Verdict: RULE-DECIDED. His words cover work in progress; whether gates may stay red after landing is not a product or architecture call, and "Keep nothing just in case / no bureaucracy" decides it: a red gate after landing is dead weight to fix, not a question. Work: none here (gate state is Verification's).

### misc A7: Symbol Gate kept though nothing runs it

Today: `.symbol-gate/policy.toml` roots list 16 paths; `crates/fava-relays` and `examples/e2e/events-lifecycle` do not exist, and 8 crates on master are missing from it (`fava-event-model`, `fava-event-store`, `fava-event-store-sqlite`, `fava-follows`, `fava-live`, `fava-relay`, `fava-relay-pools`, `fava-scope`; compared against `git ls-tree -d --name-only master crates/`).

His words:

> install ../symbol-gate in this codebase -- no limits in terms of CI and stuff like that, I just want to have a list of public symbols and be able to sign acceptance of them.

2026-09-06 13:20, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`.

Verdict: SETTLED: keep it, outside CI. The stale roots defeat "a list of public symbols": 8 of 22 crates are not listed. Work: code (config): set roots to the current crates (or `crates/*` if the tool takes a glob). Size S; risk none; also on Product A11 and Verification A14 (dedupe there).

### misc A8: the loops' periods

His words:

> Add a loop of 3h to keep a pad updated with the loose ends documented.

2026-09-12 08:44, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> Every architectural/design decision should be reviewed by an opus subagent that primes its context with the directives I’ve been consistently giving.

2026-09-12 09:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The same message sets the 1h anti-stall loop and the two 2h loops.

Verdict: SETTLED. Evidence that the two 2h loops are not running: both notes files end with runs dated 2026-09-14 (`notes-client-capabilities.md` "Run 9 — 2026-09-14"; `notes-dx.md` "Run 10 (Sep 14)"). Work: lead session re-creates the loops when it resumes the work (not a repo change). Note for the reviewer prompt: "the directives I've been consistently giving" is now `AGENTS.md` plus the Requested sections of `docs/specs/`, not the pad file (see Pad audit).

## Pad audit

### Pads: his instruction on stale pad content

> * signer encryption, nip46 support are not to be done yet
> * send an opus subagent to design publications+restart
> * remove/edit whatever pads have stuff that was [replaced]/already done/modified/etc

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`.

> Remove them from the pad once merged into main; don't just leave them in the pad; one things in the pad have been addressed it should be empty.

2026-08-30 15:04, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

Verdict: SETTLED. Everything below is work under this instruction; none of it needs him.

### directives.md: keep, edit, or delete each directive

Today: 62 lines, headed "Pablo's rules … Quotes are his words." It overlaps `AGENTS.md` (working rules, sourced in `docs/notes/agents-md-rules.md`) and `docs/specs/*` (design, with his words in Requested). Two rulebooks that every agent "primes from" are two doors, and the pad copy is the unsourced one.

Verdict: RULE-DECIDED: delete `directives.md`; the reviewer loop primes from `AGENTS.md` and the specs. One door per thing; "Refer to nothing that no longer exists" (`docs/specs/meta/documentation.md`). Before deleting, the per-directive check (so nothing of his is lost):

| Directive | Source found | Verdict |
|---|---|---|
| Event path "as corrected Sep 14" | his quotes (2026-09-14, in event-store/fava-events specs); "Planned as `save-before-delivery`" and the landing chain are history | his, already in specs; history part stale |
| Replaced bullets (fava-events flow one way; immediate(); relays never wait) | marked replaced in the pad itself | stale: delete |
| Watches belong to `fava-events` | "Watch doesn’t belong in the store; it belongs in fava-events" (f00390, 2026-09-11 13:38) | his; in specs |
| Store is a cache with real indexes | "This needs PROPER SUPPORT at the store level, not a hack." (f00387, 2026-09-11 12:21) | his; in specs |
| Expiry is the store's business | "Expire shouldn’t be something an outside caller calls" (f00390) | his; in specs |
| `fava-event-store` is types only | "Fava-events-store would probably just be a types thing but no implementation/runtime right?" (f00393) | his, as a question he floated |
| One scope; account only for AUTH and signing; no `req_as` | "No req_as. The use of the account is just in case a relay demands auth" (f00393) | his |
| Durability is each store's choice | "It’s a cache, if it loses things it’s completely irrelevant" (f00391) | his |
| Ephemeral never cached | "ephemeral events should never be written to the cache" (f00393) | his |
| "`cache: false` means that scope neither reads nor writes the cache" | no words (searched `neither read`, `cache: ?false` in user text: hits only f00185/f00632, which do not say it); fava-scope's spec lists it as Unsourced and master contradicts it | agent-originated: delete (fava-scope owns the question) |
| Sent REQ never replaced; send only the uncovered difference; relay REQs are `fava-relay`'s | his 2026-09-14 quotes | his; in relays spec |
| Routers are ordinary fava users; fallback last; routes only grow | "route only grows, yes, that's fine" (f00340, reaction); "ordinary consumers" is agent text he pasted (f00088, f00105) | mixed: reaction + agent wording |
| Signals mean "changed, reread"; glitch-free | agent architecture text he pasted for review (f00088, f00105); his 2026-09-10 21:02 question about it | agent-originated wording |
| Multiplexing is the headline measure | his 2026-09-14 quotes | his |
| Non-negotiables (no hacks, SRP, no speculative generality, no API for tests, unused API gets an app, decide don't ask, names, no boilerplate, fix tooling) | each carries or matches his quote; all are in AGENTS.md or product.md | his; duplicated |
| Process: OpenSpec | adoption his; mechanics not | see A6, Unsourced 5 |
| Process: Opus review primed from "this file" | f00398 says "the directives I’ve been consistently giving", not this file | his, re-point to AGENTS.md |
| Process: Gates recorded in the change's `verification.md` with the tree fingerprint | no words (searched `fingerprint`: only f00264, an agent's words he pasted) | agent-originated: delete |
| Process: worktree; never commit/push; never touch another's worktree | worktree his; the other two contradicted | Unsourced 1, 2 |
| Process: Evidence, not memory | his 2026-08-17 21:31 "PLEASE fucking VALIDATE before presenting" (in misc.md) | his; in AGENTS.md:55-56 |
| Process: Report faithfully / Never idle | Unsourced 3, 4 | delete |
| Process: Writing style laconic | his (misc.md, 2026-08-30 15:10) | his; in AGENTS.md:52 |
| Decisions: recent-check reuse; outbox LRU; cancelling a publication is KISS | his quotes in the pad | his; in routing/fava-publications specs |
| Decisions: `Known::{List, NoList}` names | agent names | agent-originated: keep only in code/spec |
| Decisions: landing order | all four named changes are archived (`2026-09-15-event-cache-stores`, `-save-before-delivery`, `-relay-subscription-sharing`, `2026-09-24-event-ingest-matching`); `scoped-operations` never landed and has no folder | stale: delete |
| Decisions: `get` dropped; store deletes a hidden event's row; Nostr rules in one shared implementation; `imbl::OrdMap`; publications never depend on the cache; AUTH reads visible to every account; a relay's first answer settles a delivery | no words found (searched `imbl\|OrdMap`, `hidden\|tombstone`, `one implementation\|shared through`, `depend.{0,30}cache`, `AUTH.{0,80}(visible\|see)`, `resend\|sent again`, `get\(\)\|by id`); some may be numbered "Yes" answers to agent lists (f00391 "2. Yes, replace whatever policy", f00393 "9. Yes"), which I could not map to items | agent-originated or unmapped reactions: belong in specs as Assumptions, not as "Pablo's rules" |
| Decisions: latest SQLite; 1M signed events + Damus/Primal samples | "SQLite version whatever is the latest one I don’t know"; "just fucking sign a million events using fava" (f00393) | his |

Work: doc (pad): read `/Users/pablofernandez/Work/fava2/pads/loose-ends`, then `pad apply /Users/pablofernandez/Work/fava2/pads/loose-ends --base <revision-read> --remove directives.md`, after confirming each "his" row is in a spec Requested section (the verifiers already checked the specs' quotes). Size S. Also correct memory note `fava2-autonomy-loops.md` (says directives live on the pad).

### default.md: stale or wrong entries

Today: pad `default.md`, "As of master 40187b4, refreshed 2026-09-25". Checked against master:

- Header: "Whether OpenSpec stays is undecided": becomes A6's outcome.
- Item 6 **Match sources**: NOT-A-THING. `Match` no longer exists (`git grep -n -E "enum Match|pub struct Match" master -- crates` empty) and results hold `EventRecord` with `sources()` (`crates/fava-subscriptions/src/lib.rs:376`, `crates/fava-event-model/src/lib.rs:101`). Delete.
- Item 8 **load-older**: replaced. `docs/specs/subscriptions.md:855-857` A26: pagination was excluded by him on 2026-09-07. Delete (fava-subscriptions reviewer owns the verdict).
- Item 11: "four apps carry an `account_result` shim" is now three (`git grep -l account_result master -- examples`: `publish-as-account`, `reactive-feed`, `relay-auth`); `live-identities` is gone. Edit.
- Item 22 and `questions-from-specs.md` both carry the `.symbol-gate` and `//:all` items: one place only.
- "Unsorted, could not verify": `relay-state-without-demand` is still open (`simple-groups/main.rs:302-313` busy-poll per the DX audit; `RelayPool` has no `connected(url)`); move to Pending. "Agent practice" and "Loops" lines duplicate AGENTS.md and A8: delete.
- "Parked" is right (his 2026-09-24 08:25 words above).

Work: doc (pad), Size S.

### notes-client-capabilities.md (197 KB) and notes-dx.md (104 KB)

Today: both last written 2026-09-14. Audit (Sonnet agents, disputed points re-checked by me):
- **Agent decisions written as settled**: `notes-client-capabilities.md` "Lead decision (Sep 14, 14:40): relays named by events never point at the user's own machine or network" and "Your call: may Outbox connect to loopback and LAN relays" are replaced by his words:

> * I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space -- update pad

2026-09-24 08:17, Claude Code session `7ec41cf4-7041-455e-a0e3-c30728765bf5`.

- "Your call: when a relay is full…" duplicates `default.md` Open decisions. The "Queued" list (22 items and a landing order) has no change behind any item (`openspec/changes/` holds only `archive`); five survive as `default.md` items 2, 4, 7, 9, 16.
- "Decided in capability run 5" (fava2 owns HTTP) is an agent decision; `default.md` item 9 repeats it as "Decided" with no quote of his. It is not his; the Protocols/Relays reviewers own whether HTTP needs him (a new crate `fava-http` is a new architectural boundary, which AGENTS.md:44 sends to him).
- `notes-dx.md` tags three notes "PARKED (Pablo, 2026-09-24)"; he parked signer encryption and NIP-46, not those notes. REPL section says "not built" (it is: `examples/crates/e2e-repl`, `examples/e2e/account`); `events-lifecycle` and `live-identities` notes name deleted apps (`git ls-tree --name-only master examples/e2e/` lists 8 apps, neither present).
- Disputed claim resolved: the capabilities agent said `Match::Unsigned` exists; it does not (search above empty). The DX agent's "`account_result` only in one app" is also wrong (three).
- Still open and not in `default.md` (DX): AUTH policy shape per app (`relay-auth/src/main.rs:80-138`); facade misses re-exports (`crates/fava/src/lib.rs:17-22`); `add_account`/`add_signer` return an always-`Ok` `Result` (`fava-accounts/src/lib.rs:460`); `follow`/`unfollow` accept any author's list (`fava-follows/src/lib.rs:52,72`); `Fava::routers` panics on a second call while `InstallError::AlreadyInstalled` is public (`crates/fava/src/lib.rs:187`); apps that prove less than claimed. Capabilities still open: profiles, relay-list reader, NIP-10 thread reading, grouped/live reaction counts, public NIP-51 lists, quotes and `#q` routing, recording the accepting relay as a source, zaps, Blossom, notifications. (These line numbers come from the agents; I re-checked only `Match`, `account_result`, `sources()`.)

Verdict: SETTLED (his 2026-09-24 08:25 instruction). Work: doc (pad): replace both files with one short list of still-open items, each one line with file:line, feeding the area specs' "not met" lists; delete the rest (runs, pins, queued lists, agent decisions, parked, replaced). Size M. Depends on the area reviewers' verdicts for the open items, so do it last.

## AGENTS.md vs docs/notes/agents-md-rules.md

### AGENTS.md: overstatements

Today: `AGENTS.md` (73 lines) condenses the 36 rules. Checked each line against the rule and his words:

- `AGENTS.md:55`: "Read the code and the documents (do not grep them) before claiming anything". His words were against grepping *instead of* reading: "why grepping known gaps instead of actually reading it?" (2026-08-18 10:22) and "review all docs -- not "grep" them" (misc.md, 2026-08-18 10:35). As written it bans the search that line 56 ("Search before saying something is missing") requires. Edit: "Read the code and documents, not only grep hits, before claiming anything."
- `AGENTS.md:45`: "Do not add safety machinery unasked". His words ask to be asked:

> before adding a bunch of crap like all these "fail safety" bullshit, I want to be asked whether it's worth it or not (with enough context to actually make the call)

2026-08-18 20:39, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. Edit: "Ask before adding safety machinery, with the context to decide." (rules #9 says this; the condensation lost it).
- `AGENTS.md:71-72`: "never with scripts" broadens "why are you using python to write the file instead of Write() tool?" (2026-08-17 15:07); acceptable, rules #36 says Python. No edit needed.
- Every other line matches its rule and quotes; the "Only valid decision standard" and "reconciliation gate" sections are DigDig's text adopted under the 2026-09-24 goal, not his fava2 words, which `agents-md-rules.md` section (a) already says.

### AGENTS.md: rules dropped in condensation

Search: `git grep -n -i -E "invariant|load bearing|costs?|one thing first|whole|earned" master -- AGENTS.md` returns nothing; the control `git grep -c -i laconic master -- AGENTS.md` returns 1. Dropped:
- #8 cost of a casually asked feature:

> I'm asking you to tell me what the demands I just casually say that would be cool to have, what those would cost

2026-09-10 11:54, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.
- #16 banned words:

> also add to your memory words I don't want you to ever use:
>
> * invariant

2026-08-17 16:02, Pi session `01a00f23-e7b5-731b-8bd6-f3c65706d130`.
- #26 one-thing-first workflows:

> scope the workflow to ONE thing to see if your shit actually works

2026-09-03 11:38, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.
- #6 (design considered whole; complexity earned) is covered by the reconciliation gate; #18 (a brief pad when exploring) is missing but minor.

Verdict: RULE-DECIDED (his words decide the text; wording is the agent's). Work: doc: `AGENTS.md` two edits and three one-line additions (cost, banned words "load bearing"/"invariant", one-thing-first). Size S. Plain commit.

## Simplify / cohesion

- **Two rulebooks** (pad `directives.md` vs `AGENTS.md`), and **two design records** (`openspec/specs/` vs `docs/specs/`). One door per thing. Delete the pad file and `openspec/specs/` (A6a).
- **Retired planning documents at the repo root**: `API-CONTRACT-PROPOSAL.md` (234 lines), `API-EXPLORATION.md` (935), `API-EXPLORATION-CONVERGED.md` (191), `API-FOUNDATIONS.md` (69), `API-IMPLEMENTATION-PLAN.md` (147), last touched 2026-09-09/10; `API-FOUNDATIONS.md:5` still says "implementation … is now authorized", and `API-IMPLEMENTATION-PLAN.md:58` drives an OpenSpec change that no longer exists. Also `notes/GAPS.md`, `notes/TO-MINE.md`, `notes/sections/subscriptions.md` (2026-09-03/05, about the retired `SPEC.md`). Nothing on master links to them (`git grep -n -E "API-(CONTRACT|EXPLORATION|FOUNDATIONS|IMPLEMENTATION)|notes/(GAPS|TO-MINE|sections)" master -- . ':!API-*' ':!spikes'` returns nothing; the same search for `after-numbers` hits `docs/specs/verification.md:599`). 40187b4 retired `SPEC.md` and `docs/architecture` but left these. `API-EXPLORATION-CONVERGED.md` was his own request ("Mark this part as settled in a file of API-EXPLORATION-CONVERGED.md", 2026-09-07 08:58); its job (record what converged) is now the ledger's and the specs'. Rule:

> no exceptions -- I don't want to keep ANY DOC or script that points to the old NMP architecture

2026-07-25 13:45, Claude Code session `6040b4c5-2926-411d-8170-2696752fcb38`. Said of NMP; the same rule is `docs/specs/meta/documentation.md` "Refer to nothing that no longer exists" and "just in case is pollution". RULE-DECIDED: delete all eight (check with the Product/Verification reviewers that no Requested quote needs them first). Size S.
- **Stale path in a test header**: `crates/fava/tests/multiplexing.rs:10` names a moved folder and says "No threshold is asserted" (Verification says false). Fix with A6b.
- **`after-numbers.md` at the root** holds the SQLite numbers `docs/specs/verification.md:599` cites; fold into that spec, delete (A6b).
- **Symbol Gate policy** lists two dead roots and misses 8 crates (A7).
- **Pad duplicates**: `default.md` item 22 and `questions-from-specs.md` lines 26-28, 57, 63 carry the same symbol-gate/`//:all`/README items; `default.md` "Agent practice"/"Loops" lines duplicate AGENTS.md.
- **Naming drift in the spec**: `docs/specs/misc.md` Design line 1644 "OpenSpec change folders remain under `openspec/` (A6)" and Design lines 1647-1650 must follow A6/A7 outcomes.

## Summary

Items: 22. SETTLED 11 (Unsourced 1-4, A3, A4, A7, A8, pad instruction, default.md cleanup, notes files); RULE-DECIDED 8 (A1, A5, A6a, A6b, Unsourced 5, directives.md deletion, AGENTS.md edits, root docs); OPEN 1 (A6c); NOT-A-THING 2 (A2, default item 6).

Order (smallest and independent first):
1. `AGENTS.md`: two rewordings, three one-line additions (S).
2. `.symbol-gate/policy.toml` roots (S).
3. Pad: delete `directives.md`; clean `default.md` (items 6, 8, 11, Unsorted, header) (S).
4. Delete root `API-*.md` and `notes/` (S).
5. A6a: delete `openspec/specs/` (S). A6b: fold `after-numbers.md` and the archived `benchmarks.md` numbers into `docs/specs/verification.md`, fix `docs/testing.md:96` and `multiplexing.rs` header, delete `openspec/changes/archive/` and `after-numbers.md`, update `docs/specs/misc.md` A6/Design (M; after Verification's reviewer settles where benchmark results live).
6. Replace `notes-*.md` with one short open list (M; last, after the area reviewers).
7. Rewrite `questions-from-specs.md` as only the OPEN questions in his format (M; after all reviewers).

Every step is a plain commit or pad edit; none needs an OpenSpec change.
