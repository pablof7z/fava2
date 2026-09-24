# Verification

How fava2 shows that it works: the local gates, the relay fixtures tests run against, the
performance benchmarks and their data, and the repository tooling. The apps that exercise the
public API end to end are in [E2E apps](e2e-apps.md); multiplexing as the headline performance
measure is a product rule in [Product](product.md); how agents run and report this work is in
[Miscellaneous](misc.md).

## Requested

Quotes before 2026-09-03 were typed in the predecessor repositories (`~/Work/nmp`, `~/Work/fava`),
which fava2 replaced; they are kept where fava2 has the same concern.

> what about the idea of measuring/comparing outbox results of NMP with established algorithms like
> NDK's, applesauce's, walshman, etc?

2026-07-12 14:55, Claude Code session `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`. An idea, not settled.
*Adjacent* (routing): it would measure the outbox router against other libraries' algorithms.

> during your evaluation, don't assume 1000 events... that's just because this has ingested almost
> nothing -- assume 1M events in the cache or some stuff like that

2026-07-13 07:45, Codex session `019f57fd-e2a9-74e3-a70b-f807bab3d9df`. An agent was tracing query
costs on a small test corpus. Performance is judged at a realistic cache size, about a million
events.

> another thing we need is to capture all the bdd scenarios we want to use to harden this design.
> Let's send opus subagents to work on that.
>
> To be clear on the scope: the bdd scenarios must cover EVERYTHING we touched on during this design
> session INCLUDING all the adjacent topics; the work is to be done hardening the intended result NOT
> what currently exists in code.
> …
> But I'm not married to this idea; if you have a better approach to propose I'm all ears, I just
> want to make sure we capture the intended scenarios that we want to support based on all the design
> work that was done throughout this session.

2026-07-28 21:58, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. The agent's replies
in this session are not in the archives; the user's next message implies it proposed not writing the
scenarios down:

> the problem with not writting down the scenarios is that your subagents might (and oftne do)
> skipping BDD and then retrofitting tests to match whatever they implemented, so while we can skip
> my too-strict approach, we need something less gameable

2026-07-28 22:06, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> ah, unless you do say we shoudl write the full scenarios now but just mark them as not-active or
> something

2026-07-28 22:07, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. The user's own suggestion. In
the same minute the user added (what, if anything, the agent said in between is not in the archives):

> I'm fine with that

2026-07-28 22:07, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

> what I don't want is for subagents to later choose what their scenarios are

2026-07-28 22:07, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. The standing point is
that the expected behavior is written from the intended design before implementation, not chosen by
whoever implements it. The not-active marker is a mechanism of that repository.

> no, a test to explicit ensure we are not able to read an old journal row is still a way of
> backwards compatibility, it's asserting not supporting an old approach, which is still encoding
> awareness of some old approach. Positive or negative awareness are both awareness. We should simply
> delete "legacy" bullshit.
>
> I'm in favour of the extreme _compat _legacy, deprecated gate
> …

2026-07-28 22:53, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`, answering an agent's
proposed rules, one of which was a test asserting that an old stored row cannot be read. See also
2026-08-30 17:54 below, and A16. The second paragraph answers another proposed rule, evidently a
gate against `_compat`, `_legacy` and deprecated code (the agent's proposal is not in the
archives). It predates the user's 2026-08-15 demands to delete the CI checks (A22).

> /goal ok, its completly hallucinated; also delete, delete the files, delete the script, delete the
> CI bullshit, delete the agents.md comment, delte, delete, delete -- we are REMOVING stupid things,
> we are REMOVING LOC, we are REMOVING surface, ok?

2026-08-13 19:32, Claude Code session `1555a6a2-5086-48e3-9e95-2478574b6efa`, about an
agent-invented API-surface snapshot, its script, and the CI job that checked it.

> …
> Important to also not over-index on burocracy and dogma it's completely acceptable if master's CI is
> red/broken for a while -- there are no external consumers so it's ok to be pragmatic and take such a
> shortcut if it will lead to avoiding unnnecessary ceremony just to get to the same destination.

2026-08-13 22:08, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`, closing a `/loop` brief
for an agent watching a refactor. A red build, even on master, does not stop work (A2).

> worth sending a sonnet subagent to review/identify/remove dead code, dead infrastructure (like
> scripts and shit like that), or perpahps unnnecessary burocratic CI bullshit

2026-08-14 06:39, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`.

> … this is the kind of bullshit you are supposed to be deciding by yourself: any governance fucking
> shit should be made a lot more pragmatic

2026-08-15 14:35, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`, answering an agent
that asked the user to review a CI check slated for branch protection.

> did you delete all those fucking stupid scripts that trigger CI rude goldberg machine bullshit? or
> did some scripts earn their keep?

