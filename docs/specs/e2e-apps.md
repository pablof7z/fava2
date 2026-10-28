# End-to-end apps

The runnable apps under `examples/` that use fava2 the way an app does: to prove a feature works
against real relays, to show where fava2's developer experience is poor, and to give a person or
an agent a real program to try fava2 with. How the build and test gates run them is in
[Verification](verification.md); the rules every area shares are in [Product](product.md). What
each app exercises is specified in its own area: [fava-accounts](accounts.md),
[fava-publications](publications.md), [fava-subscriptions](subscriptions.md),
[Authentication](authentication.md), [fava-routing](routing.md), [Protocols](protocols.md).

## Requested

The user's directions on e2e apps began in fava2's predecessors: NMP, whose single consumer app
was called the canary, and fava, whose REPL app over simple groups was `nip29-test` and whose
e2e apps were built by an agent profile called e2e-builder. fava2 replaced fava, so these
directions hold for fava2's apps; the canary and `nip29-test` themselves are not part of fava2.

### Before fava2

> wait, so you haven't actually used the Canary app? so what's the fucking point of it? this should
> be an app YOU use to validate things e2e! don't build it as an ios app if that makes it hard,
> can't you just make it make it as a normal swift app? or otherwise just make the canary app just
> rust so that at least we verify that part that once things actually kinda work we can add the
> swift part to also verify the ffi part?

2026-08-16 21:58, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. An agent had reported that the canary had never been launched. It applies here as:
an e2e app is a program the agent itself runs to validate things.

- The agent then said it does run the app; the user answered "ah then who the fuck cares; if you
  are actually running the app carry on -- who cares about the UI of the fucking canary app"
  (2026-08-16 21:59, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`). Compare the polished REPL the user asked for on 2026-08-28 21:48, below.

> via a subagent: add this to the canary: when it publishes it should be able to show: event id,
> relays where the routing has decided to send and the relays where it has published to with their
> status / ok message verbatim

2026-08-17 16:44, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Adjacent* ([fava-publications](publications.md)): what an app shows for each publish.

> let's think really hard about build a full on e2e test, exactly like the canary one, but in rust;
> the goal is to make that API surface consumer really sleek, and put a bunch of very corner case
> features into it so we can design nmp's surface based on this immediate product feedback -- don't
> build towards what NMP's surface is like today -- let's build towards what a really good interace
> would look like
>
> let's start by getting 3 opus subagents to brainstorm on what the shape and very detailed set of
> features the rust app should have in order to stress test all the actual product demands that NMP
> has.

2026-08-19 14:58, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. The app is a design input: the library's surface is shaped by what its consumer app
needs, not by what the library already offers.

> the fact that canary is 13k lines of code kinda of points at the problem, doesn't it? …

2026-08-19 15:05, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. An agent had proposed keeping both the Rust app and the existing canary; in the
same message the user agreed ("anyways, yes, we should keep both"). The size of
a consumer app is read as a measure of the library's developer experience.

> … let's try to continue that work to prove if the direction of fava is paying off or still
> problematic

2026-08-24 06:17, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`.

- An agent asked whether to port `nip29-test`'s display code to fava's reshaped diagnostics, only
  report the drift, or show the diff first; the user answered "Anything that needs adapting and
  fixing; do it" (2026-08-24 06:31, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`). A minute later, as the agent was about to port it:

> recall the WHOLE point of what we're doing here is to ensure that making a client using fava is a
> good developer experience; any blocker should be an immediate stop; not building machinery around
> fava problems

2026-08-24 06:32, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`.

> did you exercise stuff like using it to connect to a relay, create a group, publish events, read
> events, etc?

2026-08-24 07:47, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. Asked after the agent explained the REPL's commands.

> jesus christ, of course! that's the whole point of this thing!

2026-08-24 08:26, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. The agent had admitted it ran only automated tests, never the REPL against a
responsive relay, and asked whether to run it live now.

- Asked for a relay, the user answered "start a croissant relay
  (/Users/pablofernandez/Work/croissant) and use it for this" (2026-08-24 08:27, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`).

> include in your work advancing work on the canary, which should be a full e2e real app, with no
> hacks, that is actually run for real to perform all kinds of tasks with no hacks, part of the
> goals of the canary app is to identify poor DX, api surfaces that need better APIs, less
> boilerplate, better DSLs, etc …

2026-08-24 22:27, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> if something sucks on fava stop -- nip29-test is just a DX tester of fava -- you shouldn't try to
> benf nip29-test to work around fava suckiness -- we want to fix fava

2026-08-26 14:17, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`. One minute after "update ~/src/nip29-test to use the new stuff from fava"
(2026-08-26 14:16, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`).

> teh actual test that makes this thing actually worth something is.... "opt-in".... wow. nice.
>
> "thanks"

2026-08-26 14:46, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`. An agent had said the live test needs a relay URL, an existing group id and an
`nsec`, and remains opt-in.

> 1. there's a relay you can run at any fucking time in /Users/pablofernandez/Work/croissant
> 2. nsec... just generate one... using fava... or using `nak` to also prove using an existing nsec
> also works
> 3. existing group id.... --> how about you fucking use test29/fava to make a fucking group?
>
> we are FUCKING TESTING THINGS!

2026-08-26 14:47, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`.

> write these fucking instructions in nip29-test.... that's the whole point of this shit!

2026-08-26 14:48, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`. The agent had said it would run the complete live proof: start Croissant, generate
or import identities, create a group, then publish and read in it.

> the e2e simple groups apps shouldn't be there imo -- I think it should be in
> examples/simple-groups -- with a proper README.md that someone building an app using nip29 would
> be interested in reading as a way to undestand high level how an app built with fava would work
> using nip29

2026-08-27 11:55, Codex session `01a0430f-4fa1-70e2-a6e6-5a2e69c62ee6`. Changed on 2026-09-03 06:33, below, where the user placed apps in `examples/e2e`.

> fix the whole thing  and if there's new stuff the crate does extend the functionality in the
> test-nip29

2026-08-27 12:05, Codex session `01a042e6-f7e8-7b51-a63c-b95bc82ec1cb`. A goal objective, after the user asked "did you update the example app to match? and
~/src/test-nip29" (2026-08-27 12:05, Codex session `01a042e6-f7e8-7b51-a63c-b95bc82ec1cb`) and the agent said `nip29-test` still used a removed
constructor. The user gave the same instruction for other changes: "also update ~/src/testnip29
if its affected" (2026-08-27 12:10, Codex session `01a0430e-a61c-7293-b617-04218a21b214`, a goal objective) and "example e2e updates and tested"
(2026-08-29 23:33, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`). Each was given for one change.

> … what I want it is to create example e2e apps that do real things -- right now we only have one in
> ./examples -- but it's a bad example, because it doesn't do what I want it to do
>
> I want these apps to usable by real users, probing all or almost all the public functions and
> methods and functionalities of the crate(s) they probe. but the app should be actually usable,
> barebones, sure, but usable. …

2026-08-27 18:55, Codex session `01a04491-ff7b-7052-b0cd-cefe0cfa125b`. Asking for the agent profile that would build the apps.

> even more high level: the e2e app is meant to be possible to be used by a user to do something
> meaninful -- all e2e apps you build need to exercise the full scope of the public api the crate
> provides in a meanigful way and in a way a user can EXPERIENCE and actually play with the app. The
> current e2e literally has no user input.
>
> there's another app, I haven't even tested it, but I asked for it to be a repl. ~/src/test-nip29
> iirc --
>
> the idea is that e2e apps is a repl that allows the user to do real things with it
>
> for example I might launch the app and run `/login new alice` and it creates a new key for alice
> and then maybe `/login nsec1...` (a real nsec) and I get logged in with that nsec and then maybe I
> can do `/login switch [0|1]` or something like that to switch across logged in acounts.
>
> and for the simple groups example maybe something like `/group create --relay relay1.com
> --some-more-arugments....` and if no --- arguments are provided the tools ask for whatever it
> needs proactively with a proper and good repl crate (not hand rolled garbage, we want good UX)
>
> the e2e apps can be run in a mode which can play a bunch of scenarios one by one, basically
> literally just running commands on the repl, and have some way of checking that things worked as
> expected. That could take any way you want like maybe a script runs a relay locally, it thens runs
> a set of commands like /login new and then /relay add localhost and some other stuff for example
> and maybe for example if a script needs to something like "check if we can reply to some event
> properly" (which wouldn't apply on the simple groups case, but I'm just painiting a picture) it
> could do something like
>
> => $variable would put the output of the command of the repl in that variable
>
> > login new alice => $alice // $alice is now alice's pubkey
> > login new bob => $bob
> > relay add localhost // adds an app-relay
> > login switch alice // active account is now alice
> > event --kind=1 --content="hello world" => $alicePostEventId // publishes
> > login switch bob // active account is bob
> > bech32 npub $alice => $aliceNpub // converts alice's pubkey to her npub
> > reply --to=$alicePostEventId --content "hey nostr:$aliceNpub" => bobsReplyId
> > dump // dumps all variables that were captured into output, that way the script that ran all this can perform checks on the relay it launched for whatever it needs -- did the reply from bob have the right tagging? did alice's post went through? whatever. or:
>
> > group create horse --relay localhost
> > group invite horse $alice => $alicesInvite // bob invites alice
> > dump // checks if the invite to alice was published and looks good
>
> all these commands are completly made up, what I'm trying to illustrate is that these e2e apps
> could be a bunch of things at once if we do this right:
>
> 1. a way to try out some fava feature completely as a user and see how a certain functionality can
> be used for real
> 2. an e2e test that can give us assurances that what we built actually works
> 3. a way for agents to debug in real life what's going on with something, they don't need to mock
> anything, they can use the literal same program that humans use to get to know parts of fava to
> see if shit actually works.

