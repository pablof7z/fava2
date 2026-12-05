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
archives). It predates the user's 2026-08-15 demands to delete the CI checks (A21).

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
([fava-publications](publications.md)) forbids "any type of code that allows for ANY type of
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
signing needed the user's private key.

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
own, apart from the API shape. The old event store was later deleted (2026-09-14 20:01 below).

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

> Making master compile, or have tests passing is EXPLICITLY not a goal until everything is finished.
> We should make changes as we need them to change, commit them to master when we have logical
> progress, and once things start making sense we can start fixing build, tests, compiling, etc

2026-10-10, current conversation. This is the interim direction for the large architecture
refactor: compilation and tests are not progress goals while dependent work is being deleted and
replaced. It does not withdraw eventual user-facing proof.

> "legacy"? what the fuck is legacy; never any backwards compatib ility!
>
> and why didnt you fucking finish it you moron?

2026-10-18, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`; exact UTC times unavailable.
Separate consecutive corrections after the agent claimed completion while broken example/build
targets remained. The earlier interim permission for a red tree does not make unfinished cleanup
a completed result.

> I want the core crates (fava, subsc, publications, observ..., etc, etc) to have this stuff

2026-10-18, current conversation. *Adjacent* (subscriptions): `fava-subscriptions` ("subsc") is
named explicitly. See A24–A26 below and [fava-subscriptions](subscriptions.md) A34 and
[fava-observations](observations.md) A8 for how this pilot was carried out.

> I want the latest rust and the latest of all my dependencies

2026-10-27, current conversation. The toolchain, the Cargo dependencies and the Bazel modules are
kept on their latest releases. See the Build section.

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

### Per-crate BDD scope

> …
>
> also: the idea for the BDD of each crate is that they will be used exclusively for the behavior I've explicitly requested, it's not a replacement for unit tests and stuff like that; BDD scenarios should cover the expectactions I've explicitly described for a part of the system, and should not be expanded to add guessed/hallucinated requirements from agents

2026-10-23, Codex session `01a16291-2c9c-7472-8aa1-21a2be471463`; exact UTC message time
unavailable. This constrains the source and scope of per-crate executable scenarios; it does not
replace other checks.

> yeah, agreed; I guess it should be decided on a case by case basis -- when something is completely invented then it should not become a BDD scenario, when something is explicitly requested without anything prompting me to talk about the thing it should be covered by a BDD scenario. Things in between are subjective, the more they lean in one direction the clearer the choice and when the choice is not clear it should be asked to me directly.

2026-10-23, Codex session `01a16291-2c9c-7472-8aa1-21a2be471463`; exact UTC message time
unavailable. This clarifies how to select scenarios under the earlier scope rule: prompted decisions
are judged case by case rather than automatically included or excluded.

Asked whether the correction that deletion leaves 19 events rather than refilling to 20 belongs
in BDD, with the context that the agent had proposed the refill and the user rejected it, the user
chose:

> Exclude from BDD

2026-10-23, Codex session `01a16291-2c9c-7472-8aa1-21a2be471463`; exact UTC response time
unavailable. This decides scenario inclusion, not observation behavior.

> ok, let's make the BDD scenario "Deletion respects authorship in both arrival orders"
>
> we probably need a few scenarios?
>
> alice deletes event 1 and event 2
> event 1 (alice's) arrives in fava-events => nothing is emitted (since event 1 is deleted)
> event 2 (bob's) arrives in fava-events => emitted since alice can't delete bob's event
>
> and the opposite order?
>
> event 1 and 2 arrive, both are emitted
> alice deletes event 1 and event 2
> event 1 is emitted as deleted
>
> ----
>
> something like that? thoughts? don't just agree

2026-10-23 09:09, Codex session `01a16291-2c9c-7472-8aa1-21a2be471463`. The user proposed these
two arrival-order stories and asked for feedback. The later request authorizes executable bindings:

> update the pad, review+update all relevant crates' readmes following $write-readme , bind the 2 selected scenarios

2026-10-24, Codex session `01a16291-2c9c-7472-8aa1-21a2be471463`; exact UTC message time
unavailable.

An agent recommended replacing the infrastructure-only `fava-event-store` BDD demonstration with
the real expectation that accepted events remain readable before physical writing finishes. The
user agreed:

> ok, yeah, obviously that should be real and not bullshit

2026-10-24 14:33, Codex session `01a16291-2c9c-7472-8aa1-21a2be471463`. This authorizes binding
the existing cache-visibility expectation.

> give me the proposal to clean this up properly
>
> go for it

2026-11-06 09:41 (proposal request) and 10:12 (approval), Codex session
`01a1b02a-dfa0-71b1-b649-32cb138fd5f7`, goal message
`go for it`. An agent proposed one Bazel workflow for repository builds, runs, checks and
optimized diagnostics, removing the Cargo wrapper and Cargo-specific fixture paths while retaining
Cargo package/dependency metadata, the internal dependency resolver and consumer Cargo instructions;
the user approved. This completes the earlier Bazel direction and replaces the manual Cargo
app/benchmark workflow retained by an agent.

> Keep consumer-app packaging; clean repository workflow

2026-11-06 10:23, Codex session `01a1b02a-dfa0-71b1-b649-32cb138fd5f7`. An agent asked whether
the cleanup should replace `fava-cli swift`'s compilation of a consumer app's Cargo package, or
retain that packaging behavior while consolidating repository work around Bazel; the user chose
the latter. The Bazel repository workflow does not change the consumer packaging contract.

### A controllable mock transport

> would be good to first replicate the issue observerd in #1 and then fix it via a BDD script?

> maybe we try to reproduce it via code instead of replaying the traffic then; can we put in a mock websocket transport that behaves like what we want?

> we should build a proper websocket transport mock that allows us to control it, and probably migrate fava-feed's test to it?

2026-11-06, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`; exact UTC times
unavailable. "#1" is the feed in `examples/fava-repl/showcase/feed-hashtags/feed-hashtags.fava`
writing kind 1 REQs whose `#t` set shrank against wss://relay.damus.io while the hashtags only grew
([fava](fava.md) A53). See A30.