2026-08-15 15:11, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> oh my god, can you please stop talking abou irrelevant "oh this gate" and "ph this knob", oh and
> this great policy script and CI bullshit. JESUS FUCKING CHRIST! Stop talking about this gates and
> fucking rubber stamping crap! I dont care about the CI gates and all this shit, I literally dont.
> …

2026-08-15 17:07, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> dude, PLEASE, I'm fucking begging you, fucking please -- delete this CI shit -- this bullshit takes
> a million years to execute, it catches basically nothing useful, PELASE I DONT WANT TO WAIT ON ANY
> OF THESE FUCKIGN GARBAGE BULLSHIT CI JOBS, LITERALLY REMOVE THEM ALL RIGHT NOW

2026-08-15 18:21, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> don't just "disable" them. DELETE THE FUCKING SCRIPTS -- THEY ARE GARBAGE, THEY DONT DO ANYTHING,
> THEY ARE JUST THERE FOR YOU TO THINK YOU ARE DOING SOMETHING PRODUCTIVE BUT YOU ARE JUST A
> MOTHERFUCKER GETTING IN THE WAY OF ACTUALLY FINISHING THINGS, I TOLD YOU LIKE 4 OR 5 TIMES TO DELETE
> THESE FUCKING SCRIPTS ALREADY -- I DONT WANT A SINGLE FUCKING CI FUCKING BULLSHIT TO RUN UNTIL I
> FUCKING SAY SO!

2026-08-15 18:23, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> ALL OF THEM, DELETE ALL THESE FUCKING SCRIPTS FUCK THEM ALL, NO FUCKING "CI" MAKE BELIEF'

2026-08-15 18:23, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. One later message
asks for a CI gate, the README symbol check of 2026-08-24 08:44 below, which the user withdrew on
2026-08-30 05:11; no other later message asks for CI (A2).

> what on earth is PR 1666 ? is that putting fixtures INSIDE actual code? with a shit feature flag?

2026-08-15 18:36, Pi session `01a00660-0c60-77b6-a519-b6a1ebea121f`, about a change that kept a test
fixture in production code behind a feature flag.

> wait, so you haven't actually used the Canary app? so what's the fucking point of it? this should be
> an app YOU use to validate things e2e! …

2026-08-16 21:58, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. *Adjacent* (e2e apps):
agents verify by running the real app, not only by its tests.

> send a sonnet subagent to ideate if there's a better way of reusing cargo build targets so that each
> worktree doesnt need to constantly use the same huge space for the same build artifacts, without
> requiring each rustc or cargo stuff to need locks (slowing down parallelization)

2026-08-17 05:23, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. Follow-ups on the
agent's shared-target answer:

> but that locks things, right? so if there are two cargo builds running they need to wait
> sequentially?

2026-08-17 08:06, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> question; what happens if there are two binaries created; are they all dumped in the shared space?
> how would agents know which one was built from their own worktree vs some other worktree that ran
> later?

2026-08-17 08:11, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> /goal Replace Cargo as the authoritative build/test system with Bazel + rules_rust, while keeping
> Cargo.toml/Cargo.lock for dependency metadata and ecosystem compatibility. Use Crate Universe for
> third-party crates. Preserve existing build/test behavior, features, build.rs/proc-macro/native
> dependencies, and developer workflows where practical.
>
> Critical requirement: multiple git worktrees must build concurrently using one shared Bazel disk
> cache without cross-worktree artifact contamination.
>
> Prove this with an automated test: create two worktrees whose binary prints different values, build
> both concurrently, execute both, verify each returns its own value, then wipe one worktree’s local
> Bazel outputs, rebuild, and demonstrate dependency cache hits without incorrect workspace output
> reuse.

2026-08-17 08:58, Claude Code session `f4689e17-ce84-4a87-a49b-e405255dc396`. The proof test was for
that migration. The shared cache is what the user wanted Bazel for; see 2026-08-25 19:45 and A17.

> prose that records something that was measured in who-knows-what conditions and under
> who-knows-what bullshit premise is probably either completely useless or actively harmful...

2026-08-19 09:21, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. A measurement record
states its conditions, or it is not worth keeping (A11).

> jesus christ, of course! that's the whole point of this thing!

2026-08-24 08:26, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. An agent admitted it
had only run automated tests with in-memory providers and never ran the REPL against a responsive
relay, and offered to do so; the user agreed, and chose the relay:

> start a croissant relay (/Users/pablofernandez/Work/croissant) and use it for this

2026-08-24 08:27, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. fava2's fixtures use
other relays (A5).

> ok, so we need some kind of script that will generate a full list of all public/exported symbols
> that any crate provides; that script should ensure that each crate's readme.md lists everything and
> doesn't list stuff that's no longer relevant.
>
> the list should be in a table or something like that where we can add text to describe what the
> fucking thing is. Cover classes, modules, symbols, whatever.
>
> and it should be CI gated such that we cna't merge without modified crates don't miss updating the
> readme
>
> the crate's readme should be able to have other stuff, obivously, like manually added descriptions
> and whatnot.
>
> let's start with that and generate the table of the simple groups crate so I can review it