2026-08-27 20:24, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The command names and syntax are illustrations: "all these commands are completly
made up".

> another thing that is super important:
>
> the whole point of e2e apps is to prove and guarantee that things work and that fava and its
> creates and features are really really fucking good, a bad DX is as bad as a failed crate that
> doesn't do what it's meant to do.
>
> so when building e2e apps we must not only check that things work as we expect, but also that the
> e2e app doesn't need to do any unnecessary ceremony, bend over backwards to accommodate some
> unconfortable design, or that we ask the app to do things that fava should provide its users.
>
> This is absolutely fundamental.
>
> The README we create for the e2e app should serve as a way of showcasing or explaining, to an
> external consumer how the e2e does things, for example, maybe at some point we have a article
> feed, so the readme of the e2e app could showcase how we it uses fava to create a complex feed in
> a very simple DSL and make it very appealing and approachable.

2026-08-27 20:50, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> cant the harness simply be, when the e2e repl runs it allows receiving a list of commands and it
> just runs through them? no pty attached so if one of the commands would require an input it would
> just fail and hence the script is known to be broken?

2026-08-27 20:57, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. An agent had rejected a harness that ran the inputless app and searched its printed
text, and required one that drives literal REPL commands.

> since we're going to end up with likely dozens of these e2e apps, all looking kinda the same -- I
> would advice that we build this first repl with some clear path towards making the harness part
> something we can reuse throughout, maybe as an examples/crates/\<crate-names> such that we can
> focus each e2e example app in its core functionality and leave the repl, replay, UX, UI, and
> common commands most apps will need in a reusable fashion instead of having to rebuild `login`,
> `relay` and any other command over and over?
>
> I don't know, just an idea, take it in whatever direction you think would make sense

2026-08-27 21:08, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. An idea, as the message says.

> should login commands be added to an examples/crates/auth crate and all e2e repls use it? same for
> relays and other common primitives most e2e repl's will need?
>
> have you already started building the common infrastruture for all e2e repls will use or you are
> not taking that direction?

2026-08-28 13:00, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> `group post \<content> [--kind \<kind>] => kind can't be optional -- otherwise we're giving
> preference to some content kind on nip29 groups when no content kind should be treated special

2026-08-28 13:01, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. About the simple-groups REPL's planned command list.

> or wait, or are you saying that [--arg] are not optional but that if the user/agent doesnt provide
> them they will be requested inline?
>
> ah, yeah, i that's the case then thats the right way, sorry

2026-08-28 13:02, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The agent had replaced `group post` with `group event publish --kind <kind>
[--content <content>]`: `--kind` always required, prompted for interactively when omitted, a
failure in replay. The user accepted that design in place of their previous message.

- The agent confirmed: omitted interactively, prompt inline; omitted in replay, fail at once; and
  the docs show `--kind <kind>`, not `[--kind <kind>]`. The user answered "ah ok, cool -- glad we
  got that right then" (2026-08-28 13:02, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`).

> … ok? why has implementation not started? I agree with your approach, but why don't you start?

2026-08-28 13:54, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The agent had described shared REPL infrastructure (REPL, login, relays, replay,
capture, rendering, prompting, history, secrets) that each app composes, adding only its domain
commands, scenarios, assertions and README, and had said it would start as its own slice instead
of waiting for the simple-groups app. The user quoted that line and answered as above.

> Ok. This is good. Except the obviously retarded “no secret thing” just make up some stupid nsec
> and use it! Who the fuck cares!

2026-08-28 21:47, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. An agent had listed the functions validated through the REPL; one gap was that a
successful account import could not be automated "because secrets may only enter through a real
no-echo terminal prompt" (the agent's words).

> Does the repl have a nice ui with colors and shit like that? We want it to have a nice experience
> and be a polished repl. Show me screenshots of how a user would interact/see it

2026-08-28 21:48, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

- The agent answered that the REPL was plain (no colours, completion, editing, contextual prompt
  or layout) and sent concept screenshots; the user answered "Those would look pretty sick. Yeah
  let’s do it." (2026-08-28 21:52, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`).

> This is TESTING surface! Even if any of that garbage reasoning made sense, which they absolutely
> fucking don’t, ALL of these data will be testing including the fucking private keys!!!
>
> This must COMPLETELY BE REMOVED, and AGENTS.md MUST BE CAREFULLY INSTRUCTED TO NEVER ADD ANY
> BULLSHIT SECUIRTY GUARDRAILS AND FUCKING RETARDED SHIT LIKE THIS!!!

2026-08-29 06:05, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. An agent had added a guard that classified hex secrets in the REPL's input; the user
had asked "Why kind of security guard is this???!" (2026-08-29 06:02, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`). The agent's answer had
called "actual private keys must never enter history, output, captures, or artifacts" a valid
requirement and only the hex heuristic wrong; "Even if any of that garbage reasoning made sense"
answers that. *Adjacent* ([Misc](misc.md)): the instruction for the repository's agent rules.

- An agent said the simple-groups app was waiting on the review and merge of its
  security-guardrail deletion; the user answered "What security guardrails? Didn’t you delete that
  YAGNI shit?" (2026-08-30 07:06, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`).

- An agent proposed a NIP-02 contact-list REPL as the next app; the user answered "Let’s do one
  for everything account related" (2026-08-30 07:37, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`), and in the same minute:

> Remember to keep an eye out for poor DX; that’s the main goal of these e2e things

2026-08-30 07:37, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> That’s way too big of a surface for a single e2e app.
>
> It should just be account and stuff immediately related to it like publishing publishes with the
> right account, queries get automatically recompiled when the account switches if it’s using a
> $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The agent had presented an account REPL plan covering accounts and signers, profiles,
contacts and followers, relay preferences, NIP-05, NIP-11, bookmarks, routing, receipts,
diagnostics and replay. This changes "one for everything account related" (07:37).

- The agent proposed rewriting the plan to keep account lifecycle, writes using the selected
  account, `$currentPubkey` queries rebinding on account switch, isolation of the old account's
  results, and receipts, routes, diagnostics, replay and live relay evidence around switching; and
  to remove profile, contacts, relay lists, NIP-05/NIP-11, bookmarks and HTTP-provider work
  entirely. The user answered "Yes" (2026-08-30 11:52, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`). Shown the revised plan, the user answered "Go
  ahead. Apply." (2026-08-30 13:04, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`).

> I think we should probably delete the apps/canary and just use many e2e apps to replace it

2026-08-30 20:10, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> … My idea is to start breaking the apps/canary in logical e2e apps that make sense. You can just
> start with the ones that are obvious and migrate the scenarios and why not.

2026-08-31 02:58, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> Canary app should NOT talk directly! Thats insane! It’s a consumer app! It should ONLY touch the
> boundaries that app developers would normally use. Don’t work on that though; just delete whatever
> code it does that. Actually completely delete the whole apps/canary directory (in a sonnet agent,
> commit to main right away; I no longer want it, and delete any reference to it anywhere in the
> repo) …

2026-08-31 14:37, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had asked the user to confirm that the canary keeps talking to the relay
socket directly. The rest of the message, on who picks subscription ids, is in
[fava-relay and fava-relay-pools](relays.md).