### fava-relay request-sharing BDD

> so what I want to have is intra-crate bdd tests that test this behavior:
>
> * when a subscription is sent to relay1 with something like kinds:[1], authors:[alice] and 1ms later, to the same relay it gets kinds:[1], authors:[bob] -- it should aggregate as one subscription with kinds:[1],authors:[alice,bob]
> * when the alice part of the subscription is alice_sub.close() the subscription for authors:[alice,bob] remains active on the relay, new events from alice make it through to the subscriber even though it called .close(), once the bob observer bob_sub.close() the [alice,bob] subscription is closed on the relay for real.
> * when the filter includes a limit is not grouped, i.e. kimds:[1], authors:[alice], limit:10 and kinds:[1],authors:[bob], limit:10 doesn't merge into one subscription, i.e. a subscription that inclues `limit`

2026-11-09, Codex session `01a1bfe2-05e1-7f43-96de-4f4dfe7d6518`; exact UTC message time
unavailable. The user corrected an agent's proposal to move the second story to `fava`:

> why n ot a bdd test on fava-relay? isn't all this behaviors of fava-relay? I don't want fava crate to absorb all behaviors that should exist in their specific crates

On the agent's claim that this could not prove continued delivery to Alice's `fava::Subscription`:

> then just don't test that part

2026-11-09, same session; exact UTC message times unavailable. This excludes observation delivery
from the requested scenarios. An agent then showed three `fava-relay` Gherkin scenarios for
pending union, shared wire lifetime after each request handle releases, and separation of distinct
limited filters. The timing was 0 ms for Alice, 1 ms for Bob and the original deadline at 5 ms;
release means dropping the request handle. The user approved those scenarios:

> sounds good to me