2026-08-24 08:44, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Changed on 2026-08-30 05:11
below.

> 1. commit all that works
> 2. so what, red is expected, this is a wip effort

2026-08-24 11:18, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. An agent asked to leave a
pre-existing failing check red and out of scope on a dedicated branch; the user answered that red is
expected while work is in progress (A2).

> precisely for all these fucking stupid validations is why I want to have a list of all the symbols
> in the whole codebase; because you constantly add shit that's just not fucking needed! …

2026-08-24 14:02, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Why the user wants a symbol list: to
see what agents add.

> … incidentally, isn't the whole fucking point of this bazel thing that it reuses build caches so
> that each worktree doesn't use a fucking million gigabytes for the same shit?

2026-08-25 19:45, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> signing ready package? what signing ready package? motherfucker stop bothering me with the symbol
> signing -- merge without the approval motherfucker!

2026-08-26 12:36, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. An agent had said a merge
would wait for a "signing-ready package" and all 22 symbol signatures. Signing symbols does not hold
up merging; same on 2026-08-31 21:36 and 2026-09-02 21:51 below (A14).

> teh actual test that makes this thing actually worth something is.... "opt-in".... wow. nice.
>
> "thanks"

2026-08-26 14:46, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`. An agent said the live relay
round trip needs a relay URL, an existing group and an `nsec`, and stays opt-in. The user answered:

> 1. there's a relay you can run at any fucking time in /Users/pablofernandez/Work/croissant
> 2. nsec... just generate one... using fava... or using `nak` to also prove using an existing nsec
> also works
> 3. existing group id.... --> how about you fucking use test29/fava to make a fucking group?
>
> we are FUCKING TESTING THINGS!

2026-08-26 14:47, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`.

> write these fucking instructions in nip29-test.... that's the whole point of this shit!

2026-08-26 14:48, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`. The test that proves the thing
works runs against a local relay the test starts, with keys it makes, and how to run it is written
next to it (A3, A5).

> I think its stupid and I dont want it -- delete it and remove from whatever requires it

2026-08-27 11:54, Codex session `01a0430e-293c-76b3-b226-0225c6478498`, about a `falsifiers/`
directory of external test workspaces, which an agent said to repair rather than delete. Changed by
the entries of 12:12 and 2026-09-02 22:16 below.

> I wanted the falisifers bullshit removed
> …

2026-08-27 12:10, Codex session `01a0430e-a61c-7293-b617-04218a21b214`, a goal, after an agent
advised discarding the falsifier-removal worktree. It restates 11:54.

> ok, fine, I changed my mind about the falsifiers --let's revert that merge and carry on with your
> goal

2026-08-27 12:12, Codex session `01a0430e-a61c-7293-b617-04218a21b214`. The agent had just said it
would remove the falsifier workspaces. This changes 11:54 and 12:10: keep the falsifiers; the agent
reverted the removal commit. Changed again on 2026-09-02 22:16 below.

> Ok. This is good. Except the obviously retarded “no secret thing” just make up some stupid nsec and
> use it! Who the fuck cares!

2026-08-28 21:47, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. An agent reported that account
import could not be automated because secrets could only enter through a no-echo terminal prompt.

> This is TESTING surface! Even if any of that garbage reasoning made sense, which they absolutely
> fucking don’t, ALL of these data will be testing including the fucking private keys!!!
>
> This must COMPLETELY BE REMOVED, and AGENTS.md MUST BE CAREFULLY INSTRUCTED TO NEVER ADD ANY
> BULLSHIT SECUIRTY GUARDRAILS AND FUCKING RETARDED SHIT LIKE THIS!!!

2026-08-29 06:05, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`, about a guard an agent added
that classified hex secrets on input. Test keys and test data carry no security guards (A7).

> Remove that; I don’t need it anymore. Nor the list of symbols it adds in the readme (remove it from
> all the readmes) and commit in main

2026-08-30 05:11, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`, about the README
symbol-list checker. This changes 2026-08-24 08:44: no generated symbol table in READMEs and no CI
gate for it. The symbol list lives in Symbol Gate (2026-09-06 13:20 below).

> Fix it via a sonnet bg agent

2026-08-30 06:32, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. An agent reported a
test that asserted a 10 ms window and failed under parallel load; the user had it fixed rather than
tolerated (A4).

> ok, the only thing I'd push back is those malformed shape tests -- they a pretty pointless --
> there's literally nothing to be migrated so what's the point of testing how they perform under
> seeing a schema that will never be seen? those tests and, if there is any, the code that ensures
> that seeing a wrong schema fails, is completely pointless code

2026-08-30 17:54, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`, answering an agent that
planned tests for malformed persisted fields and a restart proof. The user objected to the malformed-shape
tests only. At 17:58, asked what happens to the store's schema check and its mismatch test, the user
picked "Keep it (Recommended)" over "Delete both"; that changes 17:54 for that check, which made a
stale store refuse to open with a named error. The user's later 2026-09-06 13:16 goal
([Publications](publications.md)) forbids "any type of code that allows for ANY type of
compatibility with prior versions"; it does not name the check, and a check that refuses an old store
allows no compatibility, so whether it withdraws the 17:58 answer is not settled. See A16.