> … e2e_rules_add({ title: "Never bend the E2E app to accommodate bad Fava DX", summary: "The whole
> point of E2E apps is to prove Fava can do things in a satisfying DX and that things just work. If
> the E2E app is doing unconfortable shit, then we should fix Fava, not fix the E2D app", priority:
> "MUST", content: "....", questions: [ "Is there a better way that Fava could provide so that apps
> would...?", "Does this feature artificially reduce what should be possible by the feature being
> demonstrated? e.g. e2e fava-accounts prohibiting having more than 5 logged-in accounts.", "Is
> there unnecessary boilerplate? e.g. e2e must remember which account is currently logged-in just to
> pass it in every fava.use_account(current-user) call" ] …

2026-09-01 11:36, Pi session `01a05c2e-ccd7-7a8f-bc6e-abde8c661f3a`. The message asked for a tool, local to the e2e-builder agent, that keeps e2e rules as
markdown files under `./examples/docs/rules/`; this is the first rule it gave. The tool was fava's
agent tooling.

> so you're saying "two consumers"... one is the examples thing you just added, the other are
> fucking tests?
>
> and because of that this shitty stupid thing can't be deleted? are you serious?

2026-09-02 20:59, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. An agent had said a stopgap counter behind the relay-auth app's `auth wait` command
could not be deleted as-is, and named its consumers. *Adjacent* ([Product](product.md)): an app
or a test using an API is no reason to keep a wrong one.

> delete issue/0061-simple-groups-canary-migration - e2e apps will be built from scratch, canary
> should be totally ignored

2026-09-02 22:04, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. This changes the 2026-08-31 02:58 direction to migrate the canary's scenarios.

> … I want you to use a Sonnet agent. to grab all the different explanations that I provided called
> samples and fucking bullshit like that. Um, and I wanted to focus on very roughly the API shapes
> that I informed that I wanted to be able to use as a consumer. And I want you to dump those into
> different, um, example apps. The example apps are obviously not going to build against anything.
> It's just... each readme will show. For example, there will be an e to e. So examples slash e to
> e. Um, for, let's say, publishing, which will show, okay, this is how an application publishes. I
> want you to, um, bring in the, like, uh, the rebel harness, r e p l harness, from FADA into the
> new repo. The idea is that I'm gonna start with a rewrite of all this fucking bullshit from a
> complete MVP standpoint, only focusing on what I wanna be able to do as a consumer of the fucking
> API.

2026-09-03 06:33, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. Dictated, on starting fava2 ("the new repo"; "FADA" is the transcription of fava).
It places apps in `examples/e2e/<vertical>`, changing the 2026-08-27 11:55 suggestion of
`examples/simple-groups`. The READMEs-only apps were a starting point: on 2026-09-08 the user
required them to be made real (below).

### fava2

> … even writing shape proposal of e2e apps that showcase proposed API shapes and using deep reasoning
> agents to retrieve feedback on the DX that is resulting …

2026-09-03 21:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`.

> wdym "remain API targets, not runnable apps"? you can't make runnable apps? why?

2026-09-05 19:23, Pi session `01a07304-7be8-7289-b02b-f76cb19afa48`. An agent had said one runnable app existed and that publishing, relay transport,
NIP-42, groups, reactive feeds and publication progress "remain API targets, not runnable apps".

> … engage e2e-builder whenever its possible to start creating e2e demoing apps to build and test
> things with real data (track e2e building apps as well)

2026-09-07 21:10, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> "rather than from a temporary relay running on your machine"...
>
> then it's an insanely stupid name! it's just a fucking relay!!! why call it "public" this is so
> stupid!!!!
>
> there should be no "public" bullshit on it... things need to be PROPERLY named... making up stupid
> names is INSANELY bad. YOU MUST NEVER DO THAT AGAIN. NAME THINGS PROPERLY AND TAKE PROPER CARE OF
> HOW TO NAME THEM!

2026-09-08 12:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An agent had explained the relay-query-routing-explorer's `--public-read` option,
which reads from a relay on the internet "rather than from a temporary relay running on your
machine". *Adjacent* ([Product](product.md)): naming.

- The agent proposed `--read-from <relay-url>`; the user answered "--relay... just --relay...."
  and "and fix it!" (2026-09-08 12:49, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`).

> no, the sketches need to be FIXED and made real!

2026-09-08 15:07, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The agent had reported six non-runnable sketches in `examples/e2e` and an explorer
whose relay scenarios no automated test ran; the user asked "and you think that's an acceptable
state?" (2026-09-08 15:01, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`), and the agent proposed moving the sketches out of `examples/e2e`.
This changes the 2026-09-03 06:33 direction that the example apps "are obviously not going to
build against anything".

> does it have something like a "scenario" wqhere an agent can do stuff like build a scenario like
>
> ```
> /key generate => $bobsKey
> /bech32 encode nsec $bobsKey => $bobsNsec
> /session login $bobsNsec
> /session current-user => $bobsPubkey
> ```
>
> and stuff like that (not these particular commands, these are just examples, I'm just pointing at
> this "run this command, capture something from it, can be used for assertions, etc, etc")

2026-09-09 11:56, Codex session `01a085f8-ddf8-7ae0-b4a3-3de67070ab56`.

> wouldn't `=> [variable]` be better than the 'capture' thing? or maybe even
>
> ```
> bobPubkey = /command
> ```
> ?

2026-09-09 12:32, Codex session `01a085f8-ddf8-7ae0-b4a3-3de67070ab56`. The agent had said the scenario system with shared assertions and one syntax did not
exist yet.

> … As well as similar 2h loop critiquing the DX from an e2e app building experience (ie read the e2e
> agent notes and directives I mentioned in codex/pi/claude conversations in fava and fava2 about
> the idea of using REAL e2e apps with a REPL interface that allows for automation so agents and
> users can test real e2e across different verticals. The agent that executes this loop should
> either build a new repl following the advice/directions in the pi/codex/claude sessions I’ve had
> in fava and fava2 projects, or review existing e2e apps to review if fava2 is imposing a subpar
> API or forcing apps to care about things that a library should typically own. …

2026-09-12 09:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to
> include it in the right e2e app, not to delete it …

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. An agent had proposed dropping `count()` because no app used it. *Adjacent*
([Product](product.md), [fava](fava.md)): no caller is no reason to delete a public API.

Superseded on 2026-10-22, when the user said “complete delete the event counting `count` code from everywhere, like fava, fava-events, etc etc shouldn't support .count({ some filter ... }) -- I don't want to have support for that yet, so delete from docs, specs, readme, structs, code, etc etc etc”. `count` is no longer required.

- An agent recommended, among other cleanups, rewording the `e2e-account-repl` plan to use
  `FavaHandle` in place of a retired type; the user answered "ok" (2026-09-24 17:44, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`).

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way,
> not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent had asked whether to start building part 1 of `e2e-account-repl`. The
"second door" is in [fava](fava.md).

> "legacy"? what the fuck is legacy; never any backwards compatib ility!
>
> and why didnt you fucking finish it you moron?

2026-10-18, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`; exact UTC times unavailable.
These were separate consecutive corrections after an agent reported the event-flow work complete
with broken example targets still present. They restate completion and no compatibility; the
bounded example migration/removal choice is an agent decision (A36), not a user-selected API.

### Requested, not met by master

The user decided these; master does not do them.

- A public API no app uses is included "in the right e2e app, not to delete it" (2026-09-12).
  Firm. The runnable apps cover part of the current public surface
  ([Public API coverage](#public-api-coverage)).

> "relay facts" is another stupid fucking bullshit term

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The wording correction and illustrative event shape are recorded in
[Product](product.md#event-terminology).

### Event-builder REPL

> I want to make an e2e repl for it as well -- let's design the examples/e2e/event-builder README -- $prime-context $write-readme

2026-10-27, Codex session `01a1780b-0cf6-7f11-89b2-565b3818b4dd`; exact UTC message time
unavailable. This authorizes designing the event-builder REPL's README. Its proposed command
language and state model below are agent choices, not additional quoted requirements.

> the way I imagine it would be something like:
>
> > /builder new => event1
> > /inspect event1 /// proints the current json of event1, since it's empty it would look something kinda like
> {
>    created_at: null,
>    pubkey: null,
>    kind: null,
>    tags: [],
>    sig: null,
>    ...
> }
> > event1.kind = 1 //// just a suggestion, whatever is $cohesive with how e2e repls are supposed to work, could also be instead something like `/set event1 kind=1 created_at=99999999`
>
> we would need account commands so I can do something like:
>
> > /account new => $alice
> > /set event1.pubkey = $alice.pubkey
> > /sign event1
> > /inspect event1
>
> these are just ideas; you don't need to follow this shapes

2026-10-27, Codex session `01a1780b-0cf6-7f11-89b2-565b3818b4dd`; exact UTC message time
unavailable. This replaces the agent's one-current-draft interpretation with named objects that
can be inspected, edited, assigned an author and signed. The examples explicitly leave command
spellings and mechanisms open.

> A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent, re-read files as needed, and carry the work through implementation and verification.

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The plan
was an agent's; the user directed that it be implemented. Its flow, which A37 and A53 to A56
realize:

```text
$alice = /account new
$bob = /account new
$event1 = /event new
$event2 = /event new
$event1.kind = 1
$event1.content = "hello world"
$event1.tags = [["t", "nostr"]]
$event1.tags << ["client", "repl"]
$event2.kind = 1
/sign $event1 $alice
/sign $event2 $bob
/inspect $event1
```

Editing a completed event changes only the assigned field, so its id and signature stay even
when the event becomes invalid. Its signing section is in [fava-accounts](accounts.md).

> Keep master’s error capture and /expect; apply it to the shared executor (Recommended)

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The
user's answer to the question whether the merged result keeps the plan's `/expect-failure` or
master's `$err = /command` with `/expect $err.error == true`. It removes the plan's
`/expect-failure` and applies A48 to A51 to commands, assignments and appends (A54).

> an assignemtn should show what was assigned:
>
> fava> $e.kind = 1
> {
>   "content": "",
>   "created_at": null,
>   "kind": 1,
>   "tags": []
> }
>
> should have shown
>
> 1
>
> as the output

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. A
successful assignment shows and yields the value assigned (A54).

> Use shared command modules, as recorded on master (Recommended)

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The
user's answer to whether the plan's app-owned `/event` and `/sign` follow the shared-command
ruling in A52. They are shared `e2e-repl` modules that `fava2-event-builder` mounts (A37, A56).

> add-signer should support both nsec and hex!
>
> and the result should show me npub: <npub1....> as well as pubkey: <hex-pubkey>

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.

> public key is ALWAYS hex
> secret key is ALWAYS hex (and should be called "private key", not "secret")
>
> nsec => bech32 private key
> npub => bech32 public key

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.
This corrects the earlier REPL presentation that returned npub under `public_key` and nsec under
`secret_key`; the earlier requests to print disposable private-key material remain in force.

> move /sign into `/event sign event [account]`
>
> and add `/event validate event` too

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. This
replaces the plan's `/sign $event1 $alice` above with `/event sign`, removes `/sign` without an
alias, makes the account optional and adds `/event validate`. A57 records the design.

> obviously when no account is provided it uses the default fava scope (i.e. fava.default().sign(event))

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. Omitting
the account signs through `fava.default()`; a draft finalizes for the default scope's account
(`Scoped::account()`, fava A22).

> we should add support for this to the e2e repl like
>
> /account add-signer ncryptsc11...
> Password: *****

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. A60
records the design.

### NIP-19 REPL

> use digdig read 01a1780b-0cf6-7f11-89b2-565b3818b4dd/transcript to see what I requested for the e2e repl
>
> I want the same for nip19 support using fava-nip19 crate with commands like /encode $event1 [note1|nevent1|naddr1] or /encode $bob [npub|nprofile] or /decode naddr1.... /decode nevent1.... etc etc

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The
referenced transcript's latest request is an Opus-reviewed plan for a shared named-event/account
workflow. This extends that design request to a NIP-19 REPL; the command spellings above are
illustrative.

### Relay pool inspection

> we also need a way to see the state of the relay pool and inspect that kind of stuff

2026-10-28, current conversation; exact session and UTC message time unavailable. Answered by A64.

### Scope and subscription REPL

> ```
> $scope1 = /scope new [--relay relay1] [--relay relay2]
> $sub1 = /subscribe [$scope1] <filters>
> $sub1.event_count
> $sub1.events
> $sub1.eose // true or false
> /close $sub1 // closes the subscription
> ```

2026-10-28, via the coordinating session; exact session and UTC message time unavailable. The
user's sketch of the REPL surface for scopes and subscriptions. The user then said: "feel free to
deviate from that pseudocommand list I gave you, make it cohesive with what makes sense". The
spellings are therefore illustrative; A63 records the shape built.

> yes, exclusive_relays should clear on_relays, the "only ask relays A, B, C but also accept events from relays A, B, C, D" is YAGNI, we can drop that support

> add getters, clean the repl

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; *adjacent*
([fava-scope](scope.md) A22, A23). The first answers that `/scope new`'s "only this relay" no longer
needs `on_relays([])`; the second answers that `fava::Scope` had no getters, so the REPL kept its
own copy of what `/scope new` was given. A63 reads the scope's getters and keeps no copy.

### The REPL as a model of fava's API

> we are doing this exercise also to model what the fava crates dsl should look like; so whatever is unconfortable here is feedback to improve the fava crates

2026-10-28, via the coordinating session; exact session and UTC message time unavailable. Said
while reshaping the REPL's objects to expose fava's public methods one to one. Told that every app
walked a subscription's relay requests by hand to learn whether it had caught up, the user
approved making it a fava change. Answered by A66.

### Configuring the routers from the REPL

> ```
> /config relays -- list current relays configured in any router
> /config relays indexer add purplepag.es
> /config relays fallback add sometjhing.else
> ```
>
> why not simply make it outbox.add(<relay>) so the repl could create the fava instance with the
> routers installed and empty, so I could add them like that?

2026-10-28, via the coordinating session; exact session and UTC message time unavailable. The
sketch comes first, the question after it. The sketch is not binding; the question is the decided
design. Answered by A65 and [routing](routing.md) A29.

### Checks and expected failures

> would it make sense to remove /expect-failure and make `/expect` accept some kind of `not` argument? like `/expect not $alice = $bob`

> `$variable = ` (empty assignment) starts an empty block ... capturing whatever like if it throws an error

> I don't want some super complex machine ... you tell me what we should do

2026-10-27, current conversation; exact session and UTC message time unavailable. The first
sentence asks to replace `/expect-failure` with a negated `/expect`; the second is an idea for
capturing a failure in a variable; the third hands the design to the agent. The spellings are the
agent's decision (A48 to A51).

### Input language

> so the repl line splitter is just doing some arbitrary mtching but for example if I do `/event from {` it doesn't recognize that I opened a `{` and didnt close it? is this hand rolled? shouldnt we be using something more professsioan and well supported to interprtet the repl's input? research and advice

> no, this sounds like adding more hacks...

> … complete, with help, with string interpolation, with variables, with assignments, with multi-line inputs when an unfinished { [ " or such character shows up

> nah, ok, I don't want this; I dont want to keep this nu-cli fork.... it's too much to ask, let's abandon this experiment

> yes, both

2026-10-27, current conversation; exact session and UTC message times unavailable. The first
reports that `/event from {` does not continue. The second rejects an agent's proposal to make
the word splitter treat a word starting with `{` or `[` as JSON. The third describes the package
the user wanted. The fourth abandons an agent's embedding of Nushell's REPL. The fifth accepts an agent's proposal to write the current syntax as
a formal grammar parsed with `winnow`, the parser itself reporting unfinished input so the
terminal continues the line. A11 is the grammar.

> yes, whatever is the easiest way to do robust, non-hacky interpolation -- if there's a crate for interpolation that we should consider, we can

> whatever is the normal fucking characters! yes, I didnt fucking list them all, obviously

2026-10-27, current conversation; exact session and UTC message times unavailable. The first
answers an agent asking whether string interpolation is wanted and with what syntax; the second
answers which characters continue a line, the user having named `{`, `[` and `"`. Both are in
A11.

## Assumptions

- A42. **Proposed NIP-19 REPL (2026-10-27), design only.** The consumer proposal is
  [`examples/e2e/nip19/README.md`](../../examples/e2e/nip19/README.md). The app mounts shared
  account and event commands (including `/event sign`) and owns only NIP-19 input projections and result records.
  Shared `e2e-repl` owns the reference grammar, bindings and field edits (A53 to A56), which now
  exist; the shared `/event` (with `sign` and `validate`), `/account new` and `/inspect` it provides are the commands
  the proposed app mounts. The NIP-19 app itself and its whole-object codec inputs are not
  implemented. No second object registry or variable language is introduced by this proposal.
- A43. **Proposed codec commands.** `/encode <value> <format> [--relay <hint>...]` returns a
  scalar string. `/decode <text>` returns an ordinary `Output::Record` containing `prefix` and
  format-specific fields. Formats are the canonical bare prefixes `npub`, `nsec`, `note`,
  `nprofile`, `nevent`, `naddr` and deprecated `nrelay`, without aliases ending in `1`. Both
  commands delegate to `fava-nip19`. The existing result binding, scalar field access, rendering
  and assertion paths serve decoded records; no typed NIP-19 variable or inspection operation
  is added.
- A44. **Proposed object projections.** Whole event inputs resolve to their current stored
  `Event`, not to an event rebuilt from displayed output. `note` uses its stored id; `nevent`
  uses its stored id, public key and kind; `naddr` uses `Event::coordinate()` and fails if none
  exists. A draft is an input error. Deliberately edited completed events retain their stored
  fields; encoding does not finalize, sign, rehash, verify or repair them. Neither codec command
  fetches or publishes. Account/public-key
  references supply the public key for `npub`/`nprofile`. Objects are realized and resolved by
  A53 to A56: an event is an app object read through the `Objects` inspection of its owning module,
  and `/account new` returns an account reference.
- A45. **Proposed scalar inputs and metadata.** Public-key formats accept key hex or
  `npub`/`nprofile`; event-id formats accept id hex or `note`/`nevent`; `naddr` accepts an encoded
  address or `Coordinate::from_str` text. `nsec` accepts private-key hex or `nsec` from explicit
  key data, including `/key generate`, without account private-key export. `nrelay` accepts raw
  relay text or encoded `nrelay`. Conversion stays within these identity families and retains
  metadata the destination format represents. Only `nprofile`, `nevent` and `naddr` take
  repeated `--relay` hints: supplied hints replace carried hints, and omission preserves them
  or starts empty. Relay hints remain raw strings in order, including duplicates; they are
  never inferred from routing or account state.
- A46. **Proposed decoded records.** In addition to `prefix`, `npub` yields `public_key`;
  `nsec` yields `private_key`; `note` yields `id`; `nprofile` yields `public_key` and `relays`;
  `nevent` yields `id`, `relays`, `author` and `kind`; `naddr` yields `identifier`, `public_key`,
  `kind` and `relays`; `nrelay` yields `relay`. Keys and ids render as lowercase hex; reference
  kinds preserve `u32` through `Output::Number(u64)`. Absent `nevent` author/kind render as
  `null`. These records are snapshots, not synthesized events or live object bindings.
- A47. **Proposed delivery sequence.** Converge the shared reference contract with this command
  design, then land the shared named-event/account workflow as a bounded change. Add a thin
  real account/event-to-encode-to-decode vertical, then complete all seven formats, command
  errors, help/completion and scripted replay/assertions. Codec projections can be developed
  independently, but scalar-only coverage does not complete the requested whole-object flow.

- A41. **Key input and output (2026-10-27).** Shared `e2e-repl` renders public keys as
  lowercase hex. `/key generate` returns `private_key` and `public_key` as 64-character hex,
  plus `nsec` and `npub` as their Bech32 encodings. `/account add-signer` accepts a hexadecimal
  private key or nsec and returns `{ npub, pubkey }`, with `pubkey` hexadecimal. User-facing
  key parsers accept the matching Bech32 encoding as well as hex; `fava-nip19` owns the NIP-19
  conversion, while `fava-signer-local` checks the private-key scalar and derives its public key.

- A37. **Event-builder REPL (2026-10-27), implemented.** Package `fava2-event-builder`
  ([README](../../examples/e2e/event-builder/README.md)) builds, edits, signs, validates and
  inspects events by name. It defines no command: it mounts the shared `/key`, `/account`,
  `/event` (with `sign` and `validate`, A57) and `/inspect` (A52). It replaces the earlier proposed `/builder` and `/set` interface. Its
  checked scripts need no relay, so the relay-fixture assumptions A3/A4 do not extend to it; the
  scripts run the real binary and check the signed events with `Event::verify`, outside the app.
  The older proposals that this replaces: the optional author belonging to a named draft (the
  account is an argument of `/event sign`), `/builder finalize` (signing finalizes a draft), a draft
  view with invented author, id and signature fields (a draft shows only the builder's four
  fields), and signing by `event.pubkey` with no `/account new` ([fava-accounts](accounts.md)
  A24).

- A36. **Finish the current example surface (2026-10-18).** Keep the four meaningful REPLs supported
  by current owners: account, replaceable-update, publication-progress and the query/routing
  explorer. Migrate their source, scripts, manifests and build targets together. Remove executable
  shells for group-dependent reactive-feed, simple-groups and relay-auth because their required
  group/auth implementations are absent. Their requested capabilities remain specified and
  unimplemented, not withdrawn. Add no compatibility APIs, polling or new domain feature merely to
  run an example.
- A1. Apps live in `examples/e2e/<app>`, one Cargo package `fava2-<app>` each, every one a root
  workspace member with its Bazel tests under `//examples/...`. Example-only shared crates live in
  `examples/crates/`: `e2e-support` (relay fixtures) and `event-samples` (benchmark samples, see
  [Verification](verification.md)).
- A2. Every current app is a REPL: `account`, `replaceable-update`,
  `publication-progress`, `relay-query-routing-explorer` and `event-builder`. Each
  reads commands from its user and runs the same lines as a script, as the user demanded on
  2026-08-27 20:24.
- A3. Every app has an automated run in Cargo (`tests/e2e.rs`) and Bazel (`:e2e`) that runs its
  binary through the shared launcher against local relays; `event-builder` uses no relay and its
  run starts the binary directly.
- A4. Relays in automated runs are local processes started by one launcher,
  `examples/crates/e2e-support/live/run-supervised.py`, for one named profile
  (`FAVA_E2E_PROFILE`), each bound to a loopback port the system picks and passed to the app as a
  `FAVA_E2E_*` variable.
- A5. Keys, the app's and the fixtures', are made for each run and discarded; no app keeps key
  material.
- A6. An automated run never reaches the network. A person may point `/relay sent` at any relay
  for a read; it is never a publication destination unless the person names it in a publishing
  command. The fixed explorer's `wss://`-only rule and cap of three relays are gone (A34).
- A7. Each app's README says what a person can do with it (a short session), then the Rust that
  does it, taken from the app, and how to run it. The user asked for a README that shows an app developer how the app uses fava2
  (2026-08-27 20:50).
- A8. Apps reach fava2 only through its public API: no mock, no direct store or transport access,
  no relay socket of their own, no polling; each wait is bounded and ends on a change signal.
  Fixture controls stay at fixture boundaries, outside fava2.
- A9. The e2e rules the user gave the fava e2e-builder agent (2026-09-01) are kept in this spec,
  not in a rules directory; fava2 has no `examples/docs/rules`.
- A10. One example-only engine crate, `examples/crates/e2e-repl`, holds the REPL and the
  plumbing every app shares; each app holds only its own commands; `e2e-support` stays the fixture
  owner. It uses `clap` (arguments and help), `reedline` (line editing, session history) and
  its terminal backend `crossterm`, which the engine does not call itself, and `winnow` for the
  input grammar (A11). The user asked for "a proper and good repl crate" and floated shared crates as an
  idea; the one-crate split and the crate choices are the agent's. The user's words for the
  scope of a REPL are "across different verticals" (2026-09-12). Shared waiting is
  `e2e_repl::wait_until` over a `Live`; the library adds no wait combinator (`live-values.md` A12),
  and each app uses it when it becomes a REPL instead of a local wait helper.
- A11. **Input grammar (2026-10-27), built.** Every statement the REPL reads, at
  a terminal or from a script, is this grammar, parsed by `winnow`. `/` is ordered choice, `[ x ]`
  optional, `{ x }` zero or more, `{ x }-` one or more, and `( not a, b )` any character but
  those, `&x` and `!x` a lookahead that consumes nothing (`x` must, or must not, follow), and
  `end` the end of the statement; `ws` is one or more spaces, tabs, or `\` followed by a line
  break, and a statement may have `ws` before and after it.

  ```text
  statement  = comment / [ binding ] ( edit / command / read )
  comment    = "#" { any character up to the end of the line }
  binding    = "$" name ws "=" ws                   ; name is not "env"
  edit       = "$" name "." field ws ( "=" / "<<" ) ws ( reference / json )
  command    = "/" { not ws }- { ws argument }
  read       = reference
  argument   = string / container / reference &( ws / end ) / word
  reference  = "$" path
  path       = name { "." field }
  word       = ( not ws, '"', "{", "[" ) { not ws }
  name       = letter { letter / digit / "_" }
  field      = { letter / digit / "_" }-
  json       = string / container / number / "true" / "false" / "null"
  container  = object / array                       ; RFC 8259, with `string` as its strings
  string     = '"' { escape / interp / !"${" ( any character but '"' and "\" ) } '"'
  interp     = "${" path "}"
  escape     = "\" ( '"' / "\" / "/" / "$" / "b" / "f" / "n" / "r" / "t" / "u" 4 hex digits )
  number     = RFC 8259 number
  ```

  A blank line does nothing. An argument ends at `ws` or the end of the statement, so `"a"b` and
  `{}x` are errors. A `$` word that is not a whole `reference` (`a$l`, `$5`, `$l.`) is a `word`.
  The parse result carries the meaning, so nothing after parsing re-reads text: a `string` is its
  decoded text and interpolations, a `word` its verbatim text, a `reference` the path A53
  resolves (`$env.NAME` reads the environment), a `container` argument reaches the command as its
  compact JSON text, and an edit's `json` reaches the object's module as a JSON value (A54).
  Unlike RFC 8259, a `string` may contain line breaks, inside a container too. A string's escapes
  are JSON's plus `\$`, a literal `$`: `\n` is a line break, and any other backslash sequence is
  an error.

  A string interpolates `${path}`, the braced form of the reference `$path`, as a JavaScript
  template literal does: `"hi from ${alice.npub}"`, `"${env.HOME}/keys"`. A `$` not followed by
  `{` is text, so `"${ x}"` is an error. When the statement runs, each interpolation is resolved
  as its reference would be and replaced by the value's text if it is text, otherwise by the
  value as one line of JSON, as a script prints it (A14). The result is text, never a reference.

  Input that ends inside a `string` or `container`, or right after a `\` outside a string, is
  unfinished, not wrong; so every `"`, `{` and `[`, and a trailing `\`, continue. Input that ends
  inside an `interp` is an error, since no line break can finish a path. At a terminal, Enter on
  unfinished input starts a new line of the same statement (the line editor's validator asks the
  parser). In a script the next line joins the statement after a line break; a script ending
  inside one fails with `line N: … is never closed` (A12). An unclosed `"` therefore takes the
  following lines into the string up to the next `"`. A prompt answer (A13) does not continue.
  So this continues at a terminal and works in a script:

  ```text
  $draft = /event from {
    "content": "hello world",
    "created_at": 10000
  }
  ```

  The user offered `=> $variable` (2026-08-27) and then both `=> [variable]` and
  `bobPubkey = /command` (2026-09-09) as ideas; the grammar takes `$name = `. One executor runs
  the three statement forms, each optionally bound.
- A12. Terminal input runs interactively; any other input runs as a script, echoing each line as
  `> line`, stopping at the first failing statement with `line N: message` (N its first line) on
  standard error and exit status 1, else exit 0. No pty is involved.
- A13. A missing required argument is prompted for interactively and fails the line in a script.
  A reply that is one whole `$` reference is read like a typed one and still fills one argument;
  any other reply, JSON included, is that argument verbatim (A53).
- A14. In a script each result prints to standard output as one JSON value on one line (keys
  and event ids as hex; Bech32 encodings named `npub` and `nsec`); errors print to standard error naming the fava2 error. At a
  terminal only, results are indented and coloured (keys, text, numbers, null), errors are red,
  Tab completes command names and flags from the clap command tree and `$` names from the bound
  variables (an object name completes whole; its field names are not completed, and after
  `$x.f =` or `<<` only `$` words complete), and the prompt shows the
  current account (shortened hexadecimal public key, or `fava` with none). The user approved a polished REPL with colours
  on 2026-08-28.
- A15. A script checks results with `/expect` (A48); a must-fail command is captured by a binding
  (A49). There is no `dump` of variables for an outside checker, which the user sketched on
  2026-08-27. Readback names the relay explicitly and checks its observed relay fact.
- A16. Every command fails after 30 seconds, not counting time spent waiting for a password (A60).
- A17. App-owned numbers retain event subscriptions across lines. A current-account author input
  is derived from fava-accounts' live state, rather than maintained as an app copy of account selection.
- A18. The account app mounts shared `/key generate` and `/account add-signer|select`, then its
  own `/status`, `/publish`, `/read`, `/follow` and `/changed`. It also mounts the shared
  `/event` commands (A57): signing names the account that signs. Publishing takes a signed event
  object (`/publish $event --relay URL...`). The user's `/login new alice`, `/login switch` were
  illustrations, not fixed command spellings.
- A20. A read with no `--relay` asks no relay; a publishing command requires at least one
  `--relay`, because the REPL's `Fava` installs no routers unless the app does (A29).
- A21. The account app follows the user's 2026-08-30 scope (account and what is immediately
  related: publishing with the account it names, a query that follows the current account across a
  switch). `/follow --kind <n>` subscribes with the authors as a live set of the current
  account; its script publishes as two accounts, follows one, switches, and checks the
  same subscription now shows the other's event and none of the first's. Selection drives
  `/follow` only; it does not choose the signer (A57). Profile work is not in
  the app (the plan the user agreed to on 2026-08-30 11:52 removed it): publishing with the
  account that signed and reading the relay's copy back use the shared `/event sign`, `/publish`
  and `/read`.
- A22. Signing requires a kind and treats no kind as special (2026-08-28: "no content kind
  should be treated special"): a draft without `kind` fails to sign with `MissingKind`.
- A23. Generated private-key material prints in full (2026-08-29, 2026-08-30); its field names
  and encodings follow A41.
- A24. An app keeps state that outlives a line (a live composition, say) with
  `Session::state::<T>()`: one `Default` value per type, dropped with the session. The
  engine keeps no app-specific field.
- A25. An app has no `run.sh` (2026-10-28: "I don't want a run.sh -- delete it"). A person starts
  it with `tools/cargow run -p fava2-<app>`; a converted app's script drives the same binary,
  piped into the launcher's fixture profile, and `tests/e2e.rs` and `tests/bazel_e2e.rs` assert the script exits
  0 and that every command line was echoed, so a script that stops early fails.
- A26. A replacement scenario fixes event timestamps so the intended winner does not depend on
  same-second ID ordering. `/scope apply
  --relay <url>...` is `Fava::apply` with `on_relays`, so an app whose subscriptions have no
  router asks a default relay. A script that needs an event to win or lose by time fixes
  `--created-at`, since it has no arithmetic.
- A27. The group-dependent reactive feed is the account → follows → saved groups → group-state
  chain; the current explorer demonstrates only its live author/follow inputs.
- A28. `replaceable-update` opens the author's kind-3 records through `Scoped::subscribe`, retains
  that observation, and passes the selected record's event to `follow` or `unfollow`. A built edit
  is immutable app intent: a replacement arriving before publish does not silently rebase it.
  Publishing finalizes the builder for the REPL's author (the scope's account, else the current
  account), signs it through the scoped signing operation and publishes the signed event
  through the same scope.
- A29. **Live publication demo (2026-10-25).** `publication-progress` admits unsigned events
  and retains the owner's `Live<PublicationState>` per numeric alias. `show` reads current
  progress; `wait` awaits a change, returning immediately for a durably terminal record or
  signing error; `stop` forwards scoped cancellation. Output includes signature presence,
  targets, pending destinations, exact relay answers, routing completion, stopping and runtime
  signing errors. The real relay fixture exercises acceptance, refusal, routing and cancellation;
  a controlled failing signer exercises the same wait/output path. A pending unsigned event is
  awaiting a signature only while unstopped and without an error. The separate configurable
  published-success policy is not represented as durable terminality.
- A30. NIP-29 group creation, state, management, saved-group and multi-host behavior remain required
  as specified in [Protocols](protocols.md); raw generic event commands do not stand in for group
  semantics.
- A31. Current examples use the ordinary relay fixture and do not claim authentication support.
  Connection-owned challenge handling and app-selected policy remain the intended behavior in
  [Authentication](authentication.md).
- A32. The shared REPL owns line parsing, variables, references and edits (A53, A54), output,
  key generation, signer attachment, account creation and selection, event objects and signing
  (A56, A57), `/inspect` and default relay scope. Apps own their session setup and any state of
  their own; `account` also still owns `/publish`, and `replaceable-update` and
  `relay-query-routing-explorer` their `/event publish`, until consolidated (A52). It also exposes helpers for exact-relay subscriptions,
  live author filters and signal-driven waits for records/relay EOSE. Event construction,
  publication and retained app handles use current public scoped operations directly.
- A33. The desired AUTH example scenarios are delayed decision, decline, rejection and stale
  attempt; they remain authentication work.
- A34. The query/routing explorer reads NIP-11, retains live author/follow queries, and exercises
  fava-router-outbox then fava-router-fallback against ordinary local relays. Its separate seeder keeps routing-discovery
  input out of the session cache until relay demand brings it in. Actual relay observations are
  checked in records. EOSE reports relay progress; selected records and
  demand/progress are independent samples.
- A35. The account REPL covers key generation, signer attachment, selection and inspection,
  signing through the shared `/event sign`, publishing the signed event object, explicit-relay
  readback, and a live author request that follows current-account switches. It preserves the
  distinction between signing, admission and relay observation. The former AUTH, direct-accept
  and cache-off commands are removed rather than adapted through obsolete APIs.
- A48. `/expect <a> == <b>` and `/expect <a> != <b>` compare the two resolved texts; the operator
  is required. Resolving a missing variable, field or index is an error, never a pass.
- A49. `$x = <command>` binds `{error: true, message}` and continues the script when the app
  command's own `run` returns an error. Errors raised before `run` (unknown command, parse or clap
  errors, missing arguments, an unbound `$ref`, the 30 s deadline) end the script, and
  `$x = /expect ...` never captures. A failing line without `$x =` ends the script. Successes carry
  no `error` field. The same capture covers an edit that the object's module rejects (A54).
- A50. `.count` after a list yields its length, so `/expect $x.pending.count == 0` checks that a
  list ends. Commands do not return hand-made count fields.
- A51. `/expect-failure` is removed. A must-fail case is `$e = <command>` followed by
  `/expect $e.error == true` and `/expect $e.message == "<exact message>"`.
- A52. **One meaning per command (2026-10-27).** The user: "I do want commands to mean
  consistently the same thing; we shouldn't have the possibility of having one app defining what
  /event means and another defining it in a differetn way". Every command module lives in shared
  `e2e-repl`; an app lists the modules it mounts and supplies only its session setup (routers,
  event cache). The target is that apps define no commands, so no app gives a command name its
  own meaning. Not every app mounts every module. The `/publish` of `account` and the `/event publish` of `replaceable-update` and
  `relay-query-routing-explorer` predate this and are still app-owned; consolidating them into
  the shared modules is separate work.
- A53. **References and snapshots (2026-10-27).** A variable holds a `Binding`: an `Output`
  snapshot, or an `ObjectRef`, which is an account (owned by `fava-accounts`) or an app object
  (an `ObjectId` into a module's own state in the `Session`). Nothing copies account state, and
  there is no editable JSON mirror. A command returns a `Binding`; the apps that return only
  results wrap them as snapshots (`Binding::from`). A line of one reference, `$x.field` and
  `$x.field.N` read an object's current state; `$y = $x` binds the same object, an alias, and
  rebinding a variable changes only that binding. `/inspect $x` returns a frozen snapshot of the
  current state, and `$s = /inspect $x` keeps it. A command returning an object prints its
  current state and binds the reference. A module that owns objects implements `Objects`
  (`inspect`, `edit`) for its state type and makes ids with `Session::new_object`; the engine
  routes a reference to the owning module, so a mounting app carries no object routing. Objects
  live until the session ends: no clone, delete, collection or capacity mechanism. As a clap
  argument a reference is passed as text: an account as its hexadecimal public key, an app object
  in a private encoding (a character nobody types, then the id) that only the shared `parse_object`
  value parser accepts, so no handle syntax is public. `/account new` makes a `LocalSigner`, registers it with `fava-accounts`
  and returns the account; `/account add-signer` returns the same kind; neither selects an
  account or changes the default scope. An account reads as `{ npub, pubkey }`.
- A54. **Edits (2026-10-27).** `$object.field = <value>` replaces one top-level field and
  `$object.field << <value>` appends one item to a list field. The value is one reference or one
  JSON value (A11); a referenced snapshot's value is used as JSON, and an object stays a typed
  `Operand::Object` for the module to refuse or interpret. An edit names exactly one field of an object; `$env` and
  non-objects cannot be edited. Edits go through the same executor as commands: `$e = <edit>`
  binds `{ error: true, message }` and the script continues when the object's module rejects the
  edit, exactly as A49 does for a command's own `run`; errors before the edit reaches its module
  (grammar, unbound names, a snapshot as target) end the script. A successful assignment yields
  the value assigned ("an assignemtn should show what was assigned", 2026-10-27, see Requested):
  `$e.kind = 1` prints `1` and `$k = $e.kind = 1` binds the snapshot `1`, which `/expect $k == 1`
  reads. The value is the operand as given, made into an `Output` before the module applies the
  edit, so an operand an `Output` cannot hold (a negative or fractional number) fails the line
  with the object unchanged, and `$e = $obj.field = bad` captures that failure like a module's
  rejection. When the operand is a reference to an account or object, the result is that
  reference. An append yields the edited object, printed in its current state, and binds the
  object itself, an alias that sees later edits. Reading a reference (`$e`, `$e.kind`) still sees
  current state and `/inspect $e` stays frozen. There is no `/expect-failure` for edits either
  (A51).
- A55. **`/inspect` (2026-10-27).** `/inspect $reference` prints a frozen copy of what the
  reference shows now and is a built-in beside `/expect`. It is handled before clap because it
  reads a whole reference rather than text; the clap entry exists for `/help` and completion.
  With no argument a terminal asks for the reference; a script fails naming it. It never
  captures, like `/expect`.
- A56. **Event objects (2026-10-27).** Shared `/event new` makes an empty draft and
  `/event from <json-text>` parses text and calls `EventBuilder::from`; both return the object.
  An event object is a draft (`EventBuilder`) or a completed `Event`. A draft inspects as
  `{ content, created_at, kind, tags }` (the `Serialize` of [fava-event-builder](event-builder.md)
  A7; display keys are alphabetical because `serde_json` does not keep insertion order), a
  completed event as its native serialization. Every edit uses one mechanism: serialize the
  object, require the field to exist, replace it or push onto its list, rebuild with
  `EventBuilder::from` (a draft) or `Event` deserialization (an event), and store the rebuilt
  object only if that succeeds. So draft `kind` and `created_at` accept `null`, a completed
  event's `id`, `pubkey` and `sig` are editable with `sig` nullable, untouched fields keep their
  bytes, and editing verifies nothing, recomputes no id and clears no signature. Appending an
  account or an event to a draft's `tags` calls the builder (A61); the shell never chooses `p`,
  `e`, `a` or author tags. Signing and validating are A57.
- A57. **`/event sign` and `/event validate` (2026-10-27).** The user: "move /sign into
  `/event sign event [account]`" and "add `/event validate event` too". `/sign` is removed with
  no alias; `EventCommands` is deleted and an app mounts `#[command(subcommand)]
  Event(EventCommand)`. The `account` app's own signing command and its signed-event store are deleted;
  it mounts `Event(EventCommand)` and `/publish` takes an event object (`/publish $e --relay URL...`,
  read through the shared `stored_event`, which fails on a draft).
  `/event sign <event> [account]` with an account finalizes a draft with the account's public key
  and stores the unsigned `Event` before awaiting the signer, signs a clone through a scope that
  selects only that account, and replaces the stored event on success. A finished event is signed
  as it stands, so signing again does not repair an edited id. A missing kind leaves the draft
  unchanged. An error or the 30 s deadline leaves the finalized event with its timestamp and id;
  a retry signs it unchanged and never finalizes again. The pubkey check belongs to the signer
  ([fava-accounts](accounts.md) A24), not to the REPL. The command returns the event object.
  Omitting the account signs through `fava.default()` (the user, 2026-10-27, current Codex
  conversation: "obviously when no account is provided it uses the default fava scope (i.e.
  fava.default().sign(event))"). The command builds the handle first (a named account:
  `scoped(Scope::new().with_account(a))`; omitted: `fava.default()`) and a draft finalizes for
  `Scoped::account()` of that same handle ([fava](fava.md) A22), so the finalizing account and the
  signing account cannot differ. There is no fallback to the event's author or to the current
  account, which signing ignores ([fava-accounts](accounts.md) A24). A finished event with no scope account fails with
  `SignError::NoAccount` from `fava-accounts`, shown as `NoAccount`, and stays as it was; the REPL
  has no account check of its own. A draft with no resolved account fails before finalizing and
  stays as it was: `no account to finalize the draft: /event sign <event> <account>`. No REPL
  command sets the default scope's account (`/scope apply` takes only relays; `/scope new
  --account` makes a scope object and changes no default, A63); a test calls `fava.apply(Scope::new().with_account(a))` and an app may do
  the same in `Commands::configure`. No app does today, so a real binary shows only the two
  omitted-account failures and the success path is unit-tested in `e2e-repl`. `/event validate <event>` calls `Event::verify` (owned by `fava-primitives`)
  on the stored event and mutates nothing. A valid event is returned as it is, as the object, like
  `/event sign`. An invalid event fails the command with the `VerifyError` name as the message:
  `Id` (checked first, so an edited unsigned event is `Id`), `Unsigned` or `Signature`. A failure
  is checked with `$r = /event validate ...` and `/expect $r.message == Id` (A49 to A51); an
  unbound validation that fails ends a script like any failing command. A draft is not an event:
  `a draft is not an event; /event sign finalizes it`. `/account select` sets the current
  account only and is not "for scoped signing".
- A59. **Interpolation is a grammar rule, not a crate.** The user wanted interpolation and
  allowed a crate (2026-10-27). The interpolation crates (`subst`, `shellexpand`, `strfmt`)
  substitute names from a map into finished text. Used here, one would re-read a string after
  the parser had decoded it, with a second escape syntax that would expand a decoded `\$` again.
  The `winnow` parser already reads strings and references, so `interp` is one rule in it. The
  braced-only `${path}` follows JavaScript template literals, which keeps a bare `$` in event
  content as text; rendering a non-text value as its JSON follows `jq`'s string interpolation.
  The trailing `\` is the shell's and Python's line continuation, kept because commands with
  many flags are long lines that no bracket continues.
- A60. **Encrypted `/account add-signer` (2026-10-27).** The user's `ncryptsc11...` is read as
  the protocol's `ncryptsec1`; no misspelt alias is accepted. An argument whose first ten
  characters are `ncryptsec1` (any letter case) asks for one `Password:` and decrypts with
  `fava-nip49`; the 32 bytes go through the existing `LocalSigner` and account registration.
  Hex and nsec behave as in A41. The prompt exists only at a terminal. In script mode an
  ordinary `ncryptsec1` import fails with `a password is needed but this input cannot ask for
  one`, and a capturing binding (`$e = /account add-signer ncryptsec1…`) receives that error and
  the script continues; no following line is read as a password. A bound import at a terminal
  prompts as usual. Typing is masked with `*`; Backspace erases, Enter accepts, Ctrl-C or Ctrl-D
  cancels (`password entry cancelled`). The password is read outside the line grammar (A59): it
  is verbatim, with no `$` or `${}` interpolation, JSON, continuation, history or completion. A
  wrong password reports `fava-nip49`'s message and attaches nothing. The input thread owns every
  read, so an abandoned request cannot stop it, and `crossterm` (the version `reedline` uses)
  does the masked read. The 30 s deadline (A16) moves later by the time a command spent waiting
  for a password; the credit belongs to that command only. Export, a password flag, environment
  or configuration source and retry are not added.
- A61. **Tagging a draft by reference (2026-10-27).** `$draft.tags << $account` calls the
  draft's `EventBuilder::tag_pubkey` and `$draft.tags << $event`, where `$event` is a finished
  event of the same event objects, calls `EventBuilder::tag_event`
  ([fava-event-builder](event-builder.md) A10, A11). The shell maps an operand to one builder call
  and chooses no row, so the rows and the skipping of rows the draft already has are the
  builder's. The edit yields the edited draft, as every append does (A54). Every other use of an
  account or an event as an operand is an error that changes nothing: assigning one, appending one
  to a field other than `tags` (`an account or an event can only be appended to a draft's
  `tags``), appending to a finished event (`only a draft takes an account or an event; a finished
  event's `tags` take rows`), and appending a draft (`a draft is not an event; /event sign
  finalizes it`). An object of another module is `no such event`. `scripts/tagging.txt` runs the
  flow through the real binary.
- A62. **`/event reply` (2026-10-27).** Shared `/event reply <event>` takes a finished event of any
  kind from the same event objects, calls `EventBuilder::reply(&event)`
  ([fava-event-builder](event-builder.md) A13 for kind 1, A14 for every other kind) and returns the new draft object, in the shape of `/event new`; the command shape is the
  agent's decision, from the user's `EventBuilder::reply(event)`. The shell chooses no kind, `e`
  or `p` row: `fava-event-builder` does. The draft is edited and signed like any other
  (`$reply.content = "hi"`, `/event sign $reply $bob`). A draft as the parent fails with `a draft is
  not an event; /event sign finalizes it`, as in A61. `scripts/reply.txt` runs a reply and a
  reply to that reply through the real binary; `scripts/comment.txt` runs a comment on a kind
  30023 article and a reply to that comment.
- A64. **`/relay`, shared (2026-10-28).** The user: "we also need a way to see the state of the
  relay pool and inspect that kind of stuff". Shared `e2e-repl` owns `/relay` (A52), so it has one
  meaning in every app that mounts it. `/relay document <url>` and `/relay sent <url> ...` moved
  there unchanged from `relay-query-routing-explorer`. The agent added `/relay list`, which reads
  `FavaRelayPools::relays()` and returns `[{ relay, account, connected }]`, and `/relay show <url>
  [--account <pubkey>]`, which returns `{ relay, account, connected, subscriptions }` with each
  subscription `{ id, filters, holders, state, message, eose }` from `Relay::subscriptions()`
  ([relays](relays.md) A39). `state` is `pending`, `active` or `closed`; `message` is the relay's
  `CLOSED` text and null otherwise. `show` fails, creating nothing, when the pool holds no relay
  for that URL and account; `list` and `show` neither connect nor read NIP-11, so inspecting does
  not change what is inspected. A relay with no account and the same URL as one with an account
  are two entries. `relay-query-routing-explorer/scripts/relays.txt` shows a `/subscribe`
  appearing as one REQ with EOSE, a second equal one raising `holders` to 2, and `/close` lowering
  it and then removing the REQ.
- A65. **`/router`, shared (2026-10-28).** The user's sketch (`/config relays ...`) and question
  are under Requested ("Configuring the routers from the REPL"); the spellings are the agent's.
  Shared `e2e-repl` owns `/router` (A52) and `install_routers(&fava, state)`, which an app calls
  from `Commands::configure(fava, state)`. It installs `Outbox` then `Fallback`, both empty
  ([routing](routing.md) A29), and keeps their handles in the session's state. A session starts
  with the routers installed and no relays, so an app needs no environment variables to start.
  - `/router list` returns `[{ router, relays }]`, `outbox` then `fallback`, in the order they run.
  - `/router outbox add <relay>` calls `Outbox::add` (the indexers); `/router fallback add
    <relay>` calls `Fallback::add`. Each returns `{ router, relays }` as it is after the add. The
    command is named for the router and the verb is the library's: `/router outbox add` is
    `outbox.add(..)`. There is no remove, as in the library.
  - `configure` gained a `&mut States` parameter so an app can put values in the session state
    when it builds `Fava`; the default ignores it. `publication-progress` installs its own
    `Fallback` and ignores it.
  - `relay-query-routing-explorer/scripts/routing.txt` lists the empty routers, adds the fixture
    relays from `$env.FAVA_E2E_INDEXER_URL` and `$env.FAVA_E2E_FALLBACK_URL`, and lists them
    again. The other explorer scripts name their relays and run without the routers having any.
- A63. **Scope and subscription objects (2026-10-28).** The user's sketch is under Requested
  ("Scope and subscription REPL"); he allowed deviation, so the choices below are the agent's.
  Shared `e2e-repl` mounts them (A52); `relay-query-routing-explorer` mounts all four commands
  and `scripts/subscribe.txt` runs against the ordinary fixture's real relays.
  - `/scope new [--relay URL]... [--exclusive-relay URL]... [--account KEY]` makes a scope object
    (A53) beside the existing `/scope apply`. A flag is named for the `fava::Scope` method it calls
    and means one thing in every command: `--relay` is `Scope::on_relays` (additive, as in
    `/scope apply --relay`), `--exclusive-relay` is `Scope::exclusive_relays`, `--account` is
    `Scope::account`. `--relay` and `--exclusive-relay` together are refused, because an exclusive
    set clears on-relays ([fava-scope](scope.md) A22). The object holds the partial `Scope` as
    given, not a resolved `Scoped`, so a field left out inherits the default scope when a
    subscription uses it, the same moment an omitted scope does. It reads
    `{ account, relays, exclusive_relays }` from the scope's own getters (A23 there; the REPL keeps
    no copy), `null` for inherited and `relays: []` under `--exclusive-relay`, and is not edited
    (an edit fails; make another scope).
  - `/subscribe [--scope $scope] <filters>`: the scope is a `--scope` flag and not the sketch's
    optional first positional, because clap does not allow an optional positional before a
    required one. Omitted, the subscription uses `fava.default()`. `<filters>` is one filter object
    or an array, read key by key into `Filter` builders (`ids`, `authors`, `kinds`, `since`,
    `until`, `limit`, `#<letter>`; another key is an error), because `Filter` has no reader
    (`fava-primitives` documents it as never read back from the wire) and the REPL's input
    language is its own. The object holds a real `Scoped::subscribe` `Subscription` and the events
    its callback collected (`collect_events`).
  - The object reads `{ closed, eose, event_count, events }`, current at each read (A53). `events`
    is newest first, in the shape of `event_output`. `eose` is true when
    `Subscription::eose()` reads `Received`: at least one relay request, every one with EOSE and
    none closed by its relay (A66). With no relay request, which a scope with no relay work or
    routers that chose no relay give, `eose` is false and stays false. `limit` bounds the relay's backfill; later events are held beyond
    it (`subscribe.txt` checks).
  - `/wait $sub [--event-count N]` is new: a script has no other way to wait for a subscription
    (A25's runners fail a script that does not finish, and reading a field at once races the
    relay). It returns the subscription once `eose` holds and, with `--event-count`, it holds
    exactly N events. It wakes on the subscription's own change signals through
    `wait_for_events`, fails on `Eose::Closed`, never sleeps, and ends at the 30 s engine deadline. It always requires
    EOSE so that a following `/expect $sub.event_count == 0` proves absence.
  - `/close $sub` drops the `Subscription`, which closes its observation and releases its relay
    requests. The object stays and then reads `{ closed: true, eose: false, event_count: 0,
    events: [] }`. A second `/close` and a `/wait` on a closed subscription fail. `/close` is
    named in the sketch and takes only a subscription; a later closable object would need a
    different name or a shared meaning (A52).
  - What `/subscribe` could replace, and what blocks each: `account`'s `/read` (an `ids` filter
    on an exclusive scope plus `/wait`; nothing blocks it); `account`'s `/follow` and `/changed`
    (`/wait` replaces `/changed`; `/follow`'s filters follow the current account, a `Live`
    filter input, and `/subscribe` takes fixed JSON); the explorer's `/query open|wait|author`
    (its authors are a live set from a follow list and a settable value, the same live-filter
    gap; `/query wait`'s exact event set is `/wait` plus `/expect`s); `/route open|wait` (the
    default scope and `/wait --event-count` cover the reads; `/route wait` also checks the relays
    asked, and a subscription object does not expose its relay requests); `/relay sent` (a
    subscription's events carry no `occurrences`). None is removed in this change.
  - Not checked by `subscribe.txt`: NIP-40 expiry of a held event, an `ids` filter keeping a
    replaced event, and a read of `eose` false before the relay answers (the first print is
    timing-dependent, so no line asserts it).
- A66. **Catching up is fava's answer (2026-10-28).** Under "The REPL as a model of fava's API"
  (Requested), the hand walk of `requests()` and each request's `progress` moved into fava as
  `Subscription::eose() -> Live<Eose>` ([fava-subscriptions](subscriptions.md) A35, [fava](fava.md)
  A23). Shared `e2e-repl` deletes `wait_for_eose` and the subscription object's own fold;
  `wait_for_events` waits on `eose()` and the event predicate, and fails with
  `<relay> closed the query: <message>` on `Eose::Closed`. The object's `eose` field stays a
  `bool` (`Received`), so the scripts' `/expect $sub.eose == true` lines are unchanged. Per-relay
  displays (`/relay`, the explorer's `/route` replies, `event-samples`' per-relay outcome) still
  read `requests()`, since they show each relay.

## Design

An e2e app is a small runnable program that uses fava2's public API exactly as an app would
(A8), against real relays, to do something a person can see. It is three things at once: a way
to try a fava2 feature as a user, an end-to-end test that the feature works, and a program an
agent runs to debug fava2 without mocks. Its main measure is developer experience: ceremony,
boilerplate, awkward conversions, or anything the app must own that fava2 should, is a fava2
defect fixed in fava2, never worked around in the app. The same holds for an app that has to
narrow what a feature allows, or carry state (such as the current account) fava2 already has.

### The apps

The proposed `nip19` REPL is defined in A42–A47 and its consumer README. It is not one of the
implemented apps listed below.

| App (`examples/e2e/`) | What it proves |
| --- | --- |
| `account` | Key generation, signer attachment, named-account signing through the shared `/event sign`, publication of the signed event object, explicit-relay readback, and one retained subscription that follows current-account switches. |
| `publication-progress` | Unsigned fixed/routed publication input, live signing and relay progress, exact answers, runtime signing errors and cancellation (A29). |
| `replaceable-update` | Building follow/unfollow edits from a selected record and publishing the unchanged edit after an intervening replacement, without hidden rebasing. |
| `relay-query-routing-explorer` | NIP-11, signed relay readback, live author/follow inputs, incremental fava-router-outbox/fava-router-fallback routing configured with `/router` (A65), and scope and subscription objects (A63). |
| `event-builder` | Building, editing, signing, validating and inspecting several events with several accounts, with no relay (A37, A53 to A57). |

Each is package `fava2-<app>`, belongs to the Cargo workspace and has Bazel targets (A1).
Its README describes the actual commands and checked scenario.

The desired NIP-29, interactive AUTH and group-dependent composed-feed examples require absent
product implementations (A27, A30, A33). Their requirements remain in [Protocols](protocols.md), [Authentication](authentication.md)
and this spec's Requested section.

### The shared REPL

`examples/crates/e2e-repl` is the command engine (A10). Interactive input and scripts use the
same command grammar, variables and assertions:

```text
$bob = /key generate
$known = /account add-signer $bob.private_key
/expect $known.pubkey == $bob.public_key
$event1 = /event new
$event1.kind = 1
/event sign $event1 $known
/event validate $event1
```

Its input language is one grammar (A11): JSON objects and arrays are arguments, a quoted string
interpolates `${name.field}`, and an unclosed string or container, or a trailing `\`, continues
the statement onto the next line. The engine owns parsing, prompting,
JSON output, references and edits, and bounded
signal-driven waits. Each app mounts the shared command modules it needs (key, account, event)
beside its own clap command enum and calls `e2e_repl::run`.
Session construction creates fava within Tokio, using a required event cache and the normal
assembled owners. Reads and publishing go through `Fava::default()` or `Fava::scoped(scope)`.

### Running an app

`examples/crates/e2e-support/live/run-supervised.py` starts a fixture profile, supplies its
bound relay URLs through `FAVA_E2E_*`, runs the app and tears down the fixture processes.
The ordinary profile serves account, replacement and query/routing readback; the publication
profile supplies accepting/refusing destinations for live publication progress.
The support package retains its own fixture checks separately.

Each checked script runs the same binary a person uses. An app opens its REPL on a terminal with
`tools/cargow run -p fava2-<app>` (without relay fixtures: the `$env.FAVA_E2E_*` URLs are unset).
To use the fixture relays, a person runs the binary under the launcher, for example
`FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- tools/cargow run -p fava2-<app>`
(profile `publication-progress` for that app), with the script on standard input to replay it.
Automated Cargo/Bazel runners fail if a command fails or
script execution stops early. Prepared fixture executables and the canonical gate commands
are described in [Testing](../testing.md).

Waiting commands test the record level they need, including observed relay attribution for
readback.

### Public API coverage

The four app READMEs state which current public APIs their scenarios exercise. Full meaningful
coverage of each owner's public surface remains the product goal. Coverage follows the current scoped/default surface,
with public owner handles for their own operations.
