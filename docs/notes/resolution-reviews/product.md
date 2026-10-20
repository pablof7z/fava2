# Resolution review: product

Reviewer for `docs/specs/product.md` on `master` 40187b4, plus the cross-cutting items product owns
(A1, A2, A3, A9, A11), the questions pad's product lines, and the loose-ends pad items 18
(tooling), 19 (housekeeping), 22 (small leftovers) and the unsorted "stale local logs". Every
master claim below was checked this turn with `git grep … master` or `git show master:…`.
Corpus searches ran over `fava2-person.jsonl` and `predecessors-person.jsonl` (whole corpus, not the
area file).

### product A1 Cross-platform support

Today: master is Rust only. `git ls-tree -r master | grep -i -E '\.(swift|kt|kts|udl)$|uniffi|ffi|wasm'`
is empty; the same listing hits `.rs` files (`crates/fava-accounts/src/lib.rs`). No `uniffi`,
`wasm`, `cdylib` or `staticlib` in any `*.toml`/`*.bazel` (grep empty). The spec lists
cross-platform under "Requested, not met by master" as hedged.

His words:

> Until I greenlight this we should even consider completely deleting all ffi/swift/kotlin code in a way that we can bring it back in pieces when/i the moment comes

2026-08-19 15:05, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> I still want all the stuff, cross platform, delta based publishing (i.e. "follow bob" example), but the current codebase is severly broken

2026-08-19 19:35, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> … The idea is that I'm gonna start with a rewrite of all this fucking bullshit from a complete MVP standpoint, only focusing on what I wanna be able to do as a consumer of the fucking API.

2026-09-03 06:33, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`.

Searched `cross.?platform|swift|kotlin|ffi|uniffi|wasm|android|ios|native` in both corpora: no
fava2-era (Sep 3 onward) message about platforms. The hedge is not a conflict: he wants it, and he
set the trigger himself ("until I greenlight").

Verdict: SETTLED. Cross-platform returns when he greenlights it; nothing is built or asked before.

Work: spec, `docs/specs/product.md` (A1 and the "Requested, not met" bullet): say it is wanted and
waits on his greenlight, and drop "its form is not decided" as an open point. Size S, no risk, no
dependants, plain edit.

### product A2 Does compatibility return once consumers exist?

Today: no compatibility path exists (see A9 for the one remaining trace). A2 is marked "Open".

His words:

> it doesn't matter about outside consumers -- it shouldn't mention antything one way or another -- clean design is always the north start regardless of whether there are consumers or not. Complete fixation on clean design at all costs. breaking doesn't expire.

2026-09-03 08:30, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`.