> … No need to wait on symbol gate to merge. I’ll do that when I get to it. I’m explicitly saying you
> must merge them to main when done. If the tool can’t run send someone to fix it on ../symbol gate

2026-08-31 21:36, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had said
Symbol Gate blocked four changes and nobody could run it.

> so you're saying "two consumers"... one is the examples thing you just added, the other are fucking
> tests?
>
> and because of that this shitty stupid thing can't be deleted? are you serious?

2026-09-02 20:59, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. *Adjacent* (product):
a test using something is no reason to keep it. Same rule on 2026-09-11 15:42 below.

> I don't care, no need for the symbols to be signed yet, merge to main and clean upo

2026-09-02 21:51, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had reported
that nothing had signed the Symbol Gate policy and 1,497 of 1,500 symbols were unsigned, and that
signing needed the user's secret key.

> delete tools/crate_readme_api.py -- no longer needed

2026-09-02 22:14, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. An agent answered that
it was already deleted and that `tools/` now held only the four falsifiers. The user answered:

> I just don't need/want any of those tools

2026-09-02 22:16, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. This changes
2026-08-27 12:12: no falsifiers. fava2 has none.

> I want you to set up a new directory as a sibling of the Fava repo. Call it Fava two because clearly
> you are too useless. And she started with this bustle thing and rust and whatever the fuck else it
> goes. Completely blank, only only a hello world with Basel. I know this fucking bullshit.

2026-09-03 06:29, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`, dictated. fava2 starts
as a Bazel build.

> revise, revise, revise; just because something is *currently* designed as X doesn't mean is the
> right way. just because something is *implemented* as y, same thing.
>
> "current impleemtnation", "current tests", "current consumers" have literally ZERO bearing on what
> is true and what is right. …

2026-09-03 08:10, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. *Adjacent* (product):
a passing test is not evidence that a design is right.

> write experiments/\<slug>/README.md for all three experiments you suggest with the rationale,
> success/failure criteria and evaluation metrics

2026-09-04 18:36, Codex session `01a06db1-c225-71e3-898c-4aebac7055b2`. The agent said the three
briefs would share one discipline (one architectural question each, deterministic fakes, explicit
non-goals, metrics that can falsify the design); the user left the layout to it:

> if you consider these three experiments shouldn't be split into three different dirs then just put
> everything together in a single spec -- your call on that

2026-09-04 18:39, Codex session `01a06db1-c225-71e3-898c-4aebac7055b2`.

> … let's start building and testing the real infrastructure and building real things and testing
> real things. Slowly and carefully and methodically.

2026-09-04 21:50, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, after the experiments.

> install ../symbol-gate in this codebase -- no limits in terms of CI and stuff like that, I just want
> to have a list of public symbols and be able to sign acceptance of them.

2026-09-06 13:20, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`, a goal. See A14.

> … it should also include code samples of functional things that can be done with that module using
> realistic public interaces. All code samples must be 1) focused on functional code (i.e. no need for
> required boilerplate code and stuff like that), 2) be real code that, when extended with all
> required setup and `use ...` etc etc actually works and does what we expect it to do.
> …

2026-09-06 13:49, Codex session `01a076f8-f2ec-7c71-afe7-8649653db631`, a goal for crate READMEs.
*Adjacent* (product): README samples must be real, working code (A15).

> add rus with proper d(vali) example codesamples oc and proper arguments, types, etc, etc -- at least
> 90% or more of the publicly consumable interfaces, types, apis, etc, must have proper doucmentation
> and explanations.

2026-09-06 14:04, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`, a goal (typos the user's). The
doctest gate compiles and runs the rustdoc examples this produced.

> are the code samples on the readme real? or are they hallucinated? those API surfaces look NOTHING
> like the stuff in the $pad fava2/architecture

2026-09-06 19:04, Codex session `01a076f8-f2ec-7c71-afe7-8649653db631`.

> it just says Review cannot start
> POLICY_INVALID
> policy root 'crates/fava-accounts-redb' does not exist under < repo>

2026-09-06 19:16, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`, reporting that the Symbol
Gate review page an agent had called working did not start. See A14.

> what could we do to stress test the API design such that it doesn't masquerade large performance
> impacts?

2026-09-07 11:19, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent proposed starting with
snapshot copying, shared-query fan-out and pending-item matching, and said benchmark results should
be allowed to change the API; the user agreed:

