# Resolution review: verification

Master is `40187b4`. Every master fact below was checked this turn with `git grep … master` or `git show master:…`. Statements the user made on Sep 24-25 are not in the corpus and appear without quote blocks.

### verification Not-met 1: live tests always run against a local relay, never opt-in (A3)

Today: `crates/fava/tests/autonomous_relay.rs:20` and `:110` return at once unless `FAVA_TEST_RELAY_URL` / `FAVA_READ_RELAY` is set (`:21-22`, `:111-112`). `docs/testing.md:28` unsets both for the gates, so they always pass without testing anything. They are listed in `//:all` (`BUILD.bazel:44`) and declared at `crates/fava/BUILD.bazel:79`. Their checks already run elsewhere in the gates against the owned `nostr-rs-relay` fixture: the explorer (`examples/e2e/relay-query-routing-explorer/src/main.rs:155` NIP-11, `:191` `publish_owned` until `Sent::Accepted`, `:219` reads the stored events back by id; Bazel `:e2e` target). Shutdown ending a REQ is checked in `crates/fava/tests/shutdown_release.rs:784` (`read.state().is_closed()`).

His words:

> teh actual test that makes this thing actually worth something is.... "opt-in".... wow. nice.

2026-08-26 14:46, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`.

> 1. there's a relay you can run at any fucking time in /Users/pablofernandez/Work/croissant
> 2. nsec... just generate one... using fava... or using `nak` to also prove using an existing nsec
> also works
> 3. existing group id.... --> how about you fucking use test29/fava to make a fucking group?
>
> we are FUCKING TESTING THINGS!

2026-08-26 14:47, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`.

Verdict: SETTLED.

Work: delete. Delete `crates/fava/tests/autonomous_relay.rs`, its `rust_test` in `crates/fava/BUILD.bazel`, its row in `//:all`, and the `unset` line in `docs/testing.md`. The owned-fixture explorer and `shutdown_release` already cover both checks, so rewriting them onto a fixture would duplicate those tests. Size S, risk low, depends on nothing. A plain change is enough.

### verification Not-met 2: a list of public symbols he can sign (A14)

Today: `.symbol-gate/policy.toml:4-20` names `crates/fava-relays` and `examples/e2e/events-lifecycle`, which do not exist (`git ls-tree -d master crates/ examples/e2e/`). It omits eight current crates: `fava-event-model`, `fava-event-store`, `fava-event-store-sqlite`, `fava-follows`, `fava-live`, `fava-relay`, `fava-relay-pools` and `fava-scope`. Symbol Gate rejects any missing root: `~/Work/symbol-gate/crates/symbol-gate-core/src/inventory.rs:262` (`policy root … does not exist under`). That is the `POLICY_INVALID` he hit, so review cannot start today.

His words:

> install ../symbol-gate in this codebase -- no limits in terms of CI and stuff like that, I just want
> to have a list of public symbols and be able to sign acceptance of them.

2026-09-06 13:20, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`.

> it just says Review cannot start
> POLICY_INVALID
> policy root 'crates/fava-accounts-redb' does not exist under < repo>

2026-09-06 19:16, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`.

> I don't care, no need for the symbols to be signed yet, merge to main and clean upo

2026-09-02 21:51, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. This came before the 09-06 request and is about merging without waiting on signatures. It does not withdraw the tool.

Verdict: SETTLED. He wants the tool kept and working, not wired into a gate. Product A11's "delete" reading does not hold.

Work: code (config). Make the roots name every `crates/*` library; example apps are optional. Then run Symbol Gate once to confirm review starts. If the tool itself fails, fix it in `../symbol-gate`, which is his own instruction of 2026-08-31 21:36. Size S, risk low. Every future crate rename breaks the roots again, so keep the roots as one glob (`crates/*`) if Symbol Gate accepts one; otherwise the list is another hand-kept list (see Simplify). A plain change is enough.

### verification Not-met 3: README samples are real working code (A15)