Searched `consumer` over the fava2 corpus: later hits (09-10 18:52 "there are no consumers of this
shit", 09-14 18:35 "THERE ARE NO DIRECT CONSUMERS") repeat the rule; none reopens it.

Verdict: SETTLED. The rule holds until he says otherwise, and he said he will be the one to say it.
There is nothing to decide now; a hypothetical first consumer changes nothing by itself.

Work: spec, `docs/specs/product.md` A2: remove "Open:", keep the two reasons and "until I explicitly
say so". Size S, plain edit.

### product A3 / Unsourced "Derived values compute on read and are glitch-free"

Today: master does it. `crates/fava-live/src/derived.rs:1-8` (git show): "Views derived from other
views, computed when read … A read recomputes only when one of those revisions moved, and checks
after computing that none moved during the computation … two derived views that share a source
never disagree inside one read."

His words: he asked what the agent's first proposed rule meant, got the answer, and agreed.

> I don't understand what you mean by  Derived values are computed on read, with signals meaning "reread".

2026-09-10 21:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> that sounds good, /opsx:propose

2026-09-10 21:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent message he
answered explained compute-on-read as "doesn't compute anything yet. It only knows its source
changed … reads `follows`. That read works out the set", and gave glitch-freedom as the reason:
"Reading both at the moment of use always gets two values from the same account."

Searched `glitch|compute on read|computed on read|lazy|derived (value|state|projection)`: the
09-10 pair is the only fava2 exchange on it.

Verdict: SETTLED. The sentence is his agreement to the agent's explained rule, not unsourced.

Work: spec, `docs/specs/product.md`: move the sentence from Unsourced into A3 with the 21:02/21:09
exchange as its source (the Requested section already quotes 21:09). Size S.

### product A9 Tests that an older persisted layout is refused

Today: `crates/fava-publications-redb/src/lib.rs` has five tests that hand-build an old stored shape
and assert `Publications::new` refuses it: `previous_delivery_layout_is_refused_without_modification`
(:476, rewrites `"answers"` to the old `"deliveries"`), `reason_bearing_destination_layout_…` (:509,
old `{"relay","reasons"}` destination), `pre_one_event_level_layout_…` (:554, reads the fixture
`tests/fixtures/pre_one_event_level_state.hex` via `pre_one_event_level_state()` :140, which asserts
"legacy fixture must contain byte pairs"), `layout_without_stopped_fact_…` (:626),
`previous_relay_selection_layout_…` (:660, old `write_relays` field). The fixture is also listed
in `crates/fava-publications-redb/BUILD.bazel:14,40`. The negative check: `routed_destination_acquisition_reopens_without_router_metadata`
asserts `!raw.contains("\"reasons\"")` (:451). The redb store itself has no schema/version check
(`git show` of lib.rs:1-112: `create`, `open`, `read`, `commit` only); the refusal comes from the
strict decoder in `fava-publications` (`#[serde(deny_unknown_fields)]` at
`crates/fava-publications/src/lib.rs:2488,2494,2513`; `decode_store_state` :2574).

His words:

> no, a test to explicit ensure we are not able to read an old journal row is still a way of backwards compatibility, it's asserting not supporting an old approach, which is still encoding awareness of some old approach. Positive or negative awareness are both awareness. We should simply delete "legacy" bullshit.

2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless -- there's literally nothing to be migrated so what's the point of testing how they perform under seeing a schema that will never be seen? those tests and, if there is any, the code that ensures that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> Keep it (Recommended)

2026-08-30 17:58, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. His pick for "What
happens to validate_schema and its mismatch test?": the option kept one generic version-stamp
check so "A stale dev store from the previous build refuses to open with a named error rather than
partially deserializing into wrong state". It named no old shape.

> 4. there should be no schemas.... just flatten it all to 1, this is stupid, there is no need to do schemas until things start getting built on this shit!

2026-09-01 14:24, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> I said no more schema versions -- it's all version 1 until any of this crap is usable! very far from it

2026-09-01 14:49, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> 2. why that _legacy thing? I don't want any legacy bullshit

2026-09-10 09:40, Claude Code session `13618b62-0315-46a3-8a57-7f49f568dedd`.

Plus the 2026-09-06 13:16 goal quoted under A2.

The words do not pull both ways. The 17:58 answer kept a generic "a store this build did not write
refuses to open" check; it knows no old shape. The five tests each encode one specific old shape
(`deliveries`, `reasons`, `write_relays`, a missing `stopped`, a hex dump labeled "legacy
fixture"); that is exactly the 07-28 "test to explicit ensure we are not able to read an old
journal row", and the `"reasons"` absence assertion is the "negative awareness" of the same
message. The generic check the 17:58 answer kept survives as the strict decoder, which nothing
here removes.

Verdict: SETTLED.

Work: delete. In `crates/fava-publications-redb`: the five tests, `pre_one_event_level_state()`,
`tests/fixtures/pre_one_event_level_state.hex` and its two `BUILD.bazel` entries, and the
`"reasons"` assertion at :447-451 (keep the rest of that test). Keep `deny_unknown_fields`. Update
`docs/specs/product.md` A9, the "No compatibility" rule, `verification.md` A16 and
`publications.md` A18 to "settled, deleted". Size S; risk none (test-only); nothing depends on it;
plain change, no OpenSpec.

### product A9b The sixth refusal test and its decode-time check

Today: `unrouted_empty_persisted_publication_is_refused_without_modification`
(`crates/fava-publications-redb/src/lib.rs:699`) edits a current-layout record to have no
destinations and routing off, and asserts the error "persisted publication has no delivery path",
produced only by the decode-time check at `crates/fava-publications/src/lib.rs:2600-2602`
(`if !publication.routing && destinations.is_empty()`). The same condition is refused at publish
time (`:2421`, "has no delivery path"), so no build of fava2 writes such a record.

His words: the 2026-08-30 17:54 quote above ("those malformed shape tests … and, if there is any,
the code that ensures that seeing a wrong schema fails, is completely pointless code"), and:

> … always err on the side of validating LESS than OVER-validating …

2026-08-26 12:52, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

Verdict: RULE-DECIDED (his 17:54 rule names this kind of test and check; the 17:58 exception covers
one generic stale-store check, which the strict decoder already is).

Work: delete the test and the decode-time branch at `fava-publications/src/lib.rs:2600-2603`.
Size S; risk: a hand-corrupted store would load a publication that never progresses, which is the
case he called pointless. Plain change; do it in the same commit as A9.

### product A11 Symbol Gate policy names roots that do not exist

Today: `.symbol-gate/policy.toml` roots include `crates/fava-relays` and
`examples/e2e/events-lifecycle`; `git ls-tree -d master crates/ examples/e2e/` lists neither (it
lists `fava-relay`, `fava-relay-pools`, and eight e2e apps). The roots omit `fava-live`,
`fava-scope`, `fava-relay`, `fava-relay-pools`, `fava-event-model`, `fava-event-store`,
`fava-event-store-sqlite`, `fava-follows`, all present under `crates/`. `examples/**` is also in
`exclude`, so the example root lists nothing even if it existed. `../symbol-gate` exists on disk.

His words:

> install ../symbol-gate in this codebase -- no limits in terms of CI and stuff like that, I just want
> to have a list of public symbols and be able to sign acceptance of them.

2026-09-06 13:20, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`.

> generate the symbol gate of fava2 and give me the url I should use to see it

2026-09-06 19:11, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`. Five minutes later he
reported "POLICY_INVALID policy root … does not exist" (verification spec, 19:16).

> … No need to wait on symbol gate to merge. I’ll do that when I get to it. I’m explicitly saying you must merge them to main when done. If the tool can’t run send someone to fix it on ../symbol gate

2026-08-31 21:36, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> I don't care, no need for the symbols to be signed yet, merge to main and clean upo

2026-09-02 21:51, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

Searched `symbol` over both corpora: nothing after 09-06 withdraws the list-and-sign request; the
09-02/08-31/08-26 words only stop it from blocking merges.

Verdict: SETTLED. He wants a working list he can sign; it never gates a merge.

Work: code/config. Set `roots` to every `crates/fava*` directory (22 today), drop the example root,
run the Symbol Gate review once to confirm it starts, and fix `../symbol-gate` if it cannot (his
08-31 instruction). The questions pad's "delete it" recommendation is wrong and should go. Keeping
roots current as crates are added or renamed is the recurring cost; a single `crates/` root, if
the tool accepts one, removes it. Size S; risk none; no dependants; plain change.

### product Q61 Does fava2 get a UI or content-rendering layer?

Today: no UI or content-parsing crate. The workspace crates are the 22 `crates/fava*` directories
listed above; none renders or parses note content (`git ls-tree -d master crates/`).

His words:

> … the rendering itself is not important and should be kept minimal …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, about the TUI the API
exploration should imagine.

> 'silence is not a requirement' is strictly wrong -- it's the opposite -- I shouldn't have to state everything, I won't be able to. I expect proactive exploration of the space, proactive research (i.e. what else does adjacent libraries x, y and z do? what do they support? how do they architect this requirement?)

2026-09-03 08:32, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

Searched `render|component|content pars|parse content|nostr:|UI|widget`: the UI-component and
content-renderer requests are all NMP (2026-07-12, Codex `019f5703…`); the fava2-era hits are the
07:46 line above and the REPL. Nothing asks fava2 for UI.

Verdict: RULE-DECIDED. No UI layer (the 09-03 06:33 MVP scope is "what I wanna be able to do as a
consumer of the … API"). Content parsing (mentions, `nostr:` links) is a client capability the
two-hourly client-capability loop should examine against Applesauce/NDK/Welshman; if it proposes a
crate, that is a new boundary and goes to him then, with a code sample.

Work: none now; delete the line from the questions pad. Add it to the client-capability notes.

### product pad-18a Patched nextest

Today: `.config/nextest.toml` fails a test whose output handles outlive it by 1 s
(`leak-timeout = { period = "1s", result = "fail" }`), pins `nextest-version = "0.9.115"`, and
`tools/` holds only `bazelw`, `cargow`, `check-build-parity.sh` (`git ls-tree master tools`). The
patched build (nextest 0.9.128 + a child-spawn lock) lived in an uncommitted worktree; no branch on
this repository has it (`git branch -a`: master and two `proof/*` branches). The false LEAK-FAIL
is a nextest spawn race on macOS (stdout pipe inherited by a sibling before CLOEXEC is set), not a
fava2 leak.

His words: none on the patch. Searched `nextest|upstream|reap|zombie|leak|supervis|orphan` in his
messages: no hit. He was asked "Send the nextest patch upstream?" on 2026-09-14 13:58 and answered
a different question. The standing rules that apply:

> I just don't need/want any of those tools

2026-09-02 22:16, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`, about repository
tools beyond the build.

> /goal build and settle the ENTIRE nmp-publish and ALL related simplifications, removals, including running the canary through its tests and validating things work as expected for real. This should be a clean work and the whole codebase should end up cleaner -- no rationalizing "second gate" or "exceptions" or "escape hatches' NO gimmicks allowed.

2026-08-18 21:42, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

AGENTS.md: "Fix tooling structurally, not with workarounds." The `result = "fail"` choice is an
agent constant (verification A4: "These constants are agent choices").

Verdict: RULE-DECIDED. Do not carry a forked nextest in the repository. Stop failing on leaked
handles (drop `leak-timeout`'s `result = "fail"`, keep nextest's report). Fixture processes are
already killed by group in the supervisor (see 18b), which is what the check was guarding.
Filing the race upstream is an outside action on his GitHub identity; it is optional and not
needed for the fix, so it is not put to him.

Work: config, `.config/nextest.toml` (one line) and `docs/specs/verification.md` A4. Size S; risk: a
genuine descendant leak shows as a reported LEAK instead of a failure. Plain change. Remove pad
item 18.

### product pad-18b Fixture supervisor reaping

Today: `examples/crates/e2e-support/live/run-supervised.py` starts every fixture with
`start_new_session=True` (:77) and kills each group with `os.killpg` SIGTERM then SIGKILL
(:778-827). I could not find what unmerged "reaping" work the pad item refers to (no branch, no
worktree other than the two `proof/*` ones, no user words; searched above).

Verdict: NOT-A-THING, as far as can be verified: master reaps every process group it starts. If a
leaked fixture process is seen again, it is a new bug with evidence.

Work: none; delete from the pad.

### product pad-19a Long files with inline tests and test hooks in production code

Today: `crates/fava-publications/src/lib.rs` is 5,515 lines (production to :2643, `mod tests` from
:2644); `crates/fava-subscriptions/src/lib.rs` is 5,668 (`mod tests` from :2922). Beyond the test
modules, production types carry `#[cfg(test)]` hooks: in publications `test_pending_sends` (:751),
`TestSendDemand` (:777), three `TransitionPause` fields (:936-941) with
`pause_after_successful_admission_commit` (:1441), `pause_after_next_route_build` (:1765),
`pause_before_next_notification` (:2281), `inject_answer_for_test` (:1542), `condition` (:2131),
`fail` (:2180), and calls to them inside the production paths (:1417, :1719, :2266); in
subscriptions `test_metrics`/`TestOwnerMetrics` (:1060-1065), `LevelMetrics` counters incremented
inside the sync paths (:1833-1988, :2139, :2450, :2830), `holder_count` (:1393),
`one_level_reference` (:2317).

His words:

> the design should seriously fight against accepting huge crates or modules that expand multiple responsibilities and instead, when necessary, favor thin composition of carefully design external interfaces with clear repsonsibilities boundaries and state ownership.

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> there has been a lot of activity (read the mosaico channels for nmp and last 24 hours of PRs) that has zeroed-in on reducing LOC obsessively, as if that were the main goal; it's not, reducing LOC is important, but it should be a side-effect of rearchitecting nmp better, not as a goal onto itself …

2026-08-15 10:01, Codex session `01a004b7-ae07-70c1-8e50-c0e5714eed3e`.

> Request::from shouldn’t be kept because of a fucking test! /cohesive ! /simplify

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: RULE-DECIDED. Line count is not the measure; responsibilities and test-only surfaces are.
Test hooks woven into production paths are code kept for tests (his 09-11 and 09-02 20:59 rule).

Work: code, owned by the fava-publications and fava-subscriptions reviewers. Remove the `#[cfg(test)]` hooks
from production types and paths; tests that need them test observable behavior instead, or go.
Split each `lib.rs` only where it holds a separate responsibility (for example publications' store
codec `WireState`/`encode_store_state`/`decode_store_state`, :2487-2640, is its own concern). Size
M per crate; risk: some race tests lose their pause points and must be rewritten or deleted. Plain
change per crate, one at a time.

### product pad-19b Old spikes, experiments and superseded root documents

Today: `spikes/api-contract`, `spikes/api-performance` (74 tracked files, including
`spikes/api-contract/verification.log`) and `experiments/publication-signing-handle`,
`reactive-grammar`, `semantic-demand-vs-wire-state` (26 files) are tracked, outside the Cargo
workspace and the gates (verification A20). The repository root still holds
`API-CONTRACT-PROPOSAL.md` ("review status: unresolved structural choices remain"),
`API-EXPLORATION.md`, `API-EXPLORATION-CONVERGED.md`, `API-FOUNDATIONS.md`,
`API-IMPLEMENTATION-PLAN.md` (which links `docs/architecture/resource-demand.md`, deleted by
40187b4), and `notes/` (`GAPS.md` "Where SPEC.md and what he said diverge", `TO-MINE.md`,
`sections/subscriptions.md`), all last touched 2026-09-03…09-10. `.gitignore:14-17` ignores
`spikes/owner-transition*` paths that no longer exist. Only the spikes and these documents refer to
each other (`git grep` for the file names outside them hits only `docs/specs/verification.md:599`,
which names `after-numbers.md`).

His words:

> 1. Don’t even ask; of course. Check. Remove anything that’s dead code. Always (remember this)

2026-08-29 23:12, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`.

> ok, let's fold that in then --- the agent also started building some experiments -- not sure if they are still valid or useful -- they are in ./experiments

2026-09-04 21:40, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> yes, on not carrying two sources of truth for one fact.

2026-08-30 18:12, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

And today (not yet in the corpus): his 2026-09-24 goal to keep specs exactly like DigDig, the
ledger plus `docs/specs/`.

Verdict: RULE-DECIDED. The ledger holds his words and `docs/specs/` the design; the root API
documents and `notes/` are a second, stale record, and the spikes/experiments test an API that no
longer exists.

Work: delete `spikes/`, `experiments/`, the five `API-*.md`, `notes/`, and `.gitignore` lines 8 and
14-17 that name them. Keep `after-numbers.md` until verification A11 (where measurement records
live) is settled. Before deleting `API-EXPLORATION-CONVERGED.md`, confirm each "settled" point in it
is in the ledger or a spec (the fava spec's A2 builder settlement cites it). Size S; risk none; no
code depends on them. Plain change.

### product pad-22 Small doc/code leftovers

Today:
- `examples/e2e/README.md:3` says "all nine apps"; `git ls-tree -d master examples/e2e/` lists
  eight.
- `crates/fava/tests/multiplexing.rs:10-12` says "No threshold is asserted here; task 6.1 adds …";
  the file asserts `p99 <= 10.0` (:1622, :1730, :1937) and `p99 <= 136.0` (:1627). The header also
  points at `openspec/changes/event-ingest-matching/benchmarks.md` and `fava2-pad/directives.md`.
- The root `BUILD.bazel` `//:all` suite lists `//crates/fava-router-hints:routed_reads` (:67) but
  not `//crates/fava:scoped_api` (declared `crates/fava/BUILD.bazel:175`) or
  `//crates/fava-router-hints:tests` (declared `crates/fava-router-hints/BUILD.bazel:22`).
- Code comments cite archived change documents by slug and number: 25 lines across 6 files match
  `design\.md|design decision [0-9]|Decision [0-9]` and 8 lines across 4 files match
  `[Tt]ask [0-9]+\.[0-9]` (for example `crates/fava-subscriptions/src/lib.rs:2273,2594,2648,2727`,
  `crates/fava-event-store-sqlite/src/lib.rs:30`, `crates/fava-events/tests/support/workload.rs`).
- `.symbol-gate/policy.toml`: A11. The `*_refused_without_modification` tests: A9/A9b.

His words:

> that's wrong; it shouldn't be there -- there should be no "repo jargon" solidyfing a wrong term.

2026-07-28 15:40, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

Verdict: RULE-DECIDED (documentation rule "Refer to nothing that no longer exists"; AGENTS.md "no
unexplained internal jargon or change slugs"; his repo-jargon rule).

Work: doc. Fix the count; rewrite the multiplexing header to say what the file measures and
asserts; add the two targets to `//:all` (or see Simplify item 8); rewrite each slug/task comment to
say the reason in plain words, or delete it where the code says it. Size S; risk none; plain
change.

### product pad-unsorted Stale local logs and caches

Today: `git ls-tree -r master | grep -E 'RUN-.*\.log'` count 0; `.gitignore` ignores
`/examples/e2e/**/RUN-*.log`, `test-logs/` and `/tmp/`. The only tracked `.log` is
`spikes/api-contract/verification.log`, removed with pad-19b.

Verdict: NOT-A-THING for the repository; local disk housekeeping only.

Work: none; delete from the pad.

## Simplify / cohesion

1. Compatibility entrypoint scripts. `examples/e2e/relay-query-routing-explorer/run-supervised.py`
   and `…/check-supervisor-lifetime.py` say "Compatibility entrypoint" and only `execv` the shared
   copies in `examples/crates/e2e-support/live/`; nothing calls them (`git grep` for
   `relay-query-routing-explorer/(run-supervised|check-supervisor)` is empty, while
   `run-supervised` hits dozens of other files; `run.sh:5` and both tests call the shared launcher
   directly). `examples/crates/e2e-support/live/prepare-relay-fixture.sh` is labeled the same and
   only echoes `$FAVA_E2E_ORDINARY_RELAY_BIN` for `check-local-relay.sh:43`. Rule: no compatibility
   (2026-09-06 13:16), dead code (2026-08-29 23:12). Delete the two forwarders; inline the echo into
   `check-local-relay.sh` and drop the script and its two `BUILD.bazel` entries. S.
2. `RelayReply::eose` (`crates/fava-subscriptions/src/lib.rs:367-368`) is documented as
   "Compatibility projection of `status == RelayStatus::Eosed`": two fields for one fact. Readers:
   `lib.rs:2206` (internal) and one test (`tests/stream.rs:613`); the explorer sets it in a
   literal (`examples/e2e/relay-query-routing-explorer/src/main.rs:791`). Rule: his "for sure
   there shouldn't be two enums for the same thing" (2026-08-30 18:06) and "not carrying two
   sources of truth for one fact" (18:12). Delete the field; readers compare `status`. S,
   fava-subscriptions reviewer.
3. `examples/e2e/README.md` "historical request notes" (from :20; 46-line file) keeps a survey of
   his old requests with "superseded shapes" and "not compatibility promises". The ledger holds his
   words now. Rule: one source of truth (08-30 18:12). Delete the section. S, E2E apps reviewer.
4. Test hooks in production code (pad-19a). Rule: no API kept for tests (2026-09-02 20:59,
   2026-09-11 15:42). M.
5. Invented limits. `crates/fava-transport-websocket/src/lib.rs:15,233` refuses a NIP-11 document
   over `DOCUMENT_LIMIT` (1 MiB); `crates/fava-event-store-sqlite/src/lib.rs:21-23` (`MAX_PAGE`,
   `MAX_RANGES`, `RECENT_IDS_CAPACITY`), `crates/fava-events/src/lib.rs:20-21` (4,096 each) and
   `crates/fava-router-outbox/src/lib.rs:21` (`CAPACITY` 10,000) are sizing constants. His words:
   "a ton of invented "checks" … 4096 blah blah … if we can get rid of them that would be a lot
   better" (2026-08-26 13:30) and "why can't we get rid of boundedness itself?" (13:49). Each owner
   checks whether its constant refuses input (delete it) or only sizes a cache or query plan (keep
   only if measured; the outbox cache's 10,000 has his "memory budget … lru crate" agreement,
   2026-09-07 09:26). `DOCUMENT_LIMIT` refuses input: delete, or let it go with the planned HTTP
   move. S each.
6. E2E apps poll relay connection state: `examples/e2e/simple-groups/main.rs:314` sleeps 25 ms in a
   loop on `connected()`, and `examples/e2e/reactive-feed/main.rs:415` says "connections are
   polled". His "strict "nothing should poll"" (2026-09-03 08:03) and "you shouldn't try to benf
   nip29-test to work around fava suckiness" (2026-08-26 14:17). The fix belongs in fava2 (pad
   "relay-state-without-demand": relay state readable without holding the relay), then the loops
   go. Relays / E2E apps reviewers.
7. Change-slug comments in code (pad-22). Rule: no repo jargon (2026-07-28 15:40). S.
8. `//:all` is a hand-kept list that has already lost two targets (verification A21). A hand list
   that drifts is the kind of tooling AGENTS.md says to fix structurally: make the gate select test
   targets by pattern (for example `bazel test //crates/... //examples/...`, with fixture-only
   targets tagged `manual`) instead of listing them. Verification reviewer decides the pattern. S.
9. `.symbol-gate` roots as a hand list (A11): use one `crates/` root if Symbol Gate accepts it, so
   the list cannot go stale again. S.

## Summary

Counts: SETTLED 5 (A1, A2, A3, A9, A11); RULE-DECIDED 6 (A9b, Q61, pad-18a, pad-19a, pad-19b,
pad-22); OPEN 0; NOT-A-THING 2 (pad-18b, pad-unsorted logs).

No product item needs him. Every "Open" in product.md is answered by his own words or rules.

Order (smallest and independent first):
1. Spec edits for A1, A2, A3, A9 (product.md, verification.md A16, publications.md A18), in one
   docs commit. S.
2. A9 + A9b: delete the six refusal tests, the fixture, the `"reasons"` assertion and the
   decode-time "no delivery path" branch. S.
3. pad-19b: delete `spikes/`, `experiments/`, the five `API-*.md`, `notes/`, stale `.gitignore`
   lines (after confirming the CONVERGED points are in the ledger/specs). S.
4. Simplify 1 and 3: compatibility entrypoints and the e2e README history. S.
5. pad-22: README count, multiplexing header, `//:all` targets (or Simplify 8), slug comments. S.
6. A11: Symbol Gate roots, run the review once, fix `../symbol-gate` if it does not start. S.
7. pad-18a: drop fail-on-leak in `.config/nextest.toml`; update verification A4. S.
8. Simplify 2 (`RelayReply::eose`), then Simplify 5 per owner. S each.
9. pad-19a: remove test hooks and split by responsibility, publications then subscriptions. M each;
   depends on nothing above, but touches files other changes also touch, so land it last.
Delete the matching pad lines (18, 19, 22, unsorted logs, questions-pad product lines) as each lands.