> send an opus agent to plan it out and a sonnet agent to build it out

2026-09-07 11:28, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> ok, but redb event acceptance performance is irrespective of api shape and all that; that's a
> performance botleneck that needs to be assessed independently of the architecture, isn't it?

2026-09-07 14:17, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Store speed is measured on its
own, apart from the API shape. The redb event store was later deleted (2026-09-14 20:01 below).

> … engage e2e-builder whenever its possible to start creating e2e demoing apps to build and test
> things with real data (track e2e building apps as well)

2026-09-07 21:10, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (e2e apps).

> and you think that's an acceptable state?

2026-09-08 15:01, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent reported that Cargo and
Bazel ran only two small offline checks of the relay-query-routing explorer, not its relay, query or
routing scenarios, and that six example sketches did not run. It proposed moving the sketches out of
the examples; the user refused:

> no, the sketches need to be FIXED and made real!

2026-09-08 15:07, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. *Adjacent* (e2e apps): an
example's real scenarios run in the automated suites.

> I need a lot more details on the python use: what exactly are you using it for... "comparing file
> hashes" doesn't tell me anything... WHY are you comparing file hashes, whuy are you saving logs and
> exit codes, why are you enforicng deadlines? I'm asking about your fucking process, son dont
> handwave away explanations that way

2026-09-09 14:51, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent had wrapped Cargo and
Bazel runs in Python scripts that saved logs and exit codes, enforced deadlines and compared file
hashes. After its explanation (quoted by the user in the first paragraph):

> …
> wouldnit it OBVIOUSLY be better to just.... you know.... ask me and commit things???? instead of
> doing this retarded workarounds???!?!??!!
>
> "run the checks without letting a deadlock stall everything indefinitely."
>
> dont you think this should be a normal part of whatever fucking tests you are running instead of
> running them in a special magical secret way to avoid things hanging????
>
> "retain enough output to know what actually happened" >>> how about fucking improving the tooling
> instead of working around limitations???!?!?!??!?!?!?!?!?!!
>
> it sounds like all the bullshit reasons you've been reaching for fucking python is to get around, in
> fucking manual, one-at-a-time way, of stupid limitations that shouldn't exist.... how about keeping
> the big picture in mind and making hatever fixes are needed estructural instead of making bullshit
> to not have to improve thins properly

2026-09-09 14:57, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Deadlines and kept output belong
to the test runner itself (A4).

> … How does the first sub get the events that assess streaming in? What’s the big o of how we match
> these things? Have we stressed tested with real data?

2026-09-11 09:27, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, an `/explain` request.

> …
> The rebuild the whole db per accepted event is obviously completely unacceptable and must be
> properly designed.
>
> An algorithm to match incoming events with watchers obviously needs a properly optimized algorithm
> that’s stress tested and with its performance measured. …

2026-09-11 12:06, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (events):
the matcher is stress tested and measured (A8, A13).

> Also, send an opus agent to design and sonnet agent to build a competing event cache store so that e
> ensure the event store is not coupled to the current implementation. Make an SQLite adapter for
> event store that competes with Redb.

2026-09-11 12:08, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. *Adjacent* (event
store): a second implementation keeps the store contract honest. See 2026-09-14 20:01 and A12.

> Request::from shouldn’t be kept because of a fucking test! /cohesive ! /simplify
> …
> 7 just fucking sign a million events using fava with different real payloads or get some real events
> sample from damus and primal relays…

2026-09-11 15:42, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, answering an agent's
numbered questions. Its item 7 said benchmarks needed a real relay dump of about 1M events that only
the user could supply. The first line answers its item 12 (remove `Request::from`).

> The main performance measure im interested in is the multiplexing of incoming events from different
> su subscriptions to different observers

2026-09-14 06:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, after an agent's report
on store fixes and benchmark reruns. Owned by [Product](product.md); here it sets which benchmark
comes first (A9).

> meaning, how events coming from subscription1 are multiplexed to all relevant observers

2026-09-14 06:54, Pi session `01a09eae-93ba-74ac-9494-a625a3e60e62`, naming the topic of a research
request.

> the redb store should be deleted instead of updated -- completely remove it, same for memory store

2026-09-14 20:01, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. The agent was porting three
stores to a shared conformance contract with a differential test using the memory store as oracle.
*Adjacent* (event store): SQLite is the only store left (A12).

> no need to manualy migrate shit that will get deleted once migrating it finishes just to satisfy
> merging something without breaking some fucking build, who cares.... be pragmatic

2026-09-14 20:14, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, after an agent accepted deleting
the old stores on the change branch before the migration repaired their callers. A broken build
between steps of one change is acceptable (A2).