Today: 22 crate READMEs hold 26 Rust samples, and all 26 are fenced `rust,ignore` (`git grep -h '^```rust' master -- 'crates/*/README.md' | uniq -c`). No crate includes its README as documentation: searching `include_str|#!\[doc` over the repo returns nothing. So no gate compiles them.

His words:

> … it should also include code samples of functional things that can be done with that module using
> realistic public interaces. All code samples must be 1) focused on functional code (i.e. no need for
> required boilerplate code and stuff like that), 2) be real code that, when extended with all
> required setup and `use ...` etc etc actually works and does what we expect it to do.

2026-09-06 13:49, Codex session `01a076f8-f2ec-7c71-afe7-8649653db631`.

> are the code samples on the readme real? or are they hallucinated? those API surfaces look NOTHING
> like the stuff in the $pad fava2/architecture

2026-09-06 19:04, Codex session `01a076f8-f2ec-7c71-afe7-8649653db631`.

Verdict: SETTLED for what is required. How it is checked is RULE-DECIDED: "Fix tooling structurally, not with workarounds" (AGENTS.md), with no new script and no new gate, since he wants no CI machinery.

Work: code. Add `#![doc = include_str!("../README.md")]` to each crate root and drop `,ignore`. Write setup as rustdoc hidden `# ` lines, which satisfies his "focused on functional code" in rendered docs. The existing doctest gate then compiles and runs every sample. Fix the samples that fail. Size M: 22 crates, and some samples need fixtures or a runtime, which call for `no_run` rather than `ignore`. Risk low. It depends on nothing, and should land after the account and API changes that rename things, or it is done twice. A plain change is enough.

### verification Not-met 4: worktrees share one Bazel disk cache (A17)

Today: `.bazelrc:1` sets `common --disk_cache=~/.cache/bazel-fava2-diskcache`. `tools/bazelw` (commit `e7cbfd6`, 2026-09-05) overrides it with `--disk_cache="$workspace/tmp/bazel-disk-cache"`, `--output_user_root="$workspace/tmp/bazel-output"` and `--repo_contents_cache=`. Every checkout therefore gets its own cache. Searching `worktree` in `tools`, `BUILD.bazel`, `*.sh`, `*.py` and `*.rs` on master returns nothing, so no test proves cross-worktree isolation. The search works: it hits `AGENTS.md` and `docs/`.

His words:

> Critical requirement: multiple git worktrees must build concurrently using one shared Bazel disk
> cache without cross-worktree artifact contamination.
>
> Prove this with an automated test: create two worktrees whose binary prints different values, build
> both concurrently, execute both, verify each returns its own value, then wipe one worktree’s local
> Bazel outputs, rebuild, and demonstrate dependency cache hits without incorrect workspace output
> reuse.

2026-08-17 08:58, Claude Code session `f4689e17-ce84-4a87-a49b-e405255dc396`. This is the predecessor's Bazel goal. fava2 "started with this bustle thing" (2026-09-03 06:29), so the reason for Bazel carries over.

> … incidentally, isn't the whole fucking point of this bazel thing that it reuses build caches so
> that each worktree doesn't use a fucking million gigabytes for the same shit?

2026-08-25 19:45, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

Verdict: SETTLED.

Work: code. In `tools/bazelw`, drop the `--disk_cache` and `--repo_contents_cache=` overrides so `.bazelrc`'s shared cache applies. Keep the per-checkout `--output_user_root`: output bases are per-workspace by nature and are what prevents contamination. Add the two-worktree proof he specified as one test script run by hand, or as a Bazel `sh_test` tagged `manual`. It must not be a gate, per 2026-08-15. Size M (the proof test). Risk medium: a shared cache plus `--nocache_test_results` has to be checked for stale action reuse, which is exactly what the proof test does. It depends on nothing. A plain change is enough.

### verification A11: where measurement records live

Today: two records exist. `after-numbers.md` sits at the repository root. `openspec/changes/archive/2026-09-15-event-cache-stores/after-numbers.md` is the same file plus a 48-line "Fix rerun" section (`diff` run this turn). So the root copy is stale and incomplete. The multiplexing record is `openspec/changes/archive/2026-09-24-event-ingest-matching/benchmarks.md`.

His words:

> prose that records something that was measured in who-knows-what conditions and under
> who-knows-what bullshit premise is probably either completely useless or actively harmful...

2026-08-19 09:21, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

On 2026-09-24 he asked for docs stored exactly like DigDig (docs/specs plus ledger). He has not said whether OpenSpec stays; misc owns that question.

Verdict: RULE-DECIDED. What a record contains is settled by his words: its conditions. Where it lives is an implementation choice ("Decide implementation…", AGENTS.md).

Work: delete and doc. Delete the root `after-numbers.md` now, since the archived copy supersedes it (keep nothing "just in case"). Keep records beside the change that ran them while OpenSpec exists. If misc's OpenSpec question removes OpenSpec, move the latest numbers into one `docs/benchmarks.md` and let git history hold the old runs. Update A11 to match. Size S, risk none. A plain change is enough.

### verification A15: how README samples are checked

Covered under Not-met 3. Verdict: RULE-DECIDED (doctest via `include_str!`). No question for him.

### verification A16: tests asserting that old stored formats are refused

Today: `crates/fava-publications-redb/src/lib.rs` holds five tests, each writing an older layout and asserting it is refused: `:476` `previous_delivery_layout_…`, `:509` `reason_bearing_destination_layout_…` (commented "Old layout", added 2026-09-23), `:554` `pre_one_event_level_layout_…`, `:626` `layout_without_stopped_fact_…` and `:660` `previous_relay_selection_layout_…`. They use the fixture `tests/fixtures/pre_one_event_level_state.hex` (`:141`, `BUILD.bazel:14,40`, "legacy fixture" at `:149`). A negative check at `:451` asserts that the old `"reasons"` field is absent. There is no schema-version check in production: `RedbPublicationStore` (`:1-114`) just calls `decode_store_state`, so an old layout fails as an ordinary decode error. The 2026-08-30 17:58 "Keep it" answer was about a `validate_schema` version check that fava2 never had. A sixth test, `:699` `unrouted_empty_persisted_publication_is_refused_without_modification`, feeds a malformed current-layout record. It exercises `crates/fava-publications/src/lib.rs:2597-2601` (`if !publication.routing && destinations.is_empty()` → "persisted publication has no delivery path"). Only a hand-built record can reach that branch, because `publish` already refuses a publication with no delivery path (`fava-publications/src/lib.rs:3394`).

His words:

> no, a test to explicit ensure we are not able to read an old journal row is still a way of
> backwards compatibility, it's asserting not supporting an old approach, which is still encoding
> awareness of some old approach. Positive or negative awareness are both awareness. We should simply
> delete "legacy" bullshit.

2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless --
> there's literally nothing to be migrated so what's the point of testing how they perform under
> seeing a schema that will never be seen? those tests and, if there is any, the code that ensures
> that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. At 17:58 he chose to keep `validate_schema`, a stored version check. fava2 has no such check, so that answer governs nothing on master.

> it doesn't matter about outside consumers -- it shouldn't mention antything one way or another -- clean design is always the north start regardless of whether there are consumers or not.

2026-09-03 08:30, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> this is an entirely new codebase with NO consumers -- until I explicitly say so, this codebase MUST remain completely free of database schema changes, legacy support, or any type of code that allows for ANY type of compatibility with prior versions of fava.

2026-09-06 13:16, Codex session `01a07332-94ab-7980-830b-cc984a9a8d65`.

> 3. nothing that was indicated to be deleted should remain with an exception, just fucking delete whatever is there, if I said that "fava-publications-redb." shouldn't exist or whatever the fuck I said, then why are you still keeping fava-publications-redb somewhere? /wtf

2026-09-23 11:21, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`.

Verdict: SETTLED. The five tests are exactly "a test to explicit ensure we are not able to read an old journal row". The `"reasons"` absence check is the "negative awareness" he named. The spec's "pulls both ways" rests on the 17:58 answer, which concerned a version check fava2 does not have.

Work: delete. Delete the five tests, the `.hex` fixture and its `BUILD.bazel` references, the `"reasons"` assertion at `:451`, and, per 08-30 17:54, the sixth test plus the `no delivery path` branch in `decode_store_state` (`fava-publications/src/lib.rs:2597-2601`). Size S, risk low. Publications owns the code: if its A18 deletes `fava-publications-redb` entirely (his 09-23 words point that way), the first five go with the crate, and only the `decode_store_state` branch and the sixth test remain for this change. Do this after or together with the Publications decision on the crate. Update verification A16 and product A9. A plain change is enough.

### verification A18: executable scenario (BDD) files

Today: master has 328 `#### Scenario` WHEN/THEN blocks in `openspec/specs/*/spec.md`, and 764 in archived changes (`git grep -h '^#### Scenario' master -- openspec/specs | wc -l`). Each change writes them before it is built. That is the "write the full scenarios now but mark them as not-active" form he accepted. A18's "fava2 has no separate scenario layer" is wrong while OpenSpec exists.

His words:

> ah, unless you do say we shoudl write the full scenarios now but just mark them as not-active or
> something

2026-07-28 22:07, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> what I don't want is for subagents to later choose what their scenarios are

2026-07-28 22:07, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

Verdict: SETTLED. Non-executable scenarios written before the build are enough. No executable BDD layer.

Work: spec. Rewrite A18: the scenarios are the OpenSpec change scenarios. If misc's OpenSpec question drops OpenSpec, the docs/specs Design sections must carry expected behavior before implementation. Size S. It depends on misc's OpenSpec answer. A plain change is enough.

### verification A22: a gate against `_compat` / `_legacy` / deprecated code

Today: no gate. Searching `_compat|_legacy|deprecated|compatibility|legacy` in `crates` and `examples` code finds real leftovers, listed under Simplify: `fava-subscriptions/src/lib.rs:367` "Compatibility projection", two dead "Compatibility entrypoint" scripts, the redb "legacy fixture", and `#[allow(deprecated)]` at `fava-event-store-sqlite/src/lib.rs:1252`.

His words:

> I'm in favour of the extreme _compat _legacy, deprecated gate

2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> ALL OF THEM, DELETE ALL THESE FUCKING SCRIPTS FUCK THEM ALL, NO FUCKING "CI" MAKE BELIEF'

2026-08-15 18:23, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> oh my god, can you please stop talking abou irrelevant "oh this gate" and "ph this knob", oh and
> this great policy script and CI bullshit. JESUS FUCKING CHRIST! Stop talking about this gates and
> fucking rubber stamping crap! I dont care about the CI gates and all this shit, I literally dont.

2026-08-15 17:07, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

Verdict: SETTLED. The later 08-15 words supersede 07-28: no gate. The rule against compatibility code stands (AGENTS.md, and 09-06 13:16), enforced by deleting such code.

Work: delete the leftovers listed under Simplify. No gate. Update A22. Size S.

### verification A21: `//:all` misses declared tests

Today: `BUILD.bazel:40-89` is a hand-written `test_suite`. Comparing it with every `rust_test` name in master's `BUILD.bazel` files: `//crates/fava:scoped_api` (declared in `crates/fava/BUILD.bazel`) and `//crates/fava-router-hints:tests` are declared but not in `//:all`, so Bazel never runs them. Nextest does run them. `//crates/fava-events:workload` is also missing, but it compiles the same `support/workload.rs` that `ingest_bench` runs.

His words: none on the list itself. "Fix tooling structurally" (AGENTS.md) and his words against hand-kept governance apply:

> … this is the kind of bullshit you are supposed to be deciding by yourself: any governance fucking
> shit should be made a lot more pragmatic

2026-08-15 14:35, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

Verdict: RULE-DECIDED.

Work: code. Replace the hand list with a pattern: gate on `tools/bazelw test //crates/... //examples/...` and delete `test_suite(name = "all")`. Then no future test can be missed. This needs `experiments/` gone first or excluded, since `experiments/reactive-grammar/BUILD.bazel` declares a `scenario` test. If a named suite is kept, add the two targets. Update `docs/testing.md` and A1/A21. Size S, risk low. It depends on the experiments/spikes deletion below.

### verification A19: build parity checks a hand-kept list

Today: `tools/check-build-parity.sh` hard-codes 32 packages (lines 6-38), which repeat `Cargo.toml` `[workspace] members` by hand. It also greps for one specific target (`"//examples/e2e/publication-progress:test"`) and for patch file names. A crate added to Cargo but not to this list escapes the check, and the missing `//:all` targets above escaped the same way.

His words:

> did you delete all those fucking stupid scripts that trigger CI rude goldberg machine bullshit? or
> did some scripts earn their keep?

2026-08-15 15:11, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> I just don't need/want any of those tools

2026-09-02 22:16, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. That answer was about the falsifier tools, but the pattern is the same.

Verdict: RULE-DECIDED (keep nothing "just in case"; one door per thing; fix tooling structurally).

Work: simplify or delete. Once the gate is `bazel test //crates/... //examples/...`, what remains of parity is "every Cargo member has a `BUILD.bazel`". Either read `members` from `Cargo.toml` in a few lines, or delete the script and rely on the pattern plus the next point. Recommendation: delete it. A crate without a `BUILD.bazel` shows up at once when `bazel test //crates/...` does not build it, and the absolute-path check guards against something no one has done in fava2. Size S, risk low. It depends on the `//:all` change.

### verification Stale header in `crates/fava/tests/multiplexing.rs`

Today: `multiplexing.rs:1-27` says "No threshold is asserted here". It points to `openspec/changes/event-ingest-matching/benchmarks.md`, a path that is now archived, and to `fava2-pad/directives.md`. The file asserts thresholds at `:1621-1628` (fan_out ≤10 ms / ≤136 ms), `:1729-1731` (observer_latency ≤10 ms) and batch head at `:1864-1938` (≤10 ms). The file also starts with `#![allow(dead_code)]` (`:29`). The batch-head ≤10 ms bound is the regression he accepted as a known limit (archived `benchmarks.md:3-7`, "not to be chased"), yet the assertion still stands. Later rows in the same record pass (`:344-347`), so the result depends on the run.

His words:

> 2. accept and move on

2026-09-23 11:21, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`. The agent's option 2 was "Accept it, record it as a known limit, close the change anyway" for the batch-head p99 of 12.3-16.6 ms against 10 ms.

Verdict: RULE-DECIDED for the header (no stale prose). SETTLED for batch head: a known limit, not chased.

Work: doc/code. Rewrite the header in two or three lines: what is measured, the thresholds, and how to run it. Point at the archived record or its successor from A11. Remove `#![allow(dead_code)]` and whatever it hides. Keep the batch-head assertion, since he did not ask to change the bound. Note beside it that the bound is a known limit, so a failing hand run is not read as news. Size S, risk none. A plain change is enough.

### verification Patched nextest and fixture supervisor reaping are not on master (pad Pending 18)

Today: `tools/` holds `bazelw`, `cargow` and `check-build-parity.sh` (`git ls-tree master tools/`). There is no `tools/nextest`, and `git log --all -- tools/nextest` is empty. The patch source is gone. `find ~/Work ~/.cache /private/tmp -name 'child-spawn-lock*'` and `mdfind` return nothing. Only the built binary survives, at `~/.cache/fava2/nextest-f29577e3…/bin/cargo-nextest` (Sep 14), plus a `provenance-inputs` list naming `child-spawn-lock.patch` and `install.sh`. `tools/cargow` (master) runs plain `cargo`, so the gate uses stock nextest. Master's supervisor already kills and checks process groups (`examples/crates/e2e-support/live/run-supervised.py:778-872`: `killpg` TERM/KILL, then "owned process groups still exist" failure). I could not verify what the missing "reaping" fix changed; no branch, commit or file for it was found (`git log --all | grep -i reap|supervis` empty). The symptom persists on master: `openspec/changes/archive/2026-09-25-e2e-account-repl/verification.md:26` records `supervised_ordinary_fixture_lifetime_checks_pass` failing with `owned resistant process survived` under a 598-test load, then passing on rerun.

His words:

> Fix it via a sonnet bg agent

2026-08-30 06:32, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. This was about a timing test failing under parallel load: fixed, not tolerated.

> "retain enough output to know what actually happened" >>> how about fucking improving the tooling
> instead of working around limitations???!?!?!??!?!?!?!?!?!!

2026-09-09 14:57, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> that agent has been running for over 2 hours -- agents that run for so long tend to have real trouble landing their work; its also hammering my computer with cargo tests and destroying the cpu -- tell it to cool it with the number of cargo builds and tests it runs

2026-09-02 07:06, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

Verdict: RULE-DECIDED (fix tooling structurally, decide implementation yourself). The flakes get fixed. How is the agent's call. See the next item for the recommended way, which makes the nextest patch unnecessary.

Work: code. (a) Supervisor flake: find why a resistant descendant survives TERM/KILL under load in `run-supervised.py` cleanup (`:800-872`) and fix it there. Size S-M. (b) Nextest: see next item. If nextest stays anyway, re-create the patch, since the source is lost. Upstreaming it to the nextest project is an outward action under his account and needs his yes. That question disappears if nextest leaves the gates. Update pad item 18.

### verification Nextest macOS leak race

Today: `.config/nextest.toml` sets `leak-timeout = { period = "1s", result = "fail" }`. With stock nextest on macOS, a sibling test spawned between `pipe()` and `fcntl(CLOEXEC)` inherits another test's stdout, so a random test is reported LEAK-FAIL under load. This was root-caused Sep 14 against nextest 0.9.133 source and matches nextest-rs/nextest#1469. It is a runner bug, not a fava leak. `openspec/changes/archive/2026-09-11-simplify-states/verification.md:14` records one such false report on `autonomous_relay`. The fix (patched nextest) is not on master (previous item).

His words: the same as the previous item (2026-08-30 06:32, 2026-09-09 14:57, 2026-09-02 07:06). Also his Bazel goal:

> /goal Replace Cargo as the authoritative build/test system with Bazel + rules_rust, while keeping
> Cargo.toml/Cargo.lock for dependency metadata and ecosystem compatibility.

2026-08-17 08:58, Claude Code session `f4689e17-ce84-4a87-a49b-e405255dc396`. This is the predecessor goal. fava2 began as a Bazel build (2026-09-03 06:29).

Verdict: RULE-DECIDED (one door per thing; fix tooling structurally; his words that Bazel is the authoritative test system).

Work: simplify. Make Bazel the one test runner. Today the gates run the whole suite twice: workspace nextest and Bazel `//:all`. That is two doors for one job, and it doubles the CPU load he complained about. Bazel already has per-target timeouts and keeps a per-target `test.log`, which answers 2026-09-09. Its configs `clippy` and `fmt-check` are in `.bazelrc:9-14`. Steps: add `rust_doc_test` targets so doctests run in Bazel, move clippy and fmt to `--config=clippy` / `--config=fmt-check`, then drop nextest and `.config/nextest.toml` from `docs/testing.md`. This removes the leak race and the lost patch, needs no upstream PR, and leaves `cargo` for running apps. Size M-L, risk medium: Bazel must run everything nextest does first, so the `//:all` pattern change comes first. Note the risk to the `threads-required` override in `.config/nextest.toml` for `the_batch_head_is_delivered_before_the_next_batch_finishes`: Bazel needs `tags = ["exclusive"]` on that target. A plain change is enough, but it rewrites `docs/testing.md` and A1/A4.

### verification pad Pending 19 / A20: `experiments/` and `spikes/` still tracked

Today: `experiments/{publication-signing-handle,reactive-grammar,semantic-demand-vs-wire-state}` and `spikes/{api-contract,api-performance}` hold 100 tracked files, last touched 2026-09-19. They are standalone and outside the workspace; nothing in `Cargo.toml`, `BUILD.bazel`, `MODULE.bazel`, `docs/testing.md`, `AGENTS.md`, `README.md` or `tools` names them (searched `experiments/|spikes/`, empty). `experiments/reactive-grammar/BUILD.bazel` declares a test, which would join any `//...` pattern.

His words:

> … let's start building and testing the real infrastructure and building real things and testing
> real things. Slowly and carefully and methodically.

2026-09-04 21:50, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. That ended the experiments phase.

Verdict: RULE-DECIDED ("Keep nothing 'just in case'", AGENTS.md). They are finished investigations against an old API, and git history keeps them.

Work: delete both directories, and remove A20 from the spec. Size S, risk none. It unblocks the `//...` pattern.

## Simplify / cohesion

- Dead "Compatibility entrypoint" shims: `examples/e2e/relay-query-routing-explorer/run-supervised.py` and `check-supervisor-lifetime.py` only `execv` the shared scripts. The pattern `relay-query-routing-explorer/run-supervised|relay-query-routing-explorer/check-supervisor-lifetime` has no caller outside themselves. The same search does hit `prepare-relay-fixture`, so it works. `run.sh`, `tests/e2e.rs:7` and `tests/bazel_e2e.rs:28` call the shared launcher directly. Rules broken: no compatibility code; keep nothing just in case. Work: delete both. S.
- `examples/crates/e2e-support/live/prepare-relay-fixture.sh` (also "Compatibility entrypoint") only echoes `$FAVA_E2E_ORDINARY_RELAY_BIN`. Its one caller is `check-local-relay.sh:43`, which the explorer README calls separate `nak` infrastructure validation, not a gate. Rule broken: no compatibility code. Work: inline the variable into `check-local-relay.sh`, or delete both if that check earns nothing; the agent decides. S.
- Root `after-numbers.md` is a stale partial copy of the archived record (A11). Rule broken: keep nothing just in case. Delete. S.
- `autonomous_relay.rs`: two tests that never run in the gates and repeat fixture tests (Not-met 1). Rule broken: no API or test kept "just in case". Delete. S.
- Two hand-kept lists copy data that exists elsewhere: `//:all` (A21) and `check-build-parity.sh` (A19) both restate the Cargo `members`. Symbol Gate `roots` is a third copy, which is why it drifted. Rule broken: one door per thing. Replace them with patterns or globs. S.
- Two test runners (nextest and Bazel) run the same suite. Rule broken: one door per thing; his CPU complaint of 2026-09-02. Bazel only (see leak race item). M-L.
- `crates/fava/tests/multiplexing.rs:29` `#![allow(dead_code)]` hides unused harness code, and its header is stale. Rule broken: no dead code. S.
- `docs/specs/verification.md` A18 wrongly says no scenario layer exists, and A16 frames the refusal tests as unsettled. Both are spec corrections. S.

## Summary

Counts: SETTLED 7 (Not-met 1 live tests, Not-met 2 Symbol Gate, Not-met 3 README samples, Not-met 4 shared cache, A16 old-format tests, A18 scenarios, A22 no gate). RULE-DECIDED 8 (A11, A15, A21, A19, multiplexing header, supervisor flake / patched nextest, leak race / one runner, experiments and spikes). OPEN 0. NOT-A-THING 0.

Order (smallest and unblocking first):
1. Delete dead things: the explorer shims, root `after-numbers.md`, `autonomous_relay.rs` with its target and `docs/testing.md` line, and `experiments/` + `spikes/` (S).
2. Fix the Symbol Gate roots and run it once (S).
3. Rewrite the `multiplexing.rs` header and drop `allow(dead_code)` (S).
4. Delete the old-layout refusal tests, fixture, `"reasons"` assertion and the `decode_store_state` no-path branch, together with Publications' decision on the redb crate (S).
5. Replace `//:all` with `//crates/... //examples/...`, and delete or derive `check-build-parity.sh` (S; after 1).
6. Stop `tools/bazelw` overriding the shared disk cache, and add his two-worktree proof as a manual test (M).
7. Make README samples doctests via `include_str!` (M; after the API renames in flight).
8. Make Bazel the one test runner (doctests, clippy, fmt in Bazel), drop nextest, fix the supervisor-lifetime flake (M-L; after 5).
9. Spec updates: A3, A11, A14, A16, A17, A18, A19, A21, A22, plus pad items 18, 19 and 22.

Questions that need him: none. The only outward action, sending the nextest patch upstream, is unnecessary if step 8 lands. If he wants nextest kept, ask then: "May an agent open a pull request on the nextest project with the macOS fix?"