2026-11-09, same session; exact UTC message time unavailable. The user then authorized
implementation: "implement". The corresponding relay behavior is specified in
[fava-relay](relays.md#crate-level-bdd-for-request-sharing).

### NIP-29 simulator and relay verification

> build and run and debug an iphone app that proves this works, run it in the simulator, test it, interact with it via nak. Provision a test relay in like my kind2 server for example. No excuses. $impeccable
>
> I want a full report of everthing that was tested, results of the test, etc.

2026-11-24, current Codex conversation (session identifier unavailable). The request follows the
description of an iPhone app using `fava-simple-groups`.

### Benchmark sample tooling

> event-smples can be deletd then?

2026-12-02 12:18 UTC, Codex session `01a236ad-bd9c-7a11-8185-550421a0c27f`.

> do it

2026-12-02 12:22 UTC, same session. The user approved removing the standalone benchmark sample
crate, its two manual commands, build entries and usage docs. This retires the standalone tooling
for the September corpus experiments.

### Shared test server launcher

> having that in examples/e2e-support, at the very least, feels very out of place

2026-12-02 12:42 UTC, Codex session `01a236ad-bd9c-7a11-8185-550421a0c27f`.
The launcher was shared by `fava-repl` and the Swift app-flow tests.

### Delivery benchmark directory

> and maybe we can move the bench to ./benchmarks/... or something rust idiomatic like that?

2026-12-02 22:38 UTC, Codex session `01a236ae-b08a-7dc2-b078-15e206fa398c`.

> do it

2026-12-03 08:23 UTC, same session. The user approved the proposal to move the standalone
`fava-delivery-bench` crate to `benchmarks/fava-delivery-bench/`.

## Assumptions

- A31. **Shared test server launcher lives under `fixtures/` (2026-12-02, agent decision).**
  `fixtures/e2e-support` owns the shared launcher, its disposable relay and Blossom scripts, and
  its launcher checks. The Bazel checks include `//fixtures/...` (A20).

- A30. **`fava-transport-mock` is the one controllable in-memory transport (2026-11-06, agent
  decision on the user's words in [A controllable mock transport](#a-controllable-mock-transport)).**
  It implements `fava_relay::Transport` with one in-memory relay per URL. The test decides what each
  relay holds (`MockRelay::store`) and when events arrive on its open REQs (`MockRelay::push`), holds
  answers back and releases them (`MockTransport::silent`, `MockRelay::answer_held`), refuses REQs
  with `CLOSED` (`refuse`), caps answers (`cap`), adds strays (`stray`), takes a relay offline
  (`offline`), and reads every REQ and CLOSE written, in order (`sent`, `reqs`, `closed`). A relay
  answers a REQ as relays do: the newest matching stored events up to each filter's `limit`, newest
  first, then `EOSE`.
  ```rust,ignore
  let transport = MockTransport::new();
  let relay = transport.relay(&url);
  relay.store(history);                  // answered to later REQs
  let fava = Fava::new(store, cache, FavaRelayPools::builder(Arc::new(transport.clone())), [])?;
  relay.push(event).await;               // arrives on every open REQ it matches
  let reqs = transport.reqs();           // (relay, id, filters) of every REQ, in order
  ```
  It is its own crate rather than part of `fava-test-support` because it depends on `fava-relay`,
  whose tests use `fava-test-support`. `fava-feed`'s tests use it; its private `WorldTransport` is
  deleted.

  Every other hand-written `Transport` stand-in is replaced by it (2026-11-07, on the user's words
  in the ledger). The mock grows only by what a test of the owning crate needs and the mock should
  offer to every consumer; each candidate is judged before it is added, not added because a fake had
  it. The user approved these additions and no others ("yes, go ahead", 2026-11-07):
  1. per-relay `MockRelay::silent` and `MockRelay::refuse`; the `MockTransport` setting stays the
     default for relays without their own;
  2. publishing: a written `EVENT` is recorded (`Sent::Event`, `MockTransport::events`) and answered
     `OK true` (`refuse`: `OK false`; `silent`: held, released by `answer_held`). The mock does not
     store an accepted event or send it on open REQs;
  3. `MockRelay::disconnect` ends the connection (the relay reconnects while it has demand) and
     `MockRelay::connects` counts connection attempts, failed ones included;
  4. `MockRelay::document` serves a NIP-11 document;
  5. `on_traffic` works as in `fava-transport-websocket`: `Sending`, `Sent` and `Received` with the
     wire text, serialized, error once the connection is closed;
  6. step-by-step mode (`MockRelay::stepped`), for the tests of `fava-relay` and of any crate that
     answers each step itself: the relay answers nothing, and the test accepts or refuses each
     connection (`next_connect`), takes each written message and decides when its write ends
     (`next_write`), answers each NIP-11 fetch (`next_document`) and sends any relay message
     (`reply`, which works in every mode).

  Not approved, so not in the mock: per-message timestamps. `fava`'s `list_change_cost` test reads
  `sent()` and stamps what it sees.

  `fava-relay`'s unit tests cannot use the mock, which depends on `fava-relay`; its tests that use
  only the public API are integration tests (`crates/fava-relay/tests/relay.rs`) on the mock. The
  few unit tests that read crate-private state keep one local stand-in; see the changes list in the
  commit that moved them.

- A29. **One repository build workflow (2026-11-06).** `tools/bazelw` is the entry point for
  repository builds, program runs, checks, documentation and optimized diagnostics. Cargo manifests
  and lockfiles describe packages and dependencies and feed Crate Universe; Cargo may run inside
  dependency resolution. Repository fixture tests use declared Bazel runfiles. Consumer-facing
  Cargo dependency instructions remain valid. Repository Rust targets have one Bazel workflow;
  there is no Cargo command wrapper. `fava-cli swift` retains Cargo compilation of its supplied
  consumer native package, as explicitly selected by the user and specified in
  [Swift bindings](swift-bindings.md) A14. Existing Crate Universe helpers supply external
  dependencies; Bazel targets declare their local dependency labels.

- A28. **Indexed observation burst evidence (2026-10-21).** The release-only
  `fava-observations` diagnostic compares full-scan and indexed routing over the same
  640-stored/1,024-live-event/3,072-arrival workload at 128, 1,024 and 4,096 observers. Both paths
  use the same event-only selection/output and backfill-only limits, with identical growing results
  checked after each case. It measures
  predicate/candidate work separately from view fanout, synchronous arrival latency, steady-state
  new-event/relay/duplicate phases, actual published changes and requested live allocation bytes. The
  [report](../measurements/observation-burst.md) preserves the reproducible diagnostic, workload,
  commands, machine, raw CSVs and limitations. These measurements establish this bounded
  optimization; they do not restore the historical end-to-end multiplexing threshold benchmark.

- A27. **macOS compiler/SDK selection (2026-10-21).** The canonical Bazel configuration
  resolves the compiler and SDK together through the C/C++ toolchain's repository inputs.
  The wrapper honors explicit developer/compiler/SDK choices; otherwise it prefers installed
  Command Line Tools and falls back to the active developer tools. This also governs Rust
  native linking and host proc macros. This machine's selected Xcode clang 21.0.0/ld 27037.1
  with pinned Rust 1.90 produced a `thiserror_impl` Mach-O dylib which
  existed but `dlopen` rejected with a misaligned `LINKEDIT` string pool; rustc reported
  E0463 for its dependent crate. Selecting the compiler alone lost the SDK's system libraries;
  selecting both clears that bootstrap failure. Gates, lint strictness and shared caching
  remain unchanged. This is repository build configuration, not an application surface.
  The sysroot goes through the language-specific compile inputs used by builtin-header probes,
  so compiler discovery and compilation generate a system module map for the same SDK headers.
  With the default wrapper on base `3bc419b`, all 20 affected test targets pass with cached
  test results disabled; `fmt-check` and strict Clippy pass over their 30-target graph.

- A23. **Complete the migrated example graph (2026-10-18).** The current example cleanup restores
  the supported account, replacement, publication-record and query/routing programs to the
  Bazel graph. Executable shells for absent group/auth implementations are removed; their
  product requirements remain. The full repository commands below remain the completion checks.
  Report any outstanding
  infrastructure failure explicitly rather than calling the work verified.
- A1. Bazel owns repository builds, runs and checks (A29). The gates are three `tools/bazelw` commands in
  `docs/testing.md`: `test //crates/... //examples/... //fixtures/...` (unit, integration,
  end-to-end and doctests, `--nocache_test_results --repository_disable_download`),
  `build --config=fmt-check` and `build --config=clippy` over those patterns and `//benchmarks/...`.
  Cargo runs no gate. Agents choose and run them; the user did
  not name them (searched fava2 and predecessor messages for
  `nextest|clippy|doctest|cargo fmt|rustfmt|-D warnings`: no request from the user). The user's
  Bazel goal (2026-08-17 08:58) made Bazel the authoritative test system, and a second runner over the
  same suite doubled the CPU load he complained about (2026-09-02 07:06).
- A2. There is no CI. Nothing runs the gates on a push or merge (the repository has no CI
  configuration and no remote). This follows the user's 2026-08-15 demand that no CI run until the user
  says so. Agents run the gates before landing; that is agent practice, not the user's requirement: the user
  called a red master acceptable for a while (2026-08-13 22:08), red expected while work is in
  progress (2026-08-24 11:18), and a broken build between steps no reason for extra work
  (2026-09-14 20:14), and the user does not care about gates (2026-08-15 17:07). During the
  current architecture refactor, agents do not spend work to make compilation or tests pass
  between logical deletion-first steps (2026-10-10).
- A3. Gates run offline against owned local fixtures only; the user never asked for this (searched
  for `no network|without network|offline`: every hit is about the app being offline). Network is used only to prepare: fetching
  locked dependencies and building fixture binaries.
  The two opt-in tests that talked to an external relay
  (`crates/fava/tests/autonomous_relay.rs`) were deleted in commit `cacb8b0`. The user rejected opt-in
  live tests (2026-08-26 14:46–14:48).
- A4. The test runner owns deadlines and output (answering 2026-09-09 14:57): Bazel gives each test
  target its own timeout and keeps its own `test.log`; `--test_output=errors` prints a failure at
  once. Nothing retries a test. A timing-sensitive test that asserts a 10 ms latency shares the
  `//crates/fava-relay:tests` target, which is tagged `exclusive` so nothing runs beside it. There is
  no nextest and no leak-timeout check: nextest's stdout-leak failures under load came from a spawn
  race in the runner on macOS, not from a test.
- A5. Relay fixtures are real relays built before tests, never downloaded or built by a test:
  `fava-local-relay` (`fixtures/local-relay`, Bazel `//:local-relay`), built directly over
  `fava-relay-server` and `fava-event-store-sqlite` / `fava-event-store-memory` (replacing the
  retired external patched relay fixture per the 2026-12-03 relay-building dogfooding ruling;
  [fava-relay-server](relay-server.md) A10), Verse `groups_relay` for NIP-29, and the scripted
  fault-injection/auth wire fixtures in `fixtures/e2e-support/live/`. Every fixture binds
  `127.0.0.1:0` and uses `FAVA_E2E_READY_FIFO` to report readiness (`BOUND:<ip>:<port>` /
  `ERROR:<message>`). The user named Croissant in the predecessor repository, which fava2 does not
  use because no verified Croissant binary is in the checkout.
- A6. Relay-fixture processes are owned by one launcher, `fixtures/e2e-support/live/run-supervised.py`, which kills every
  process group it started and records what it launched. Group survival is judged by live members:
  macOS answers `killpg(group, 0)` with `EPERM` for a group holding only zombies, so the launcher
  reads that as dead unless the process table shows a non-zombie member. These Python fixture scripts are part of
  the test suite, unlike the agent-side Python wrappers the user rejected on 2026-09-09.
- A7. Tests sign through `Signer::signature` or `Signer::sign` with `fava-signer-local`, using `TestAccount` from `fava-test-support`; example apps generate their own keys with `LocalSigner::generate`. No test holds a key pair of its own ([fava-primitives](primitives.md) A14).
- A8. Benchmarks run by hand in optimized builds from an idle checkout, outside the gates.
- A9. **Historical multiplexing thresholds.** Agents set `fan_out` p99 at most 10 ms for shared filters
  at k = 10,000 and 136 ms unshared, and single-event `observer_latency` p99 at most 10 ms.
- A10. **Historical benchmarks.** Store, ingest and subscription synchronization were secondary
  measures. The store benchmark ran at 10k, 100k and 1M events, the realistic size the user asked for
  (2026-07-13).
- A11. A measurement record lives in the owning supported spec. It gives its commands, corpus size,
  machine core count, every threshold result and any cell that could not be measured. Git holds
  replaced records.
- A12. The event store's behavior is checked by one conformance suite
  (`crates/fava-event-store/tests/conformance.rs`) written against the `EventStore` trait. SQLite is
  the only implementation since the user deleted the other stores (2026-09-14), so no
  second store checks that the contract is independent of it.
- A13. Optimized algorithms are checked against a plain oracle: the event matcher against a linear
  scan, and the subscription index against an independent recomputation.
- A14. Symbol Gate is installed (`.symbol-gate/policy.toml`) to list public symbols and sign them.
  No gate runs it, and unsigned symbols never hold up a merge (2026-08-26, 2026-08-31, 2026-09-02).
  Its policy roots are kept in sync with the current workspace crates (`Cargo.toml` members),
  and the external tool is at `../symbol-gate`. Whether extraction and signing work now, or any
  names have been signed, is unverified; the audit checked configuration and tool presence, not
  execution.
- A15. Rustdoc examples and README samples are compiled by one gate. Every crate root carries
  `#![doc = include_str!("../README.md")]`, and every crate has a Bazel `doc` target
  (`rust_doc_test`), so each README sample is a doctest. Setup lines are rustdoc-hidden (`# `), which
  keeps the rendered sample on the functional code, as the user asked. A sample that needs a live relay
  or never ends is `no_run`: it compiles, and does not run. No sample is `ignore`.
- A24. **Per-symbol Rustdoc with real doctests (2026-10-18).** Every public module, struct, enum
  (including each of its variants), trait, fn, method, type alias, const and struct field carries
  its own `///`/`//!` Rustdoc, not just the crate-level doc a README supplies: a first paragraph
  that says what the thing is without restating its own name, stands on its own as Symbol Gate's
  rendered short description (a reader who stops after it is not left confused or pointed forward
  to a second paragraph for the sentence to make sense), and a `# Examples` doctest adapted from a
  real call site in the repository wherever one exists. No invented example stands in for a
  missing one; a symbol with no real call site in the repo is named as missing rather than given a
  fabricated example. Not every symbol needs its own runnable example: a data-holder or getter
  that cannot be meaningfully constructed on its own (for example one only reachable through
  another symbol's entry-point setup) may instead describe its fields or return value in prose, or
  point the reader at the entry point's example, rather than re-deriving that setup. This scope is
  stated directly rather than derived from `.symbol-gate/policy.toml`'s `[symbol_kinds].included`
  minus `[reviewable].excluded_kinds`: that filter decides what Symbol Gate's UI treats as
  reviewable, a different job, and taken literally it is wrong in both directions — it would pull
  in kinds that cannot carry an item-level doc comment the way this applies (`type_parameter`,
  `lifetime_parameter`, `package`, `repository`; e.g. `fava-live`'s `Value<T>` and `Live<T>`, whose
  generic parameter `T` has no doc comment of its own), while excluding `enum_variant`, which needs
  documentation exactly as much as the enum itself (e.g. `fava_relay::ReqState`'s `Pending`,
  `Active` and `Closed(String)` variants). `fava-subscriptions` and `fava-observations` are the
  pilot pair (Documentation checks, below).
- A25. Scope for this pass is twelve core crates: `fava-subscriptions`, `fava-observations`,
  `fava`, `fava-events`, `fava-publications`, `fava-event-store`, `fava-relay`, `fava-live`,
  `fava-signer`, `fava-routing`, `fava-scope` and `fava-event-model`. Rollout order:
  `fava-subscriptions` and `fava-observations` first (the representative pilot pair, chosen for
  their real assembly/runtime needs), then `fava` (the facade), then the remaining nine in
  whatever order an agent chooses. Progressing past the pilot pair is this rollout's own agent
  decision; it is not gated on user feedback between steps. [Misc](misc.md) A9/A10's
  no-bulk-rollout-ahead-of-feedback discipline governs the separate crate-README effort it was
  written for and does not transfer to this per-symbol Rustdoc effort. `.symbol-gate/policy.toml`'s
  `roots` list nine further crates beyond these twelve (`fava-event-store-sqlite`,
  `fava-event-store-memory`, `fava-follows`, `fava-publications-store-json`,
  `fava-router-app`, `fava-router-fallback`, `fava-router-outbox`, `fava-signer-local`,
  `fava-transport-websocket`); those, and any crate outside this list, are out of scope for this
  pass.
- A26. **`fava`'s README sample never executed its own body (found 2026-10-18, fixed 2026-10-18).**
  `crates/fava/README.md` lines 23–46 wrapped its whole sample in
  `# async fn example(transport: ...) -> Result<...> { ... # Ok(()) # }` with no explicit `fn
  main`, so rustdoc wrapped that in an implicit `fn main() { <block> }`: `example` became an unused
  inner function the implicit `main` never called. The doctest compiled and "ran" — there was
  nothing in the implicit `main` to run — but none of its `fava.apply(...)`,
  `fava.default().subscribe(...)` lines or its asserts ever executed, so A15's "compiled by one
  gate" did not establish that this sample's own usage was correct, only that it type-checked. This
  predated the `fava-subscriptions`/`fava-observations` pilot pair, and neither pilot commit
  touched it. Fixed as part of the per-symbol pass over `fava`, `fava-routing` and `fava-scope`:
  the sample now has an explicit `#[tokio::main] async fn main() -> Result<...>` that the doctest
  actually calls, runs against a minimal offline `Transport` stand-in in place of the former
  `transport` parameter, and uses a per-run temp directory for its publication store. Verified by
  temporarily corrupting one of its assertions and confirming the doctest fails, then restoring it.
  The standard the pilot pair holds itself to, which this fix now also meets:
  every `# Examples` block either has an explicit `fn main` (or none at all, for a plain
  expression-style doctest) so there is no implicit-`main` wrapper to hide an uncalled helper
  inside, and actually executes the usage it demonstrates behind an assertion, not just a type
  check.
- A16. No test asserts that an older or malformed stored layout is refused, and no fixture holds
  one: "a test to explicit ensure we are not able to read an old journal row is still a way of
  backwards compatibility" (2026-07-28 22:53) and tests of a schema "that will never be seen" are
  "completely pointless code" (2026-08-30 17:54). The `FileUnpublishedQueue` tests in
  `crates/fava-publications/tests/file_store.rs` are round-trip tests, plus a missing file reading
  as empty and a corrupt file failing.
- A17. `tools/bazelw` gives each checkout its own Bazel output root under its own `tmp/` and leaves
  the disk cache to `.bazelrc`, the shared `~/.cache/bazel-fava2-diskcache`, so worktrees share build
  results (the user's demand, 2026-08-17 08:58, 2026-08-25 19:45). The output root stays per checkout
  because an output base is per workspace, which is what keeps one worktree's outputs from another's.
  The repository contents cache stays off in `tools/bazelw`: Bazel refuses one inside the checkout,
  and the output root is inside it. Not built: the two-worktree proof the user described (two
  worktrees whose binaries print different values, built concurrently, then one wiped and rebuilt).
- A18. Per-crate BDD executes the scenarios with `cucumber` (cucumber-rs), 0.23.0. Each crate with
  scenarios has `tests/features/*.feature`, `tests/bdd.rs` (a `harness = false` test that runs the
  features directory) and a Bazel `bdd` target (`use_libtest_harness = False`, the `.feature` files as
  `data`). Shared deterministic accounts and events live in `crates/fava-test-support`, which depends on
  `fava-signer`, `fava-signer-local`, and `fava-primitives`; the crates it builds on
  (`fava-signer`, `fava-primitives`, `fava-signer-local`, `fava-live`) test with fakes instead. `fava-event-store/tests/features/read_visibility.feature`
  binds accepted-event visibility while the physical writer is blocked.
  `fava-events/tests/features/deletion_authorship.feature` binds the two selected product scenarios:
  deletion before its targets and deletion after their emission, including logical storage of the
  deletion event. `fava-relay/tests/features/request_grouping.feature` binds the three approved
  relay-sharing scenarios through real request handles and recorded transport messages: pending
  Alice/Bob author union, a shared wire subscription surviving until its final handle releases,
  and separate distinct-author filters containing `limit:10`. These assertions belong to
  `fava-relay`; they do not assert higher-level observation delivery. Recipe:
  [testing](../testing.md#bdd). `futures-util` is pinned at `=0.3.32` because `cucumber` 0.23 needs
  `futures` `^0.3.32`.
- A19. No script restates the Cargo workspace members. A crate without a `BUILD.bazel` contributes no
  target to the `//crates/...` pattern, so its tests do not run; nothing else checks parity between
  Cargo and Bazel.
- A20. The test gate selects `//crates/...`, `//examples/...` and `//fixtures/...`, covering every
  declared test target in those directories, including each crate's `doc`.
- A21. fava2 has no gate against `_compat`, `_legacy` or deprecated code. Open: whether the user's
  2026-07-28 support for such a gate survives the user's 2026-08-15 demands to delete CI checks;
  recommendation: no gate, following the 2026-08-15 demands.
- A22. Measured 2026-09-26 on a 14-core Apple machine at load average about 6 (other agents ran
  alongside), corpus `signed-1m.jsonl`, against commit `354de27` and `master` at `17a0a43`. The
  `fan_out` p99 limits (A9) are marginal here: `master` gave unshared k = 10,000 p99 138.0 ms, 143.4
  ms, then a pass, against 136 ms; `354de27` failed the shared 10 ms limit at 11.9 ms. Neither is
  a regression; the limits are agent-set and this machine does not meet them every run. The SQLite
  store's single-save growth (limit 3x, p50 about 21 to 32 microseconds) read 7.21x in one loaded run
  and 1.51x in a later one on `master`; its p50 is small enough for load to swing it. Proposal, for
  the user to decide: keep the limits and read a failure as a rerun request when the machine is not
  idle, or set the `fan_out` p99 limits from repeated idle runs.

## Design

fava2 is verified locally, by agents, with the repository's own tools. There is no CI (A2).
`docs/testing.md` is the runbook.

### Build

`tools/bazelw` builds and runs the workspace. `Cargo.toml`/`Cargo.lock` carry package and dependency
metadata; Bazel (9.2.0 through Bazelisk, `rules_rust` with Crate Universe) builds the crates and
the fixture binaries; its tests are the targets under `//crates/...`, `//examples/...` and `//fixtures/...` (A20).
The Rust toolchain is the latest stable, 1.99.1 (`rust-toolchain.toml`, repeated in
`MODULE.bazel`); the local relay fixture (`fava-local-relay`) builds as an ordinary workspace
member with the same toolchain. Cargo dependencies are semver ranges at their latest releases, not
`=` pins. Crate Universe uses Cargo internally for
dependency resolution. `tools/bazelw` keeps temporary files under the checkout's `tmp/`, gives each
checkout its own Bazel output root there and shares the disk cache from `.bazelrc` (A17).
Repository program runs and optimized diagnostics use the same targets, with `-c opt` for
optimized builds. Paths passed to programs are absolute because Bazel runs them from their runfiles
directory; shell redirections are resolved by the invoking shell. Consumer Cargo instructions
describe using the libraries, not another repository development workflow.
`fava-cli` itself is built and invoked through Bazel; its Swift packaging command compiles the
consumer's supplied Cargo package with Cargo ([Swift bindings](swift-bindings.md) A14).

Dev builds optimize only `secp256k1` and `secp256k1-sys` (agent decision, user: "do it"), because
`fava-events` verifies every relay arrival and unoptimized secp256k1 made `Event::verify()` about
25x slower than release. Cargo: `[profile.dev.package.<name>] opt-level = 3` in `Cargo.toml`.
Bazel: crate annotations in `MODULE.bazel` set `-Copt-level=3` on both crates and
`OPT_LEVEL=3` for the `secp256k1-sys` build script, because Bazel's default (fastbuild) mode
passes `OPT_LEVEL=0` to cc-rs, which then compiles the C sources with `-O0`. The rest of the debug
build stays unoptimized. `Event::verify()` per event, 2026-11-06, this machine:

| Build | Before | After |
| --- | --- | --- |
| Cargo dev | 516 µs | 39.5 µs |
| Bazel default | 512 µs | 25.4 µs |
| Cargo release | 21.8 µs | n/a |

### Gates

Bazel runs tests without cached results under `//crates/...`, `//examples/...` and `//fixtures/...`.
`fmt-check` and Clippy with `-D warnings` also cover `//benchmarks/...` (A1). Bazel builds the fixture
binaries its tests need. They run offline with only local fixtures (A3). Bazel applies a timeout to
each test target and keeps its log (A4). These are completion checks over the current workspace
(A23).

### Relay fixtures

A crate's tests that need relays it controls, with no network, use `fava-transport-mock` (A30).
Tests that need a real relay start one on the machine. The ordinary relay is Bazel's
`//:local-relay` (`fava-local-relay` in `fixtures/local-relay`, composed over `fava-relay-server`
and `fava-event-store-sqlite` / `fava-event-store-memory`) (A5).
`fixtures/e2e-support/live/run-supervised.py` starts a named profile (`ordinary`,
`post-handshake-close`, `publication-progress`; NIP-42 is not supported yet, so it has no
profiles), passes each
relay's bound URL to the app by filling the `{name}` placeholders of its arguments, and tears every process down (A6). Its README is
the reference for each profile. Test keys are generated per run (A7). What each app proves is in
[E2E apps](e2e-apps.md).

### Benchmarks

Performance runs are release-only and outside the gates (A8). The current self-contained
`fava-observations` diagnostic is `burst::observation_burst`; its supported command is in
[testing](../testing.md), and its measured before/after conditions and results are in
[the burst report](../measurements/observation-burst.md) (A28). The standalone
[`fava-delivery-bench`](../../benchmarks/fava-delivery-bench/README.md) generates its own events and
measures their delivery to observers using SQLite or in-memory storage.

The current diagnostics leave the A9/A10 thresholds for end-to-end multiplexing,
`fava-events` matching and ingestion, `fava-subscriptions` synchronization, and event-store scale
unverified. Each run records its conditions (A11).

#### Historical event-ingest matching measurements (2026-09-24)

These pre-reconciliation results ran on a 14-core machine with `tmp/bench/signed-1m.jsonl`.
The corpus held 1,000,000 signed events from up to 100,000 authors sampled from a Zipf distribution,
with timestamps over 30 days and templates fetched from `relay.damus.io` and `relay.primal.net`.
The final combined run used:

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava --release --test multiplexing --locked --offline -- \
  --ignored --nocapture observer_latency
```

Its 100-trial batch-head row measured p50 1.912 ms, p99 16.575 ms and max 16.867 ms. The
fresh-process isolation run used 500 trials:

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  FAVA_BENCH_BATCH_HEAD_TRIALS=500 \
  tools/cargow test -p fava --release --test multiplexing --locked --offline -- \
  --ignored --nocapture observer_latency
```

It measured p50 1.881 ms, p99 12.302 ms and max 20.809 ms. A separate fresh 100-trial row
measured p50 1.595 ms, p99 8.757 ms and max 9.162 ms. The isolation result rules out a
combined-run-only explanation; no threshold was changed and no further investigation was recorded.

### Correctness checks beyond unit tests

The event store has one trait-level conformance suite (A12). The event matcher and the subscription
index are checked against plain oracles (A13). The E2E apps run their real scenarios through
Bazel's declared executable and fixture runfiles.

Per-crate executable BDD captures the user's expectations for the owning part of the system and
supplements unit tests and other checks. Scenario selection is case by case: exclude completely
invented behavior and include explicit requests made without prompting. Judge cases in between
by how clearly they establish the user's intended behavior; ask the user directly when the choice
is unclear.

The correction that deletion leaves 19 events rather than refilling to 20 is excluded from BDD by
the user's explicit choice.

### Documentation checks

Rustdoc examples and README samples are compiled and run by each crate's Bazel `doc` target (A15). Symbol Gate
lists and signs public symbols outside the gates; its policy roots are kept in sync with the
current workspace crates, but extraction and signing have not been verified (A14). No test asserts that an older stored layout is
refused (A16).

Beyond the README-level sample a crate root doc-includes, each public symbol gets its own
Rustdoc with a real doctest where the repository has a real call site to adapt one from (A24).
`fava-subscriptions` has this done for all nine of its public items (`Demand` and its three
fields, `FavaSubscriptions`, `FavaSubscriptions::new`, `FavaSubscriptions::subscribe`, `Subscription` and
`Subscription::demands`); one Transport-mock setup is built once, on `FavaSubscriptions::subscribe`
(the entry point that actually creates relay demand) — `Demand`, `FavaSubscriptions::new` and
`Subscription::demands` point to that example instead of each re-deriving their own copy of it
(see [fava-subscriptions](subscriptions.md) A34). The three resulting doctests run through
`//crates/fava-subscriptions:doc`. `fava-observations` applies that entry-point pattern to
`FilterInput`, `FavaObservations` and `Observation`: opening/resolved delivery/event-only
output, query, live refiltering and close. Its README examples and per-symbol examples run
through `//crates/fava-observations:doc`. A25 governs the broader rollout.

### Requested, not yet verified

- A list of fava2's public symbols the user can sign ("I just want to have a list of public symbols and be
  able to sign acceptance of them", 2026-09-06 13:20). Firm. The policy roots are kept in sync
  with the current workspace crates; extraction and signing are unverified (A14).

### Requested, not met by master

The user decided these; master does not do them.

- The two-worktree proof of the shared Bazel disk cache ("Prove this with an automated test",
  2026-08-17 08:58, said in the predecessor repository). The cache is shared (A17); the proof is not
  built. It is a hand-run script or a `manual` Bazel test, never a gate (2026-08-15).