> … after include a list of measured performance (cpu, big-o complexity, memory, etc, whatever makes
> sense or whatever was/should be measured).
>
> This part should include whatever makes sense to analyze its performance under load, a one or two
> sentences on why it'd make sense, and if we've alerady run performance metrics the overall reuslts
> and a high level of how it was measured (i.e. "we measured event<>observers multiplexing with
> multiplexing 5000 events throughout 10k observers with a variance of filter complexity like large
> number of filters, large number of values, using kinds, using ids, using limit, etc, etc)

2026-09-15 07:22, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`, asking for a report pad. The
numbers in it are the user's example. A performance result is reported with how it was measured (A11).

## Assumptions

- A1. The gates are the six commands in `docs/testing.md`: `nextest run --workspace --all-targets`,
  `test --workspace --doc`, `fmt --all -- --check`, `clippy --workspace --all-targets -- -D
  warnings`, `tools/check-build-parity.sh`, and `tools/bazelw test //:all`; the Cargo builds run
  `--locked --offline`, Bazel `--nocache_test_results --repository_disable_download`, all on one
  tree. Agents choose and run them; the user did not name them (searched fava2 and predecessor messages for
  `nextest|clippy|doctest|cargo fmt|rustfmt|-D warnings`: no request from the user).
- A2. There is no CI. Nothing runs the gates on a push or merge (the repository has no CI
  configuration and no remote). This follows the user's 2026-08-15 demand that no CI run until the user
  says so. Agents run the gates before landing; that is agent practice, not the user's requirement: the user
  called a red master acceptable for a while (2026-08-13 22:08), red expected while work is in
  progress (2026-08-24 11:18), and a broken build between steps no reason for extra work
  (2026-09-14 20:14), and the user does not care about gates (2026-08-15 17:07).
- A3. Gates run offline against owned local fixtures only; the user never asked for this (searched
  for `no network|without network|offline`: every hit is about the app being offline). Network is used only to prepare: fetching
  locked dependencies and building fixture binaries, and fetching benchmark samples by hand.
  Two tests in `crates/fava/tests/autonomous_relay.rs` talk to an external relay only when
  `FAVA_TEST_RELAY_URL` or `FAVA_READ_RELAY` is set; the gates unset both, so there the tests return
  without testing anything. The user rejected opt-in live tests (2026-08-26 14:46–14:48): see
  [Requested, not met by master](#requested-not-met-by-master).
- A4. The test runner owns deadlines and output (answering 2026-09-09 14:57): each nextest test has
  a 360-second deadline with a 10-second grace, the whole run 20 minutes; retries are off; a test
  whose inherited output handles outlive it by 1 second fails; failure output is printed at once and
  again in the summary. These constants are agent choices. A timing-sensitive test that asserts a
  10 ms latency reserves the whole nextest worker pool rather than being retried.
- A5. Relay fixtures are real relays built before tests, never downloaded or built by a test: pinned
  `nostr-rs-relay` 0.8.12 (patched to report its bound address), Verse `groups_relay` for NIP-29,
  and a NIP-01 wire helper behind the NIP-42 AUTH profiles. Every fixture binds `127.0.0.1:0`. The
  choice of relays is the agent's; the user named Croissant in the predecessor repository, which
  fava2 does not use because no verified Croissant binary is in the checkout.
- A6. Relay-fixture processes are owned by one launcher, `run-supervised.py`, which kills every
  process group it started and records what it launched. These Python fixture scripts are part of
  the test suite, unlike the agent-side Python wrappers the user rejected on 2026-09-09.
- A7. Tests and example apps generate their own keys (`Keys::generate`); nothing guards test secrets.
- A8. Benchmarks are release-only `#[ignore]` tests, run by hand from an idle checkout, not gates.
  `crates/fava/tests/multiplexing.rs` also holds two non-ignored checks of its own harness that run
  in the gates. The benchmark data is `tmp/bench/signed-1m.jsonl`: 1,000,000 events signed by
  `sign-events`, authors drawn Zipf-wise from up to 100,000 keys, timestamps over 30 days, using
  real events fetched by `fetch-events` from `relay.damus.io` and `relay.primal.net` as templates.
  `tmp/` is untracked.
- A9. Multiplexing runs first. Its thresholds are agent-set constants: for example `fan_out` p99 at
  most 10 ms for shared filters at k = 10,000 and 136 ms unshared, and single-event
  `observer_latency` p99 at most 10 ms.
- A10. Store, ingest and subscription-sync benchmarks are secondary measures. The store benchmark
  runs at 10k, 100k and 1M events, the realistic size the user asked for (2026-07-13).
- A11. A measurement is recorded with its commands, corpus size, machine core count, every threshold
  result, and any cell that could not be measured, in a `benchmarks.md` beside the design record
  of the change that ran it; the SQLite store's numbers are in `after-numbers.md` at the repository
  root. Open: where measurement records live once the design-record process is settled
  ([Miscellaneous](misc.md)).
- A12. The event store's behavior is checked by one conformance suite
  (`crates/fava-event-store/tests/conformance.rs`) written against the `EventStore` trait. SQLite is
  the only implementation since the user deleted the redb and memory stores (2026-09-14), so no
  second store checks that the contract is independent of it.
- A13. Optimized algorithms are checked against a plain oracle: the event matcher against a linear
  scan, and the subscription index against an independent recomputation.
- A14. Symbol Gate is installed (`.symbol-gate/policy.toml`) to list public symbols and sign them.
  No gate runs it, and unsigned symbols never hold up a merge (2026-08-26, 2026-08-31, 2026-09-02).
  It does not yet do what the user asked for on 2026-09-06 13:20, a list of public symbols the user can
  sign: its roots name `crates/fava-relays` and `examples/e2e/events-lifecycle`, which do not exist
  on master, and miss crates such as `fava-relay`, `fava-live` and `fava-scope`. A missing root is
  what stopped review when the user tried it on 2026-09-06 (not rerun for this spec). Not met by
  master ([Requested, not met by master](#requested-not-met-by-master)).
- A15. Rustdoc examples are compiled and run by the doctest gate. Crate README samples are not
  compiled by anything (no crate includes its README as documentation), so nothing shows they are the
  real working code the user asked for ([Requested, not met by master](#requested-not-met-by-master)).
  Open: how they are checked; recommendation: compile them as doctests.
- A16. `crates/fava-publications-redb` has five tests that write an older stored layout and assert
  that it is refused (`previous_delivery_layout_…`, `reason_bearing_destination_layout_…`,
  `pre_one_event_level_layout_…`, `layout_without_stopped_fact_…`,
  `previous_relay_selection_layout_is_refused_without_modification`). The user's words pull both ways: a
  test asserting an old format is refused is still backwards compatibility (2026-07-28 22:53) and
  malformed-schema tests are pointless (2026-08-30 17:54), but at 17:58 the user kept a schema check whose
  test makes a stale store refuse to open, and the 2026-09-06 13:16 goal against compatibility code
  does not say whether such a refusal counts. `reason_bearing_destination_layout_…` was added on
  2026-09-23 (commit `2088f01`, change `remove-legacy-destination-reasons`), after those rules. A sixth, `unrouted_empty_persisted_publication_is_refused_without_modification`,
  refuses an invalid state in the current layout, not an old one. A seventh check is negative:
  `routed_destination_acquisition_reopens_without_router_metadata` asserts that a new record does not
  contain the old `"reasons"` field (`crates/fava-publications-redb/src/lib.rs:451`), which the user's
  "Positive or negative awareness are both awareness" also covers. Open: whether refusal checks of
  an older stored layout stay; recommendation: delete the five tests, the assertion and the fixture,
  following the 07-28 and 09-06 words, since fava2 has no stored data to protect.
  [Publications](publications.md) owns the code and [Product](product.md) A9 records the same finding.
- A17. `tools/bazelw` gives each checkout its own Bazel output root and disk cache under its own
  `tmp/`, overriding the shared `~/.cache/bazel-fava2-diskcache` in `.bazelrc`. That contradicts the
  user's demand that worktrees share one Bazel disk cache (2026-08-17 08:58, 2026-08-25 19:45):
  [Requested, not met by master](#requested-not-met-by-master).
- A18. fava2 has no separate scenario layer (BDD files). Expected behavior is written in the specs
  before implementation, and tests are written from it, which is how the user's 2026-07-28 demand that
  implementers not choose their own scenarios is met. Open: whether the user wants executable scenario files
  in fava2; recommendation: no.
- A19. Build parity is `tools/check-build-parity.sh`: every listed package has a Cargo manifest, a
  `BUILD.bazel` that declares its sources and manifest, and no absolute Cargo path. It does not check
  per-target dependencies.
- A20. Experiments and spikes (`experiments/`, `spikes/`) are standalone crates outside the Cargo
  workspace and the gates.
- A21. `//:all` is a hand-kept list. `//crates/fava:scoped_api` and `//crates/fava-router-hints:tests`
  are declared Bazel tests missing from it, so Bazel runs fewer tests than nextest; they should be
  added. `//crates/fava-events:workload` is also missing, but its tests already run inside
  `//crates/fava-events:ingest_bench`, which compiles the same file.
- A22. fava2 has no gate against `_compat`, `_legacy` or deprecated code. Open: whether the user's
  2026-07-28 support for such a gate survives the user's 2026-08-15 demands to delete CI checks;
  recommendation: no gate, following the 2026-08-15 demands.

## Design

fava2 is verified locally, by agents, with the repository's own tools. There is no CI (A2).
`docs/testing.md` is the runbook.

### Build

Cargo and Bazel both build the whole workspace. `Cargo.toml`/`Cargo.lock` carry dependency
metadata; Bazel (9.2.0 through Bazelisk, `rules_rust` with Crate Universe) builds the same crates and
the fixture binaries, and its `//:all` test suite lists the crate, example and fixture test targets
(A21). The Rust toolchain is pinned to 1.90 (`rust-toolchain.toml`); the Verse relay fixture
builds with its own 1.91 toolchain. `tools/cargow` and `tools/bazelw` run Cargo and Bazel with
temporary files under the checkout's `tmp/`; `tools/bazelw` also gives each checkout its own Bazel
output root and disk cache there, so worktrees do not share build outputs (A17). `tools/check-build-parity.sh` checks that each
package on its own list is declared to both Cargo and Bazel (A19). Those three scripts are all of `tools/`.

### Gates

After a one-time preparation (fetch locked dependencies; build and export the three fixture
binaries), six commands must pass on one tree: workspace nextest over all targets, doctests,
`fmt --check`, clippy with `-D warnings`, build parity, and Bazel `//:all` without cached results
(A1). They run offline with only local fixtures (A3). The two external-relay tests in
`crates/fava/tests/autonomous_relay.rs` return at once in the gates, because both relay variables
are unset. The nextest profile in
`.config/nextest.toml` gives every test a deadline, runs no retries, fails leaked output handles and
prints failures at once (A4). Bazel applies its own test timeouts.

### Relay fixtures

Tests that need a relay start a real one on the machine. The ordinary relay is Bazel's
`//:nostr-rs-relay` (source in `fixtures/nostr-rs-relay`, kept out of the root Cargo workspace);
the NIP-29 relay is `//:verse-groups-relay`; `//examples/crates/e2e-support:nip01-wire` verifies
AUTH events for the NIP-42 profiles (A5). `examples/crates/e2e-support/live/run-supervised.py`
starts a named profile (`ordinary`, `auth-accept`, `auth-decline`, `auth-refuse`, `auth-silence`,
`auth-stale`, `auth-matrix`, `ordinary-auth-*`, `post-handshake-close`, `publication-progress`,
`reactive-feed`, `simple-groups`, `simple-groups-qualification`), passes each
relay's bound URL to the app as `FAVA_E2E_*_URL`, and tears every process down (A6). Its README is
the reference for each profile. Test keys are generated per run (A7). What each app proves is in
[E2E apps](e2e-apps.md).

### Benchmarks

Performance runs are release-only and outside the gates (A8). `examples/crates/event-samples`
produces the data: `fetch-events` collects real verified events from Damus and Primal, and
`sign-events` signs a million-event corpus from them. The runs, in order:

- `crates/fava/tests/multiplexing.rs`: events arriving on many relay REQs, often the same event from
  several relays, verified once and delivered to many subscriptions and observers: `fan_in`,
  `fan_out`, `observer_latency`, `slow_observer`, `memory` and `accept_baseline` (A9).
- `crates/fava-events`: the matcher's linear baseline (`matcher::tests::bench`) and `ingest_bench`.
- `crates/fava-subscriptions/tests/sync_bench.rs`.
- `crates/fava-event-store/tests/bench.rs`: SQLite fill, save, query and count at 10k, 100k and 1M
  events (A10).

Each run is recorded with the conditions it ran under (A11).

### Correctness checks beyond unit tests

The event store has one trait-level conformance suite (A12). The event matcher and the subscription
index are checked against plain oracles (A13). The E2E apps run their real scenarios in both
Cargo and Bazel.

### Documentation checks

Rustdoc examples are compiled and run by the doctest gate; README samples are not (A15). Symbol Gate
lists and signs public symbols, outside the gates; its policy names roots that do not exist, so
review does not cover the current crates (A14). Five tests in `fava-publications-redb` assert that
older stored layouts are refused, and one asserts the old `"reasons"` field is absent (A16).

### Requested, not met by master

The user decided these; master does not do them.

- Live tests are not opt-in: the test that proves something works starts a local relay, makes its
  own keys and runs every time ("we are FUCKING TESTING THINGS!", 2026-08-26). Firm. Master's two
  `autonomous_relay` tests run only when an external relay URL is set, and the gates unset it (A3).
- A list of fava2's public symbols the user can sign ("I just want to have a list of public symbols and be
  able to sign acceptance of them", 2026-09-06 13:20). Firm. Master's Symbol Gate policy names
  `crates/fava-relays` and `examples/e2e/events-lifecycle`, which do not exist, and leaves out
  current crates (A14).
- README code samples are real code that works once setup is added (2026-09-06 13:49). Firm. Master
  does not compile README samples, so nothing checks this (A15; how to check it is open).
- Worktrees share one Bazel disk cache ("Critical requirement", 2026-08-17 08:58; "the whole fucking
  point of this bazel thing", 2026-08-25 19:45). Firm; the first was said in the predecessor
  repository. Master's `tools/bazelw` gives each checkout its own cache (A17).
