# End-to-end apps

The runnable apps under `examples/` that use fava2 the way an app does: to prove a feature works
against real relays, to show where fava2's developer experience is poor, and to give a person or
an agent a real program to try fava2 with. How the build and test gates run them is in
[Verification](verification.md); the rules every area shares are in [Product](product.md). What
each app exercises is specified in its own area: [fava-signer](signer.md),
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
- An iOS app: "make an ios app that showcases that things work" (2026-11-06, Claude Code session;
  exact id and UTC time unavailable). *Adjacent*: it is an e2e app in `examples/fava-showcase`,
  held to the same rules (no ceremony, no workaround, fix fava2 instead); its design is in
  [Swift bindings](swift-bindings.md).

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
was an agent's; the user directed that it be implemented. Its flow, which A37 and the 2026-10-27
object assumptions realized (replaced on 2026-10-28 by A67 to A74):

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
when the event becomes invalid. Its signing section is in [fava-signer](signer.md).

> Keep master’s error capture and /expect; apply it to the shared executor (Recommended)

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The
user's answer to the question whether the merged result keeps the plan's `/expect-failure` or
master's `$err = /command` with `/expect $err.error == true`. It removes the plan's
`/expect-failure` and applies A48 to A51 to commands, and then to the field edits, which were
deleted on 2026-10-28 (A11, A49).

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
successful assignment showed and yielded the value assigned. The field edits were deleted on
2026-10-28 (A11); a bare by-value call such as `$e.kind(1)` prints its result (A69).

> Use shared command modules, as recorded on master (Recommended)

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The
user's answer to whether the plan's app-owned `/event` and `/sign` follow the shared-command
ruling in A52. They are shared `e2e-repl` modules that `fava2-event-builder` mounts (A37); under A72 they are the bindings of `fava_event_builder` and `fava`.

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
alias, makes the account optional and adds `/event validate`. Under A73 signing is `Scoped::sign` and validating `Event::verify`.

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

> yes: Nip19::encode_event(&event, relays) -- Nip19::encode_event determines whether to use nevent1 or naddr1 (3xxxx kind), hence the name instead of Nip19::nevent()

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact time unavailable.
Answers an agent who showed that encoding an event as `nevent`/`naddr` in this REPL meant copying
its fields into `Nip19::Nevent { id, relays, author, kind }` by hand. It is a `fava-nip19` change
([fava-nip19](nip19.md) A7), and the REPL's way to encode an event (A93).

> yes, add encode_pubkey

2026-10-28, same session; exact time unavailable. Answers an agent's proposal of
`Nip19::encode_pubkey(&bob, relays)`, `npub1…` when `relays` is empty and `nprofile1…` otherwise
([fava-nip19](nip19.md) A8). It is the REPL's way to encode a key with or without hints (A93).

> sure

2026-10-28, same session; exact time unavailable. Answers an agent who showed that `Nprofile`,
`Nevent` and `Naddr` could not be written from loose fields (the original request's `/encode $bob
nprofile` with relay hints) and offered: "Struct-literal syntax in the REPL, so
`Nip19::Nprofile { public_key: $bob, relays: ["wss://a"] }` works … matches Rust exactly and works
for any struct or enum variant". It is a grammar change (A11, A93).

### Relay pool inspection

> we also need a way to see the state of the relay pool and inspect that kind of stuff

2026-10-28, current conversation; exact session and UTC message time unavailable. Answered by `/relay` on master, by `$fava.pool()` under A74.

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
spellings are therefore illustrative; A74 records the shape designed on 2026-10-28.

> yes, exclusive_relays should clear on_relays, the "only ask relays A, B, C but also accept events from relays A, B, C, D" is YAGNI, we can drop that support

> add getters, clean the repl

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; *adjacent*
([fava-scope](scope.md) A22, A23). The first answers that `/scope new`'s "only this relay" no longer
needs `on_relays([])`; the second answers that `fava::Scope` had no getters, so the REPL kept its
own copy of what `/scope new` was given. A scope prints from its getters and the REPL keeps no copy (A74).

### The REPL as a model of fava's API

> we are doing this exercise also to model what the fava crates dsl should look like; so whatever is unconfortable here is feedback to improve the fava crates

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact UTC message time
unavailable. Said while reshaping the REPL's objects to expose fava's public methods one to one.
Told that every app walked a subscription's relay requests by hand to learn whether it had caught
up, the user approved making it a fava change. Answered by A66; it also governs the object-shaped
REPL below (A67 to A77).

> I'm more and more inclined to think that a single eose() is not justified, as it masks things that shouldn't be masked

2026-11-02, Claude Code session (exact id and UTC time unavailable). This changes the approval
above: the rolled-up `eose()` is removed and the REPL shows what each relay said (A66).

> no more questions; any gaps solve them and implement, cleanly and completely and comprehensively ... don't let bikeshedding creep in, use common sense

2026-11-02, same session.

### Ending a held subscription

> I think subscriptions need a close() to be explicit, so that a demand on a subscription can close at any point, even if the thing is still refed in memory

2026-10-28 12:58, Claude Code session `4ed5a496-1d85-48f1-9b3e-c63d68aac70a`. An agent then
asked what close ends: (a) only the relay REQs, the subscription still reporting matching events
that reach the event cache by other means, or (b) everything: REQs released, events stopped, no
requests left, EOSE reading closed.

> I think we should have a close() for option a and a stop() for option b

2026-10-28 13:00, same session. This changes A75 item 3, which had answered the user's
`$sub1.close()` sketch with `drop`. The REPL binds both (A69).

### The object-shaped REPL

The messages below are from 2026-10-28, Claude Code session
`db811207-3f40-4f03-ae87-698c2e5b1d16`, in this order; exact UTC message times are unavailable.

> for the repl, can we do some stuff that has a different dsl interface? for example we have stuff like `/close` to close a subscription; couldn't we have stuff that is more like
>
> $sub1 = subscribe \<filters>
> $sub1.wait_until_eose(500) // waits until eose for up to 500 milliseconds
> $sub1.close() // closes the subscription
>
> I don't know, something more like the methods that fava internal structs expose?

> how close could we get to making this repl basically like a runtime interpreted version of what actual fava code looks like? so for example we could have code like
>
> let eb = EventBuilder::reply(some_event)

The user then said the exercise models fava's own DSL (quoted under "The REPL as a model of fava's
API", above): what is uncomfortable in the REPL is feedback to improve the fava crates.

> yes, I like that, slash-commands are repl stuff, /expect, /inspect, etc
>
> Type::function() stuff could perhaps we could have like "modules" that make dsl available in the repl or something, for example in the repl I could do
>
> use fava_event_builder::EventBuilder
>
> which would make it possible to do
>
> $eb = EventBuilder::new()...
>
> and $eb would be a normal event builder object?

An agent had proposed keeping `/` for the REPL's own commands and writing fava's operations as
Rust calls: `Type::function(..)` for associated functions and `$value.method(..)` for methods.

> yes, $fava as the only prebound name is ok

An agent had proposed that the app's `Fava` be the one name a session starts with.

> yes, remove field edits -- do we need to do the assignment on each change or can we do `$d.kind(1); $d.tag_pubkey($alice)` without the `$d = ` on each line? will the repl work with chaining like `$d.kind(1).tag_pubkey($alice)` ?

An agent had proposed deleting the field edits (`$d.kind = 1`, `$d.tags << $alice`) in favour of
fava's methods. It then explained that `EventBuilder`'s methods take the builder by value and
return a new one, as Rust builders do: chaining works, and a bare `$d.kind(1)` prints the new
builder and leaves `$d` unchanged, with a hint that the result was not bound. The user answered:

> yes, switch interfaces to whatever is rust-idiomatic

> yes, I like it! (app helpers become modules)

An agent had proposed that an app's own helpers (`/seed`, `/query open`) become a module the app
mounts: `use relay_query_routing_explorer::seed`, then `seed(...)`.

> yes, we don't need to make it super verbose on the repl

An agent had proposed that an argument convert to the parameter's Rust type: `"wss://a"` to a
`RelayUrl`, hex, `npub` or an account to a `PublicKey`, NIP-01 JSON to a `FilterSnapshot`.

> let's park this rune experiment for now, let's stay with the exploration we were doing before

An agent had built a prototype of the REPL on the Rune scripting language. The design extends the
REPL's own `winnow` grammar instead (A11).

> can't we remove /expect, /wait and that stuff in favor of a repl module so it would be
> expect(....) ? wouldn't that be cleaner? I might be wrong

An agent explained that a plain function cannot work (`wait` must evaluate its condition again on
every change of a live value, and an assertion must see both sides of a comparison) and proposed
Rust-style macros: `assert_eq!($sub.event_count, 2)`, `assert_ne!($me.pubkey, $bob.public_key)`,
`assert!($e.verify().is_ok())`, `wait!($sub.event_count == 2)` and `help!(EventBuilder)`.

> what do you recommend?

The agent recommended macros, with the shape above: `name!(..)` takes its arguments as
unevaluated expressions, the macros are always available as Rust's standard macros
are, `assert_eq!`, `assert_ne!` and `assert!` follow Rust's names, `wait!` and `help!` are
REPL-only, a `!` call is never a fava method, and the slash built-ins are removed from the new
language entirely.

> ok, cool

This changes "slash-commands are repl stuff, /expect, /inspect, etc" above: the REPL's own
operations are macros (A11, A67, A71).

> 2. editing an event's public fields; let's keep that to event builder; let's just make it possible for event builder to set any field, including id, sig, etc, so I can do:
> $event = EventBuilder::from({ id: 'invalid-id', kind: 1 }).finalize(<pubkey>) -- since id is already set we skip it instead of computing the right id?
> $event.verify() // would be false
>
> we should also make it possible for event builder to start from an existing event like:
>
> $event1 = <some way in which I get an event that came from a subscription>
> $event2 = EventBuilder::from($event1).add_tag(["new-tag"]).finalize(<mypubkey>) --- ::from() here would get the event1's data, null id, sig, pubkey, and created_at, the rest stays the same; the finalized version would be a copy of the original event, adding the "new-tag" tag, etc

2026-10-28, same session. This answers A78's question on assigning an event's public fields: no
assignment; the event builder sets every field ([fava-event-builder](event-builder.md) A16 to
A21).

### The terminal front end

> I want the e2e repl to be able to render things that might change, like for example maybe a command that renders something that shows an animation and changes with state, kinda like a widget -- is that possible?

> I want option 2, but not done in a shitty hacky way; can't we use a TUI renderer ala ratatui? yes, refactoring the current e2e app harness is allowed

> inline and option A

2026-10-28, Claude Code session `2fdb8c24-2155-469d-bee7-e26d60d8f42e`; exact UTC message times
unavailable. The first asks for a REPL that can show output that changes. The second chooses an
agent's second option (the REPL's terminal drawn by a TUI library) and allows refactoring the
harness. The third chooses an inline viewport (under the shell's scrollback, not the alternate
screen) and the agent's option A. A84 is the front end; A85 is the widgets.

### Live widgets

> I do want each command writing its own drawing code.

> keyboard is enough

Same session; exact UTC message times unavailable. The first is said of the commands of the
language then current; in the object-shaped REPL, the binding of the value's type owns its
drawing. The second answers how a person acts on a widget: retrying a relay, stopping delivery.
The user then set the layout: live widgets sit between the REPL's output and its input, and when
one completes it prints a one-line summary into the output at that moment, which then scrolls
with the rest, "that way it doesn't look like the live widget's are jumping around".

> I like proposal A the most

Said of an agent's drawings of the publication widget: proposal A is a card with a status badge,
the event, a row per relay and a progress bar. The user agreed that on a stopped publication a
relay that never answered reads `not sent · stopped`, and the progress line
`N of M relays answered · stopped`.

> go with /show and /hide

(Changed on 2026-11-06 by "Hiding a widget" below: `/show` is deleted and `/hide` removes.)

> no, I like /show and /hide better than show!

The first answers how a finished widget comes back and goes away. The second answers an agent
who, under the macros ruling (A71), proposed `show!`. A slash line is an instruction to the
terminal's screen, never part of the language: a script rejects it, and nothing else uses a
slash. `/show $p` brings a finished widget back, live, until it is hidden; `/hide $p` removes it
and prints its summary; a widget shown again offers `x hide`; `/show` on a value that never had a
widget is an error. Answered by A85; A121 (below) changed it.

> I want fava-repl's /hide $widget to hide the widget from the status bar entirely
>
> /hide $x = hide it
> /collapse $x = show it and collapse to the status bar
> /expand $x = how it and expand the widget
>
> so /hide completely removes it,
> delete the /show command

**Hiding a widget** (2026-11-06; session id unavailable). The user's "how it" reads "show it".
Answered by A121: `/hide $x` removes the widget from the bar and the body, `/collapse $x` and
`/expand $x` show it as a chip or as a chip with its card, and `/show` does not exist.

> let's do a relay pool as well as a relay-specific view with some more details of the relay?

2026-10-28, same session; exact UTC message time unavailable. Said after an agent offered a
relay-pool card ("a live table of every relay with connected or not, the connection error, and its
open subscriptions") and said it would invent no action beyond what fava already offers.
Answered by A86.

> I want to have a way to choose which widget shows up expanded; initially widgets should show up on the status bar, and only when they are assigned to a variable; if it's not bounded to anything just don't register it as a live widget, below the input

> so the idea would be, when I run a command that produces a widget it should show up in the status bar like with a one liner that shows something useful, for exampel a subscription might show an indicator of its status like eose, receiving events or something like that, I dont know what the status might be, and then maybe the number of events that subscription has received, or for a relay it might be a the status of the relay and it's name, or for a relay pool the number of relays or somethign like htat

> so basically widgets start in this minimized state, side by side, I can press some combination to go down to them to select one of them to expand or to remove from the status bar.

> 1. don't show the var name until it's focused (to save width space) 2. use more indicators, icons, etc; instead of labels like "connected" or "eose" or "events"

2026-10-29, same REPL; exact UTC message times unavailable. The last answers an agent's design,
whose other points the user accepted. Answered by A89.

The relay pool on the status bar (2026-11-03, Claude Code session; exact UTC message time
unavailable):

> do we have any widget that shows relays in the pool? I would like it mounted to it shows in the status bar whatever relays we have in the pool and something like [connected-indicator] x [connecting-indicator] y...." and whatever other states

An agent proposed four connection states on `Relay` and a chip counting relays per state; the user
answered:

> yes, that's good, and update the init.fava to have that defined so it's always showing

Of the resting state, the user asked "so it means "disconnected"?" and answered yes to naming it
`Disconnected`, not `Idle`. Answered by A101; the states are [Relays](relays.md) A51.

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
design. Answered by [routing](routing.md) A29 and, in the REPL, `$outbox_router.add(..)` (A74, A33 of routing; the `outbox()` function it first used is deleted).

### One REPL, with showcases

On 2026-12-10, Pablo asked to open and inspect an existing NIP-29 channel:

> allow me to just do `/chat [channel]` instead of requiring me to join first
>
> I also want a command to view `/info [channel]` which should show me metadata, admins, members, etc


On 2026-11-24, Pablo asked about client-authored commands in a showcase:

> can a fava-repl showcase or something provide/implement its own "commands"

> /chat < -- this command would start a chat such that the prompt becomes `groupid> ` and whatever I type there is sent as a chat message to the group, whenever someone else writes it shows me what was said -- kinda like a mIRC interface basically. I could do /chat stop when I want to stop that thing and I go back to the normal fava repl mode

[Full example](../../.specify/assessments/fava-repl-client-commands/intake.md) and
[proposed design](../../specs/001-fava-repl-client-commands/plan.md).

Pablo added on 2026-11-24:

> let's add a `/help` that shows all registered commands that whatever script has defined

Current Codex conversation. Exact UTC message time unavailable.

> the list-group commands simply shows a json dump? it would be nice if it showed some proper nice colored output, right?

2026-11-24, current Codex conversation. Pablo then shared a screenshot showing a closed group
and a join failure reported as `expected 1, got 0`.

> all commands should show proper correct ouputs instead of json dumps

2026-11-24, current Codex conversation. This followed the NIP-29 showcase's list and join fixes.

> are commands properly following a nice output, with colors, with what the user wants to do in mind, etc? I just tested /help and it doesn't have descriptions (which could be muted text and have the command itself use foreground bright)

2026-11-25, current Codex conversation. The accompanying screenshot showed DigDig's aligned
command names and descriptions.

> where should we put commands that might be helpful for other showcases?

> I'm thinking of a `/profile` command that publishes a kind:0 for example

> ideally with the possibility to use up/down to navigate, or tab/shift+tab through the fields and hitting enter to publish it

> it could also be used as
>
> ```
> > /profile name=my-name some-field=some-value
> ```
>
> which would immediately publish it

2026-11-25, current Codex conversation. Pablo subsequently authorized the
[profile command plan](../../specs/002-fava-repl-profile-command/plan.md) with “make it so”.

> add history preservation and regexp searching across history of the prompt.
>
> * works across sessions
> * up/down allows me to go to the previous/next entry in the history (just like any normal shell/repl prompt)
> * ctrl+r allows me to search for matches -- ideally shows me a list of matches and I can choose which one to use with up/down

2026-11-25, current Codex conversation.

> let's make the /profile command registered as part of the preset that all the showcases use so /profile is available throughout

2026-11-25, current Codex conversation. This replaces the earlier plan's opt-in registration.

> does the idea of having different e2e apps still make sense given how the repl works now?

> couldn't we have the stuff that implements in the repl support for the different things, having its own readme? because the e2e app's point was to:
>
> 1. prove that the thing (i.e. event builder, subscriptions, etc etc) works
> 2. showcase the syntax/DSL/ergonomics of the thing in a small module that contains the specific of that one feature being demonstrated with an accompanying README.md that showcased the beauty of each part in a real-world-ish way
>
> but now maybe we could have the fava-repl's event builder module, which gives the event builder taxonomy to the repl, in a readme for that module doing the same kind of real-world-ish illustration? like I'd imagine the stuff thart makes event builder work in the repl to not be a whole lot of code, to be fairly well organized, in its own directory, with a readme that explains the real world use of event builder?
>
> does this make sense or it's stupid?

> yes, but we don't need to a one-to-one mapping of crates; i.e. replacable-updates is fine as-is

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`, in this order; exact
UTC message times unavailable. Between the second and the third, an agent proposed
`examples/fava-repl/`: one binary mounting every module, with `modules/<name>/{mod.rs,
README.md, scripts/}` (the layout of A113 replaced it). The third accepts it, with showcases that are things an app does rather
than one per crate. This changes the 2026-09-03 direction of a separate app per vertical under
`examples/e2e` (A1, A2). Answered by A87.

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

### A real-time relay traffic scenario

> for the last stuff I was working on, where we do this replacements and whatnot; I would like to have a very simple scenario I can run on the repl that shows this in real time and shows me the all the traffic from/to we are sending to the relays; can we do that?

> of fundamnetal importance is that what I see on the repl is of the eact ordering as it's happening on the wire, and that nothing comes out of order, or is missing -- what would be the best way of doing this?

> I dont want either relay, transport or websocket-transport crates to "buffer" the traffic; they should literally just call a callback with "this was sent/received to/from relay x" -- why are you overcomplicating things?

2026-11-04, Codex session `01a1a6bd-386e-72e0-8bba-2ddb32827aaa`; exact UTC message
times unavailable. The library callback and unmonitored cost constraints are quoted in
[fava-relay and fava-relay-pools](relays.md), Raw traffic callbacks on an existing connection.

> what's tools/demo-relay-traffic??? I wanted just a repl script!

> no, not the existing repl script the entrypoint! a new script for this shit bro

2026-11-04, same session; exact UTC message times unavailable. The user rejected a shell
launcher and asked for a new scenario script, keeping the ordinary REPL entrypoint.

> make it properly, a widget, no bullshit, no hacks, clean up the bullshit you added for no reason

2026-11-04, same session; exact UTC message time unavailable. The traffic display uses the
existing widget lifecycle (A105).

> dump me a fava repl script with a readme explaining it on examples/fava-repl/showcase/<slug>/ where slug is the name that showcases what the thing is / also add a readme on showcase/ that will serve as a list of the scripts with a one-liner of what they are / ideally I'd be able to run scripts with something like cargo run -p fava-repl ./examples/fava-repl/showcase/<slug>/<slug>.fava

2026-11-04; session id and exact UTC time unavailable. Recorded as A106.

On the module scripts (2026-11-04; session id and exact UTC time unavailable), the user wrote:

> shouldn't scripts be .fava instead of .txt ?

> move the module scripts into showcase/ too

Recorded as A107.

An agent proposed that a REPL statement whose value is an unfinished `QueryBuilder` runs it,
so a query needs no `.get()`; the user agreed (2026-11-04; session id and exact UTC time
unavailable):

> sure I guess

Recorded as A108. On the REPL's `occurrences` and `$feed.seen_on` (2026-11-04; session id and
exact UTC time unavailable), the user wrote:

> I dont want the repl to have a ton of extra shit like that

Recorded as A109. On `fixture::seed`, the helper that signs an event and puts it on a relay for the
scripts (2026-11-04; session id and exact UTC time unavailable), the user wrote, changing the
earlier agreement that an app's helpers become a module:

> delete it
>
> if a script wants to create an event in this way it should use a macro like cmd!("....") and inside the command it can use `nak event ....` or any nak command to do whatever it wants

Recorded as A110.

> is there a showcase that shows the req merging when two subs have compatible filters withing the req debounce winidow, and showing how reactive filter works when adding an item to the filter? I want to see that with the traffic visualizer

2026-11-05, Codex session `01a1a6bd-386e-72e0-8bba-2ddb32827aaa`; exact UTC message
time unavailable. The existing traffic scenario demonstrates both through high-level
subscriptions and a shared mutable `Filter` (A105).

### What a method result prints

> if I call .public_key() it should show me the public key... not some npub nor some object!

> that generate should just give me the private key generated.

After an agent said both displays were fava-repl rendering, not the library (which returns a
`PublicKey` and a `LocalSigner`):

> both are wrong; fix them.
>
> what else does the repl try to be so smart at how it renders it?

2026-11-05, Codex session `01a1ac17-b5d9-7880-996c-f7500d458ead`; exact UTC message time
unavailable. These change the 2026-10-27 request quoted in A68 and A41 ("the result should show
me npub: <npub1....> as well as pubkey: <hex-pubkey>") for what a method result prints. Before
the fake outputs were removed, the user added: "before removing those faked outputs, check with
digdig to make sure I didn't specifically ask for them". Recorded as A111.

### A value has only its Rust type's members

Of `$alice_signer.` completing with `.npub`, `.nsec`, `.private_key` and `.public_key` next to the
real `LocalSigner` methods (`public_key(`, `sign(`, `private_key_bytes(`):

> it shouldn't fucking invent a bunch of shit that's not in the fucking signer!

2026-11-06; session id and exact UTC message time unavailable. This changes the "Fields stay"
decision of A111 and, with it, the 2026-10-27 request quoted in A68 and A41. Recorded as A123.

> give me the proposal to clean this up properly
>
> go for it

2026-11-06 09:41 (proposal request) and 10:12 (approval), Codex session
`01a1b02a-dfa0-71b1-b649-32cb138fd5f7`, goal message
`go for it`. An agent proposed one Bazel repository build/run workflow, including REPL and fixture
launches, removing the Cargo wrapper and Cargo-specific fixture discovery; the user approved.
The illustrative Cargo invocation in the earlier showcase request is replaced by this direction.

### Packaged commands

> I do want to be able to call upon packaged fava commands, even when I'm interactign with the repl I might want to do something like

> commands would basically just be like inlining, like if I do

The user's example, which the second quote introduces, as the user wrote it (the first line is
the text of a command file):

```text
"hello $hello, $1"
$hello = "world"
run!("print", "bob")
$hello = "nicer bob"
$full = run!("print", "sam")
```

The last result is `hello nicer bob, sam`. It is an example; A118 spells the interpolation with the
REPL's existing `${..}`. The user also floated, as later
capabilities and not as part of the first one, a `profiles/alice` command that publishes only if
the profile is missing and a `publish` with `count: 10`. In reply to an agent about the variable
names a command leaves in the caller's scope (the agent's words are unavailable), the user wrote:

> yeah, fair enough, the example should have been something more like $__profile_signer or something like that -- that's fine

On 2026-11-08 (session and exact UTC message time unavailable), about the bundled `new-profile`
command, the user wrote:

> delete new-profile

On 2026-11-09 (current Codex conversation; exact UTC message time unavailable), the user wrote:

> add commands for net/{offline,online}.fava so I can do `run!("net/offline")` and later I can do `run!("net/online")`

> Existing REPL has $net.offline() / $net.online().

> This is just command convenience, no new network semantics.

On 2026-11-09 (current Codex conversation; exact UTC message time unavailable), the user wrote:

> let's change alice, bob, carol, etc to call $fava.log_in($xxx_signer)

On building it, the user wrote:

> implement a version in a worktree so we can choose whether its worth it

2026-11-06; session id and exact UTC message times unavailable. The first milestone: A118.

On 2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429` (exact UTC message time
unavailable), after approving intended-relay associations in the shared event cache, the user wrote:

> we should extend the offline-first showcase to make this support visible

### Asking for a value

The user asked for a macro that asks for a variable a script depends on
(2026-11-06; session id and exact UTC message times unavailable):

> add to the repl an `input!("<question>", <optional-options...>)` macro so that things that depend on a variable like examples/fava-repl/showcase/relays-traffic-folding/relays-traffic-folding.fava that needs $relay can do
>
> $relay = $relay || input!("Relay to be used", [ ["Damus relay", "wss://relay.damus.io"], ["Primal relay", "wss://relay.primal.net"] ])
>
> which would show, if $relay variable is not set or provided, the "Relay to be used" as well as the labels of the options for me to choose from and also allowing me to type something else instead

The user then corrected the operator, which changes the first request's `||`:

> I think the operator is actually `??`

`$relay ?? input!(..)` holds. The `||` spelling does not exist.

### A readable related-group list

> the examples/fava-repl/showcase/simple-groups-followed showcase simply shows me a bunch of json dumps instead of showing me a nice list of groups in a widget; I would expect maybe a nice widget like SimpleGroupListWidget or something like that -- as it is right now I have no idea if this works or not tbh

2026-11-09 18:17 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`.
The suggested type name is illustrative. The showcase must make the selected groups and
live changes readable through the existing widget system.

> 71792  fava-repl    299.7
>
> it's killing my ocmputer

2026-11-09 19:34 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`.
The later report concerns CPU use while running the followed-group showcase.

### Self-contained disposable relay commands

> couldn't all this be simplified with a `run!("relays/ordinary")` and commands/relays/ordinary.fava has something like
>
> $ttl = $relay_ttl ?? 180 # some default ttl to avoid leaving zombie relays
> $relay1 = cmd!("<some-command-to-run-the-fixture-relay> --ttl $ttl") // it outputs something like { address: "ws://127.0.0.1:xxxx", pid: xxx }
>
> hook!("on_exit", "pid_cleanup ${relay1.pid}")
>
> `hook!` is a new macro that runs stuff, "on_exit" would run `commands/pid_cleanup` so the relay gets killed on that pid
>
> ----
>
> that way something like this shwocase could be ran with `tools/fava-repl examples/fava-repl/showcase/....`

2026-11-09, Codex session `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable.
The user gave illustrative syntax. After the agent explained that the absolute relay TTL also
expires while the session remains healthy, the user authorized implementation:

> make it so, clean, dont overengineer, simple and properly built

2026-11-09, same conversation.

### Hide the pool where it is defined

> whatever defines $pool should `/hide $pool` so it doesn't show up on the status bar

2026-11-11, Codex session `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable.
Changes A101's earlier choice to keep the pool chip visible from startup.

### Colored showcase narration

> add an `print!` macro that allows a script to print text on the output with colors, that way a showcase can be ran in a much more interactive way explaining what's happening with nice color outputing for like "Here we will start a subscription as Alice and publish as Bob" where Alice and Bob are in a specified color.

2026-11-11, Codex session `01a1caa4-61f8-7211-a585-e2d77603ad76`; exact UTC message time unavailable.
Alice and Bob illustrate colored parts of a sentence; the request does not settle a span syntax.

### Guided close-on-EOSE showcase

> let's use print!() to make this script more explanatory; use `input!("Press enter to continue")` as a way to add interruptions so the user running the showcase sees what's going on; the idea is that we will be able to run the showcase in a way that the shwocase explains what's happening and what the user should pay attention to that demonstrates what we're trying to demonstrate

2026-11-11, Codex session `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable.

### Script display

> no, the // output=true or // input=true or whatever changes exactly and only that one line!

> why does print!() require any special handling? it should behave exactly as any other statement; it just happens to print something to stdout and return an empty value
>
> but yeah, I'm fine with going with everything-off-by-default and comments only to change what's rendered

2026-11-11, current Codex conversation; exact UTC message time and session id unavailable.
After considering script-local defaults set by a macro, the user chose comments only. This
changes the earlier always-visible script narration and automatic script echo/results.

### Presentation cards and explicit live references

> looking at this makes me think that we could have a nice text widget that allows a showcase to render a more professional looking, styled card, with background, padding, more visual hierarchy, what do you think? would that be worthwhile having like a PresentationWidget::new(....) kind of thing on fava-repl?

> can we make the widget render just in place if it's not assigned to anything?

The user's unassigned example:

```text
PresentationWidget::new(.....)
$a = 1
$b = 2
```

The user's assigned example:

```text
$a = 1
$demo = PresentationWidget::new("I'm showing here the value of a which is now ", {text: $a, color: "cyan" })
/show $demo
$a = 2
```

The suggested `/show` does not change the existing `/expand` command (A121). Asked whether the
value should follow its binding, the user answered:

> yeah, follow $a automatically; is that possible without too much machinery?

The agent proposed explicit `ref!($a)` arguments rather than changing eager value semantics.
The user authorized that direction:

> ok, let's make all this happen

2026-11-11, Codex session `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message times unavailable.

### Traffic rows describe messages

The user questioned why `✓ write completed` appeared despite not being socket traffic, then
rejected the successful-write rows:

> that's retarded

2026-11-11, Codex session `01a1b12a-ba9f-7aa2-824b-3905e6213c85`; exact UTC message time unavailable.

### Widget borders

> it's impossible to differentiate which widget is which; add borders around these widgets to make it more visually clear

2026-11-14, current Codex conversation; exact UTC message time and session id unavailable.
The screenshot shows adjacent expanded traffic and presentation widgets blending together.

### NIP-29 iPhone example

> build and run and debug an iphone app that proves this works, run it in the simulator, test it, interact with it via nak. Provision a test relay in like my kind2 server for example. No excuses. $impeccable
>
> I want a full report of everthing that was tested, results of the test, etc.

2026-11-24, current Codex conversation (session identifier unavailable). The example proves
group reads and writes using [Swift bindings](swift-bindings.md) A32.

### Profile widget in `fava-repl`

> how do I retrieve a profile (a kind 0)? say for example I want to show the name of pubkey $alice
>
> is there a widget that displays a profile in fava-repl?
>
> build it

2026-11-25, current conversation (exact UTC message time and session id unavailable).

> great, and once youre done ensure we have some proper and well thought out fava-repl stuff that makes it useful, with showcases, commands, whatever makes sense -- dedicate an agent to review existing fava-repl stuff and digdig stuff to understand the reasoning and how I think about it and have an agent decide the scope of what should be done here

2026-11-30 16:10 UTC, Antigravity session `728f8477-45a2-4260-b006-aa7aebf65cb6`.

### Split-screen showcases, typing animation, and slash-command highlighting

> you know what would be cool? to be able to run a showcase in like a split screen, like imagine if you want to show two things interacting with each other in some way, like alice and bob chatting on a nip29 group and you could have two fava-repl running side by side where the showcase explains at the top what's going on and then there are two fava-repl with the inputs, and maybe a general place where the user can go "next", "next", "next" and things happen

2026-12-02 12:14, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`.

> and if I dont need per-pane scrollback?

2026-12-02 12:19, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`. Answering an agent's cost breakdown of native split-screen versus external multiplexers where per-pane scrollback was a primary trade-off.

> I like the $alice.run() and pane!() idea

2026-12-02 12:41, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`. Answering an agent's proposed script surface for spawning and driving child panes.

> that's a shame because the native one is honestly way cooler

2026-12-02 20:49, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`. Answering an agent comparing a native fullscreen split-screen layout against an external multiplexer; the user chose native fullscreen split-screen.

> let's also add like a typing thing when it runs something

> for example when it runs /connect on alice, it would be cool if the /connect string was "animated" (like typed one character at a time)

> for all commands, obviously, not just /connect

> also, any chance we could color code commands, I like it how some TUIs do it when you type the command like this

> and perhaps when a command will run on bob there could show that the bob panel gets focus a few milliseconds before

2026-12-02 21:17, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`.

> add a bit of a delay after finishing the typing before hitting enter; the animation is too quick. Kinda throughout the animation is too quick; maybe after each command it should also wait like 100ms before hitting enter, another 150ms before doing the next action (whether it is another command in the same pane, moving focus to the next pane). Moving focus should also have its own 100ms delay, otherwise its all too quick

2026-12-02 22:35, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`.

### Kind-0 profiles in bundled people commands and chat transcripts

> also, can we have both alice and bob publish their kind:0 (I thought we already had a run!() kind of thing that created the alice and the bob profiles so they would get a kind:0? if not, we should; I want, in the chat UI for the author to not just be a pubkey, it should be the author's kind:0 (properly implemented, not hacked together)

2026-12-02 22:37, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`.

> alice.fava and bob.fava SHOULD publish their kind:0 -- there shouldnt be a profiles/alice.fava and profiles/bob.fava

2026-12-02 22:48, Antigravity session `26028064-7502-40c7-93c1-d8b3c1eb3f83`. Answering an agent's suggestion to keep profile publication in separate `profiles/alice.fava` and `profiles/bob.fava` commands. Extends the 2026-11-09 request for `alice`, `bob`, and `carol` to log in through `$fava`.

### Dumping the current REPL transcript

> add a fava-repl command /dump [file]
>
> that dumps the current command inputs and outputs (as-is) into the optionally provided file. Should always be available in all showcases and everything else

2026-12-10, Codex session `01a25f42-85f4-72b2-ad7f-62bbe842115d`; exact UTC message time unavailable.

### Jumping through and replaying prompt history

> on fava-repl, on the regexp allow me to select multiple commands and use right to jump-to a match.
>
> for example:
>
> ctrl+r - shows me the list
> I type "nsec" and navigate with up/down to one of the matches
> I press right to jump to that part of the history / "nse" gets cleared from the history regexp. If I press [left] I would go back to "nsec" and to my cursor on the line I had selected
> with nothing in the History regex: input I can use space to toggle items in the history. When I toggle items they show up as toggled on, and on top of the "History regex" it shows me the "added commands". Added commands are positionally correct, i.e. the first item I toggle on shows first, the second shows second, the third one shows third. If I then go and unselect the second one, the third one becomes the third.
>
> once I press enter all the selected commands I chose run in order.
>
> $speckit-plan

2026-12-10 09:41, Codex session `01a25f50-8b7f-7950-819c-55d6ac5022b1`.

### Session labels in prompt history

> I want the history to show next to each line, in muted color, the session the item belongs to

2026-12-10 10:12, Codex session `01a25f50-8b7f-7950-819c-55d6ac5022b1`.

### Visual cues in the history picker

> all the stuff you did has literally zero visual indication thart I can do any of this toggling, left/right navigation; it's very unclear; I don't want a bunch of legends indicating the possible keys; I want proper visual cues that make the flow obvious. Show dont tell.

2026-12-10 10:13, Codex session `01a25f50-8b7f-7950-819c-55d6ac5022b1`.

> including, but not limited to, using colors

2026-12-10 10:14, Codex session `01a25f50-8b7f-7950-819c-55d6ac5022b1`.

> also can't the labels and whatnot be properly indentend so they are aligned?

2026-12-10 10:26, Codex session `01a25f50-8b7f-7950-819c-55d6ac5022b1`.

### Showcase names and selected commands in prompt history

> store and show the showcase (if one was used) that was in that session. When the showcase matches the existing showcase (if there is one), use an accent color for those sessions. Show exclusively the file name like tools/fava-repl -c /dev/null examples/fava-repl/showcase/simple-groups-chat/simple-groups-chat.fava should show "simple-groups-chat"
>
> also, put the selected command list under the history instead of on top.
>
> Never show "unknown session", if there's nothing to say don't say anything.

2026-12-10 10:36, Codex session `01a25f50-8b7f-7950-819c-55d6ac5022b1`. This updates the
placement requested in [Jumping through and replaying prompt history](#jumping-through-and-replaying-prompt-history).

> rename to "Commands" (no "added")

2026-12-10 10:43, Codex session `01a25f50-8b7f-7950-819c-55d6ac5022b1`. This updates the
heading requested in [Jumping through and replaying prompt history](#jumping-through-and-replaying-prompt-history).

## Assumptions

- A154. **Showcase in prompt history (2026-12-10, agent design, extends A151).** The history
  records each interactive session's startup file, when present, as its originating showcase.
  The picker displays the showcase file stem in the session column and includes the session
  stamp when space permits. The session label uses an accent color when the originating and
  current showcase resolve to the same file. A session without a recorded showcase shows only
  its known session information.

- A153. **History picker columns (2026-12-10, agent design, extends A151 and A152).**
  The focus marker, checkbox, command preview, jump chevron, and session label have consistent
  columns. On narrow panes, compact session labels leave room for the command preview.

- A152. **Visual cues for history navigation and selection (2026-12-10, agent design, extends A150).**
  In full history, empty and checked boxes distinguish commands that can be added from commands
  already added. The highlighted regex match has a right chevron. After the jump, a left chevron
  and the saved query mark the return path. Color reinforces the visible states.

- A151. **Prompt history session labels (2026-12-10, agent design, extends A140 and A150).**
  Each pane's history uses a distinct session label based on its UTC start time and a short
  identifier. The coordinator saves the label with each persisted command. The picker shows
  known session information beside each command, using muted text by default. Rows without
  session information have a blank session column. Regex matching and replay use the command text.

- A150. **History navigation and ordered replay (2026-12-10, agent design, extends A140).**
  Right on a highlighted match saves the query and its cursor and reveals the full history at
  the match. Left from that unfiltered view restores the saved query and highlight. The
  example's `nse` refers to its `nsec` query. Space toggles a row when the query is empty.
  Selection follows the history entry, so two occurrences of the same text can be selected
  independently and selections survive a search change. The `Commands` area below the
  history list shows the execution order. Removing the middle of A, B, C leaves A, C with C
  displayed second.
  Adding B again places it last. This interprets the example's “the third one becomes the third”
  as a typo. Enter with selections submits each as an ordinary command in order. With no
  selections, Enter recalls the highlighted entry for editing (A140). Esc or Ctrl-C discards the
  selection and returns to the draft. Replay advances at each ordinary prompt, so a command
  can ask for input or enter a custom mode before replay resumes. Errors and session exit follow
  the same rules as typed commands.

- A149. **Transcript export (2026-12-10, agent design).** `/dump [file]` is a reserved
  command in all `fava-repl` sessions, including custom modes and scripts. It writes plain
  text to the given path, replacing an existing file. Double quotes allow spaces in the path.
  With no path it writes `fava-repl-dump.txt` in the working directory. It captures the current
  run's echoed inputs and printed outputs in display order, across all panes on the terminal.
  It preserves the logical lines before width-dependent wrapping and the session's usual
  echo and output rules, including masked password echoes. It includes printed card headings,
  labels and text. Active widgets remain on screen, and their printed summaries become part of
  the transcript. The terminal confirms the path after the file is written. `/help` lists
  `/dump [file]` under Shared commands, after the client command list (A135).

- A147. **Bundled `alice`/`bob`/`carol` publish kind 0 directly, and `Transcript` resolves
  authors reactively via `fava-profile` and `fava-live` (2026-12-02, agent design; extends A125).**
  `examples/fava-repl/commands/alice.fava`, `bob.fava`, and `carol.fava` each bind `$<name>_signer`
  and `$<name>`, call `$fava.log_in($<name>_signer)`, publish a kind-0 profile via
  `$fava.publish(Profile::new().set_name("<Name>")).start()` bound to `$<name>_profile`, and
  return `$<name>`. No separate `profiles/alice.fava` or `profiles/bob.fava` commands exist.
  `Transcript::new($fava, $messages)` (in `examples/fava-repl/modules/fava/transcript.rs`) takes
  `&Fava` alongside the message `Subscription` and derives a single `fava-live` view over
  `(events, resolved_names)`: distinct authors seen in the subscription each subscribe once via
  `fava.profile(author).start().live()`, caching the `Live` handle per author and pruning handles
  when authors disappear from the subscription. Each message renders `Profile::name_to_show`
  (sanitized to one line with control characters stripped and whitespace collapsed) when present,
  falling back to the shortened hex public key until kind 0 arrives, and updates automatically
  when a kind-0 profile arrives or changes. Stopping or detaching `Transcript` drops the derived
  view together with the chat subscription, tearing down both the message `REQ` and every opened
  kind-0 `REQ`.

- A146. **Animated typing, pacing beats, and slash-command color highlighting in `fava-repl`
  (2026-12-02, agent design).** In interactive split-screen mode, `$pane.run(line)` shifts focus to
  the target pane before typing (`FOCUS_BEAT = 300 ms` when changing panes, `SAME_PANE_BEAT =
  160 ms` between consecutive commands in the same pane), types `line` into the pane's live input
  entry one character at a time (`60 ms` per char, clamped between `20 ms` and `60 ms` with a
  `2400 ms` cap for long lines), pauses before submitting (`SUBMIT_BEAT = 380 ms`), executes the
  command, and pauses again (`SETTLE_BEAT = 350 ms`) before returning to the coordinator. Visual
  animation and focus/settle beats are excluded from the coordinator's 30 s statement deadline via
  `Console::pausing_deadline`, while actual command execution remains bounded by the deadline.
  In both live input and echoed command lines (normal inline mode and split-screen panes), a
  leading `/command` token up to the first whitespace (excluding `//` comments) and its prompt
  highlight in a distinct periwinkle/indigo accent (`Color::Indexed(147)`), keeping arguments in
  ordinary text style.

- A145. **Native fullscreen split-screen showcase mode (`pane!()`, `Pane` handles, and
  `simple-groups-split`) (2026-12-02, agent design).** Calling `pane!(title [, startup_or_options])`
  from a coordinator session spawns an independent `fava-repl` `Engine` task with its own
  bindings, `$fava`, widgets, slash commands, `mode!`, prompt, and exit hooks (nested `pane!`
  inside a child pane is rejected). Options accept a startup `.fava` path string or an object
  `{ startup, init, color, vars }` (`init` defaults to the coordinator's init file or shipped
  `init.fava`, or `null` for none). At a terminal, opening the first pane transitions `Screen` into
  fullscreen alternate-screen mode with the coordinator at the top and child panes side by side
  below, each retaining a bounded tail buffer (`MAX_RECENT_ENTRIES = 200`, tail-clipped with no
  per-pane scrollback; an active `mode!` view such as `Transcript` keeps its own `PageUp`/`PageDown`
  browsing). `Ctrl+O` or `Alt+Left`/`Alt+Right` switches keyboard focus among the coordinator and
  panes; `Alt+Down` enters the focused pane's status bar; `Ctrl+D` closes a focused child pane or
  exits cleanly from the coordinator (closing child panes and running their `on_exit` hooks).
  Without a terminal, child panes run headlessly with `[Title]`-prefixed output forwarded to the
  coordinator. `Pane` exposes `run(line)` (animated typed execution handling slash commands, modes,
  and statements), `eval(code)` (quiet language evaluation bypassing any active mode),
  `set(name, value)`, `get(name)`, `focus()`, `close()`, and the `title` field.
  `examples/fava-repl/showcase/simple-groups-split/` demonstrates Alice and Bob running
  `simple-groups-chat` side by side against one disposable relay (`run!("relays/ordinary")`),
  verified by `//examples/fava-repl:simple_groups_split_terminal`.

- A144. **`fava_napplets` REPL module, `LiveQuery` relay methods, live manifest widget, and
  showcases (2026-11-30, agent design).** `examples/fava-repl/src/query.rs` and `modules/fava/mod.rs`
  bind `LiveQuery::{on_relays, only_on_relays, use_relays, with_session, skip_cache}` (mirroring
  `fava::LiveQuery`) and `AppObject::summary_line` so generic `ValueSubscriptionCard` lists render
  one-line summaries instead of raw JSON. The `fava_napplets` module binds `fava-napplets` 1-to-1
  via `AppObject`: `Fava` extension methods (`napplet`, `napplets`, `napplets_by`,
  `napplet_snapshots`, `napplet_lineage`), `Filter` extension methods (`archetypes`, `intents`,
  `required_capabilities`, `optional_capabilities`), `napplets_filter`, `manifest_filter`,
  `snapshots_of_filter`, `lineage_of_filter`, `NappletKind`, `NappletRef`, `NappletConvention`, and
  `NappletManifest` (with static `NappletManifestCard`). REPL-only helpers provide the NIP-19 CLI
  boundary (`parse_napplet_target` rejecting ambiguous bare 64-hex input and filtering invalid TLV
  relay hints, `parse_capabilities`, `format_capabilities`), live inspection and non-polling
  reactive settlement on an existing subscription (`latest_napplet`, `await_napplet`,
  `await_napplets`), the widget-owned weak `NappletWidget` status-bar chip and card
  (`ends_when_dropped` true), and detached colored cards (`napplet_card`, `napplet_check_card`,
  `napplet_list_card`). Showcases
  include `napplets-resolve` (self-contained NIP-5D + NIP-19 + `fava-blossom` 503->10063 fallback
  E2E walkthrough tested by `//examples/fava-repl:fava_napplets_scripts`) and `napplets-client`
  (interactive terminal napplet explorer with flat slash commands, live status-bar widgets,
  capability checks, and verified Blossom HTML fetch, tested by
  `//examples/fava-repl:napplets_client_terminal`).

- A143. **`fava_blossom` REPL module, live server-list widget, disposable Blossom fixture, and
  showcases (2026-11-30, agent design).** `fixtures/e2e-support/live/run-blossom-server.py`
  provides a zero-dependency Python 3 stdlib loopback BUD-01/BUD-02 server (`127.0.0.1:0`) with
  `--start --ttl <secs>` detached daemon startup (printing `{"address", "pid"}` and closing
  caller stdio pipes) plus deterministic fault flags (`--require-auth-get`, `--require-auth-list`,
  `--corrupt-get`, `--status-get <code>`). The `fava_blossom` module in `examples/fava-repl` binds
  the `fava-blossom` public surface 1-to-1 via `AppObject` (no new `Native` variants; `Named::Value`
  in `module.rs` supports unit enum variants such as `AuthAction::List`): `Fava` extension methods
  (`blossom_servers`, `blossom_upload`, `blossom_download`, `blossom_list`, `blossom_delete`),
  `auth_event`, `ServerUrl`, `BlobHash`, `BlossomUrl`, `ServerList`, `AuthAction`, `UploadSource`,
  `UploadBuilder`, `DownloadBuilder`, `DownloadStream`, `DownloadChunk`, `ListBuilder`,
  `DeleteBuilder`, `BlobDescriptor`, `Bytes`, and `CancellationToken`, plus clearly marked
  `REPL only:` helpers (`blob_card`, `blob_list_card`, `server_list_card`, `download_to_file`).
  `Fava::blossom_servers(author)` attaches a per-instance `LiveServerListCard` holding only a
  `Weak<Live<Option<ServerList>>>` (`ends_when_dropped` true) with status-bar chip (`◌ <short npub>`
  waiting -> `● <host> +N` or `● 0 servers` loaded) and expanded card listing numbered server URLs
  (`#1 primary`) with `d drop` and `x hide`; static `ServerList` values share `ServerListCard`.
  Bundled commands add `blossom` (interactive server picker) and `blossom/server` (starts a
  TTL-owned disposable Blossom server and registers `hook!("on_exit", "pid_cleanup", pid)`).
  Showcases include `blossom-media` (self-contained BUD-01/02/03 E2E script tested by
  `//examples/fava-repl:fava_blossom_scripts`) and `blossom-client` (interactive terminal Blossom
  client with eight flat slash commands, live status-bar server list, colored cards with zero JSON
  dumps, tested by `//examples/fava-repl:blossom_client_terminal`).

- A142. **Profile display widget and full `Profile` bindings in `fava-repl` (2026-11-25, agent
  design).** `LiveView` carries an optional per-instance widget (`with_widget`) checked by
  `Engine::widget_type` before falling back to the current value's type name, so a live view whose
  initial snapshot is `null` mounts its widget immediately. `Fava::profile(key)` wraps the
  `fava-profile` `Live<Option<Profile>>` in an `Arc` and attaches a per-instance `LiveProfileCard`
  holding only `key` and a `Weak<Live<Option<Profile>>>`. `LiveProfileCard::kept` seeds a last-seen
  profile and returns a weak `LiveView` emitting `ProfileFrame { key, profile, dropped }`, so
  dropping the bound variable drops the underlying kind-0 subscription immediately, closes the
  relay `REQ`, wakes the screen via `fava-live` channel closure, and writes a concise scrollback
  summary. `LiveProfileCard::ends_when_dropped` is `true`, so an unbound `$fava.profile($alice)`
  prints the dropped hint and closes immediately. Static `Profile` values (from `$p.snapshot()`,
  `profile_for_edit`, `Profile::new()`, or `Profile::from($event)`) render through `ProfileCard`
  registered on `TypeBinding::new("Profile", ...)` using the same card layout (`ends_when_dropped`
  false, `done` false, no change cursors). The `fava_profile` module binds the full public
  `fava-profile` surface (`new`, `from`, `name_to_show`, `name`, `display_name`, `about`,
  `picture`, `banner`, `website`, `nip05`, `lud16`, `get`, `set_name`, `set_display_name`,
  `set_about`, `set_picture`, `set_banner`, `set_website`, `set_nip05`, `set_lud16`, `set`), the
  `fava-event-builder` `EventBuilderExt` setters (`pubkey`, `created_at`), `profile_for_edit`, and the
  REPL-only `set_fields` helper.
  The status-bar chip shows `◌ <short npub>` (amber) while waiting and `● <sanitized truncated name
  or short npub or "profile">` (green) when loaded; the expanded card shows the status badge,
  primary name with distinct `@<name>`, right-aligned `nip05` or short `npub`, wrapped `about` bio,
  present NIP fields, sorted extra custom JSON keys read through `Profile::get(key)` so tags win
  consistently with `fava-profile`, and `npub`/`pubkey` when known.

- A141. **Shared terminal preset (2026-11-25, agent design).** The interactive `fava-repl`
  launcher loads the bundled showcase preset before running init or showcase statements. It
  registers `/profile` for `/help` and invocation at the normal prompt. A later startup file
  registers additional aliases and keeps the existing duplicate-name error. An alias registered
  by a failed startup file is discarded. Init files still run with their usual setup semantics.
  The group chat showcase sets its app router to the relay selected with `/connect`, so profile
  reads and publications can use that relay. Its NIP-29 operations keep their explicit relay scope.

- A140. **Persistent prompt history (2026-11-25, agent design).** Interactive REPL
  statements are appended to the user's state file as complete entries. Up/Down recall
  previous and next entries, including across sessions. Ctrl+R opens a regex search with
  newest results first. Up/Down move through the results, Enter with no added commands loads
  the highlighted entry into the editor, and Esc or Ctrl-C returns to the prior draft. Form
  inputs, prompt answers, literal chat messages, and parsed statements marked `input=false`
  stay out of the state file.

- A139. **Shared profile command (2026-11-25, approved plan).** The preset owns its
  registration and resolves the handler relative to its own bundled source. The alias uses
  the current `$fava` account and routes. Without an account it reports the sign-in requirement.
  It accepts an ordered terminal form or named inline fields as patches for the same workflow. The form
  edits Name and Bio, submits with Enter, and publishes nothing on cancel or when unchanged.
  `fava-profile` owns the draft and the existing publication service owns delivery.
  When routing finishes with zero publish destinations, the publication card reports
  `no relay selected` as a failure.

- A138. **Client command descriptions (2026-11-25, agent design).** `command!` accepts
  optional description text as its third argument. The description belongs to the same
  registration as the handler. `/help` aligns bright command names with muted descriptions.
  An entry without a description still shows its name.

- A137. **NIP-29 client command output (2026-11-24, agent design).** Each showcase command
  presents its result, state change, or actionable error as terminal text, a card, or a prompt.
  A management command confirms success after the relay accepts the request. The showcase's
  handlers own their output. Explicit evaluation of standalone REPL expressions still shows
  the corresponding values.

- A136. **Hosted group discovery output (2026-11-24, agent design).** The showcase's
  `/list-groups` presents a colored snapshot of the discovery started by `/connect`, with
  names, IDs and access status. A refused management request surfaces the relay's reply and
  leaves the selected group as it was.

- A135. **Client command help (2026-11-24, agent design).** At the normal terminal prompt,
  `/help` lists every alias the loaded client registered, alphabetically, and says when there
  are none. The REPL reserves the name. Literal mode still uses its declared exit line to
  return to the normal prompt and its commands.

- A134. **A startup showcase can define a terminal client (2026-11-24, approved design).**
  `command!("name", "handler.fava")` registers a terminal verb with a handler relative to
  its declaring script. The alias belongs to that client session. Shared names, including
  `event`, stay reserved (A52). A slash invocation passes literal words and typed variables
  through the same script executor as `run!`, with the same positional values and ownership.
  Slash input remains a terminal operation.

  A handler can enter one `mode!` with a prompt, a script that receives literal lines, captured
  arguments, an attached live view and an exit line. The screen redraws the view while retaining
  draft and cursor. Raw input excludes ordinary expression continuation, history, completion
  and widget actions. Leaving the mode restores the normal prompt and disposes its view.
  `Transcript::new` takes an event subscription, displays its live events and stops it when the
  view is disposed. The showcase applies group protocol behavior through `fava-simple-groups`.

- A133. **The screen frames expanded widgets (2026-11-14, agent design).** Each expanded
  widget has a visible border titled with its bound variable name; the focused widget's border
  is brighter. The screen owns the frame and includes its two rows and columns in layout;
  widget renderers receive the inner area. Existing clipping and newest-first allocation remain.

- A132. **Traffic capture omits successful-write notifications (2026-11-11, reviewed agent
  design).** `TrafficLog` records sending attempts, received message text and send-failure
  diagnostics. `Traffic::Sent` is ignored before history insertion, sequence allocation or
  change notification, so it contributes no row or count. The transport's completion callback
  contract is unchanged. The close-on-EOSE showcase has four Bob rows per relay—`REQ`, `EVENT`,
  `EOSE`, `CLOSE`—and a fifth row on relay A for Alice's later live event.

- A131. **Presentation cards are ordinary values with explicit binding references (2026-11-11,
  reviewed agent design).** `PresentationWidget::new(parts...)` accepts the same text and
  `{text: value, color: "cyan"}` parts as `print!`. The first line is a bold heading; the
  shared card palette, padding and wrapping supply the visual hierarchy. No new formatting
  fields are introduced. The generic function declaration repeats its last borrowed parameter
  for the constructor's zero or more parts; fixed-arity functions retain their semantics.

  Ordinary parts capture text/scalar values immediately. `ref!($a)` or `ref!($item.field)`
  captures an existing variable path before eager evaluation and follows later rebindings.
  It does not reevaluate arbitrary expressions or calls. References keep the binding store
  weakly; the store owns one shared mutation revision and publishes it after releasing its
  storage lock. A reference also watches native live values along its own field path, without
  scanning unrelated bindings. Presentation text resolves supported scalar values explicitly;
  references to other presentation objects or references are errors, not recursive formatting.

  An unassigned presentation value with selected output renders one detached styled snapshot
  in the transcript before later statements. The queued snapshot owns only resolved text and
  styles, with no widget ID, status chip, watcher or reference. Script statements still select
  their own output through A130; construction has no printing side effect. Assigned values use
  the existing widget controls and survive when static. Their display view resolves text on
  data wakes and caches a detached card for drawing, so animation frames do not reread bindings.
  The inline and retained forms use the same renderer. Unavailable live paths use the ordinary
  error text and color. Hidden and forgotten widgets cancel their pending follower; showing a
  hidden widget reads it again and resumes following. A view with no change cursors is static,
  rather than completed, and starts no background task.

  The close-on-EOSE showcase starts with an inline introduction, then uses one retained guide
  whose phase/detail bindings and live subscription count update through explicit references.
  Existing presentation controls keep its explanation and the active traffic card readable at
  80×24. Relay TTL, exit cleanup, wire assertions, human input gates and per-statement display
  selection remain in effect.

- A130. **Script display belongs to each statement (2026-11-11, agent design).** Script
  statements default to `input=false output=false`; interactive statements default to
  `input=true output=true`. A trailing `// input=true output=true` comment overrides the
  named flags for that statement alone; either flag may be omitted or set to `false`.
  Flags are exact whitespace-separated tokens and may appear beside ordinary comment text.
  The comment follows the final line of a multiline statement and is omitted from source echo.
  `input` controls echoing its source as `> source`, and `output` controls its text, value
  and widget rendering. Evaluation, variable ownership and returned values are unchanged.
  The parser stores the flags beside the statement, and execution resolves them against its
  input origin before rendering. There is no mutable display setting.

  The same rule applies to init files, direct files, standard-input scripts and command files.
  Each statement inside `run!` uses its own flags independently of the caller's flags; the
  caller's flags govern its call's source and returned-value display. Terminal startup files
  run through the script runner before the first interactive prompt, with live rendering
  available, and do not enter interactive recall history. A failing statement still stops the
  file and reports the existing diagnostic. This replaces the display choices in A12, A14,
  A25, A100, A106, A118 and A128.

- A129. **Close-on-EOSE is a guided showcase (2026-11-11, agent design; presentation updated by
  A131).** Presentation cards introduce each phase and explain the existing traffic cards.
  `input!` pauses before
  setup, before Bob's subscription starts, on each relay's completed Bob traffic, and
  after Alice's later live event. Only the card being discussed is expanded, so its traffic
  and the prompt fit in an ordinary terminal. `$keeper` is Alice's ordinary subscription, whose requests
  stay open; `$once` is Bob's `close_on_eose` subscription, which retains its received notes
  after its requests end. Each card-observation prompt repeats its cue so it stays visible
  when the cards leave little output space. The first pause precedes relay startup; the relay owners retain
  their existing absolute TTL. Headless wire regression omits the interactive pauses and
  card instructions, and retains narration and all wire assertions. Real terminal execution
  proves the pauses themselves. Prompt-only `input!` accepts a submitted empty line as empty
  text; cancellation/EOF still fails, and input with options still rejects an empty answer.
  Its input statements leave returned text unselected through A130. Waiting for a human answer
  uses the console's existing password-wait
  accounting, so it does not consume the statement's 30 seconds of execution time. Fixture
  owners still expire at their independent absolute TTL.

- A128. **`print!` narrates through the existing console (2026-11-11, agent design).** A statement
  takes zero or more text expressions or `{text: <text>, color: <text>}` objects, concatenates their
  text without added spaces and appends one newline. Ordinary string interpolation applies.
  `print!()` prints a blank line. Colors reuse ratatui's color parser: names, `#RRGGBB` and indexed
  colors written as text. A malformed part or unknown color fails the statement before its text is
  printed. `print!` has no expression value and cannot be bound or chained.

  The engine sends styled text through the same `Console` channel that already owns output (A84),
  and returns no result. The terminal screen renders those spans, preserving colors across line
  breaks. Script input without the terminal screen emits the same narration as plain text. Running
  a showcase file at a terminal shows its colors; stdin-redirection script mode emits plain text.
  Statement display follows A130. This presentation behavior belongs entirely to `fava-repl`.

- A127. **Commands compose disposable relay ownership with session cleanup (2026-11-09).**
  `run!("relays/ordinary")` starts one ordinary relay and returns `{address, pid}` after the
  actual listening address is known. `e2e-support` owns its child, temporary configuration and
  database, termination and absolute TTL. Its existing launcher supplies the same readiness
  and cleanup path for a standalone relay and supervised app fixtures. The returned PID names
  this owner. `$relay_ttl ?? 180` selects seconds of absolute lifetime, including startup and
  an active REPL session; it bounds relay lifetime even after abrupt REPL death.

  `hook!("on_exit", "pid_cleanup", $relay.pid)` uses the existing `run!` command grammar and
  captures the command name and native positional values at registration. Registrations append
  across nested command calls. Returning from a command does not run them. On actual session
  shutdown, the REPL attempts each registered command once while its engine and command services
  still exist. Cleanup errors are reported and do not replace the original exit status or prevent
  later cleanups. EOF, noninteractive script/init failure and running-statement Ctrl-C take this shutdown path;
  a failed interactive statement keeps the session alive, and prompt Ctrl-C still clears input.
  Only `on_exit` is supported. Hooks do not run after SIGKILL.

  The normal `fava-repl` target declares the relay and support scripts as runfiles; its launcher
  resolves them for commands. `tools/fava-repl` builds and executes this target in the caller's
  directory. The close-on-EOSE showcase starts its two ordinary relays itself, with no fixture
  profile or injected addresses. This replaces A112's launch mechanism and A124's outer fixture
  invocation for this showcase.

- A126. **Related-group list widget (2026-11-09, reviewed implementation design).**
  `SimpleGroupListWidget::new($list)` borrows an existing started native query of
  `(PublicKey, SimpleGroup, Option<SimpleGroupMetadata>)`. Its presentation adapter retains
  that same native handle; it starts no additional query. The module owns its binding and
  card through the existing `Widget` interface. The screen keeps a weak presentation holder,
  as for `ValueSubscription`, so rendering does not extend the native query's lifetime.

  The presentation holder obtains its native row and request live views once. Grouped rows
  and per-request progress and connection facts are native live derivations reused by height,
  chip and drawing reads until their inputs change. Redrawing does not reconstruct the query's
  request graph. The holder owns these views; the weak screen state and its change cursors do
  not keep the native operation alive after the final real holder is released.
  Mounting or a data wake refreshes a detached presentation frame. Height, chip, drawing and
  navigation consume that frame; animation redraws reuse it under A85's existing read-on-change
  rule.
  The card's height counts its logical rows instead of constructing a styled body for layout.

  The card groups rows by the full immutable handle, including the relay collection, and
  shows available metadata names, the group ID, actual selected hosts and distinct contributing
  people. Missing metadata leaves the group visible with its ID and a metadata-unavailable
  label. Group and person counts summarize this view. Grouping changes presentation only:
  native relationship rows retain each person and handle, and the OR selection is unchanged.
  A common relationship row does not say which selector matched; the card invents no reason
  badges or extra protocol facts.

  Native row changes, request membership, request progress and relay connection changes wake
  the card. Its status describes those observed requests: waiting, answered, closed or no
  active requests. It distinguishes zero current groups from unavailable metadata and pending
  responses. EOSE of visible requests does not claim all upstream discovery is complete or
  that no groups exist outside the searched hosts; nested discovery may not be represented
  in that request view.

  At a terminal the followed-group showcase mounts the card from `$list`, hides its generic
  fallback chip and expands the specialized card beside the native feed. It presents updates
  from the start, without `wait!` gates or bare snapshot-dump statements. Traffic widgets
  remain available for inspection. Ordinary batch JSON output keeps its existing meaning.

- A119. **`input!` asks for a value and `??` supplies a default (2026-11-06; built; the user's words
  are under "Asking for a value" above).** Agent decisions, each an assumption:
  - `$x ?? expr` yields `$x` when it is bound and evaluates `expr` otherwise. It is an expression
    (`expr = postfix [ "??" expr ]`, right associative), so `$a ?? $b ?? input!("..")` chains. The
    left side has to be a bare variable: a field or call on the left is a parse error, so a typo
    in a path never reads as "unset". A variable bound to `null` is bound. A command's `$1` left
    out is unbound, so `$1 ?? input!("Name")` works in a packaged command.
  - `input!(question [, options])` is an expression, not a statement macro, so it is bound and
    nested like a call (`$n = input!("Name")`). `question` is text. `options` is a list of
    `[label, value]` pairs; the user's example passes the list as one argument, and that is the
    form (not variadic pairs). The value of an option may be any value.
  - At a terminal it prints the question and the numbered labels (values are not shown), then asks
    one line with the question as the prompt, through the same prompt a missing function argument
    uses (A13). A number in the list picks that option, an exact label picks it, anything else
    is the answer as text. With no options it asks for text and accepts an empty submitted line
    (A129). With options, an empty answer fails; cancellation always fails
    the statement. In a script with nobody to ask it fails and names `--var`.
  - A typed value that is a number in range or equals a label cannot be typed as free text; a
    relay URL never is.

- A118. **Packaged commands: `run!` runs a named `.fava` file against the caller's variables
  (2026-11-06; the user's words are under "Packaged commands" above).** Agent decisions, each an
  assumption:
  - **Form.** `[ $name = ] run!(name, args..)`. `name` is an expression that evaluates to text;
    `args` are expressions. It is a statement of its own, bound like `cmd!` (A110), and a failing
    `run!` ends a script even under `$e =`, as a failing `cmd!` does (A49). An optional access, a
    default operator, `input!`, `if`, loops, a `run!` inside an expression and a plugin
    framework are not part of it.
  - **Finding a command.** `<name>.fava` in `<config>/commands` (`<config>` is
    `$XDG_CONFIG_HOME/fava-repl`, else `~/.config/fava-repl`, the directory of the init file, A98),
    else the bundled command of that name. A user file overrides a bundled one. The user file is
    read on each call. A name with `/` is a path under the directory (`profiles/alice` is
    `profiles/alice.fava`); no check keeps a name inside the directory (an absolute name replaces
    it, as `Path::join` does), and an unreadable user file is an error, not a fallback. The bundled
    commands are the files `examples/fava-repl/commands/**/*.fava`, found by Bazel's `glob` and
    compiled into the binary, so a new file needs no Rust registration. The binary is built only
    by Bazel (A112).
  - **Running.** The statements of the file run in order against the caller's variables, with the
    statement splitting of a script and of the init file. Ordinary assignments persist in the
    caller, including a command's own names (`$__profile_signer`; no private scope). `$1`, `$2`, ...
    are the arguments as values, bound for the call and put back as the caller had them (a value or
    moved) however the call ends, so a command that runs a command keeps its own. An argument the
    call left out, and any `$N` outside a call, reads `null`. `$1 = x` is a parse error. Within a
    string `${1}` and `${1.name}` interpolate as `${name}` does; a bare `$1` or `$HOME` in a string,
    `cmd!` text included, stays text and is the shell's.
  - **Ownership.** Arguments move or copy as the arguments of a function do (A69): a value that is
    not `Clone` moves out of the caller's variable at the caller's line, once the command is
    found; a variable given twice moves nothing. Nothing is serialized: a signer or a subscription
    is the same value in the command and out of it.
  - **Result.** The value of the last statement, when it is a bare expression, `cmd!` or `run!`;
    any other last statement (an assignment, `assert_eq!`, `help!`) gives `null`, and so does an
    empty file. The caller displays it under its statement's output flag (A130), and binds it
    under `$x = run!(..)`. Each statement inside the command follows its own display flags;
    an assertion fails the call, and password prompts work as at the prompt. The command's own
    `$1`, `$2`, ... go with its frame. The caller's variables
    the value carries are not moved by the command: they move as in inlining, under
    `$x = run!(..)` (on the caller's line) and not under a bare `run!(..)`, which only shows the
    value. So a returned `$__sub` is a moved variable in the caller once the result is bound.
  - **Deadline.** The 30 s deadline of A16 covers a `run!`'s name and arguments together, and then
    each statement of the command body on its own, so a command of many statements may take longer
    than 30 s in all. There is no recursion
    limit: a command that runs itself runs until memory ends.
  - **Errors.** A failing statement of a command fails the call as `<file> line N: <message>`, `N`
    the line the statement starts on. `<file>` is the user file's path, or `<name>.fava (bundled)`.
    Calls nest, so the message reads `a.fava line 2: b.fava line 3: ..`, and the prompt or script
    puts its own `line N:` first. A variable moved inside a command is told as `moved on <file>
    line N`. A name with no file and no bundled command is an error naming both places.
  - **Bundled.** No `print` command ships: the user gave it as an example, and on 2026-11-06 told an
    agent to delete it ("delete the run! repl \"print\" --- it was an example!"). `new-profile`
    shipped at first, and on 2026-11-08 the user said "delete new-profile"; no `new-profile`
    command ships. Bundled commands are in `examples/fava-repl/commands/` with their usage.
  - **Checks.** In-process tests cover override, subdirectory names, missing commands, ownership
    and errors. `examples/fava-repl/tests/commands.rs` runs the binary: a bundled
    command with no user configuration (proving the bundling).

- A124. **The network commands use the existing network switch (2026-11-09; current Codex
  conversation, exact UTC message time unavailable).** `net/offline.fava` calls `$net.offline()`
  and `net/online.fava` calls `$net.online()`; they add no network behavior. Both are bundled
  commands under A118. A binary test runs the pair with an empty user configuration, proving their
  slash names are discovered.

- A125. **The bundled people commands log in through `$fava` (2026-11-09; the user's words are
  under "Packaged commands" above).** `alice`, `bob` and `carol` are the full bundled named-person
  command family. Each binds `$<name>_signer = LocalSigner::generate()` and `$<name> =
  $<name>_signer.public_key()`, then calls `$fava.log_in($<name>_signer)` and returns the public
  key. There is no separate REPL identity path. A binary test runs all three with the default
  `$fava` and checks that each becomes `current_pubkey()`. Event-builder showcase scripts establish
  `$fava` with `run!("plain")` before a named-person command, and the two examples that demonstrate
  a signerless default scope explicitly call `$fava.log_out()` before that demonstration.

- A114. **Module READMEs show how an app uses a feature; showcase READMEs explain what a script
  shows (2026-11-06; built).** The user's words are under "End-to-end apps" in
  [EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md), after A113 had moved the module READMEs to
  `showcase/stories/`. He said: "modules/<name> implements rust code that the repl leverages and
  explains, with very high level, but real, code samples, how a part of fava works and how an app
  would provide that feature. showcase/<slug> demonstrates some internal behavior of fava, like
  composition, reactive subscriptions, event building, quoting, and things like that, and might
  explain high level how the feature works internally." This supersedes the part of A113 that moved
  the module READMEs to `showcase/stories/`; `showcase/stories/` is deleted.
  - `modules/<crate>/README.md` (every directory module) says what the module adds to the REPL
    (widgets, collectors, names for functions) and how an app uses that fava feature, with short
    Rust samples against the crate's API. Agent decisions: the three flat router modules and
    `fava_relay_pools.rs` are described in the README of the directory module beside them
    (`fava_router_outbox/`, `fava_relay/`); the store and transport bindings (`fava_event_store*`,
    `fava_transport_websocket.rs`, `objects.rs`, `fava_publications_store_memory.rs`) get none, because the REPL adds
    nothing to them; `fava_primitives` and `fava_live` stay without one for the same reason. The
    Rust samples are marked `rust,ignore` unless they are copied from a crate README's compiled
    example.
  - `showcase/<slug>/README.md` says what the script shows, how to run it, and, in "How it works",
    how that fava behavior works inside, then links to the module README for the app's side.
- A120. **A showcase opens with `run!` of a shared setup command, so it needs no `-c /dev/null`
  (2026-11-06; built).** After asking why each showcase builds its own `$fava` and runs with
  `-c /dev/null`, the user asked: "can't we do a composition using the `run!()` thing so that
  each showcase can know what it's going to get insetad of repeating the same thing over and over?"
  ([EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)). Five bundled commands in
  `examples/fava-repl/commands/` bind `$fava`, one for each way the showcases differ:
  `plain` (in-memory cache, no router), `plain-sqlite` (`$1` is the SQLite
  cache file), `debounced` (plain, 2 s REQ debounce), `routed` (empty app,
  outbox and fallback routers) and `real-relays` (public relays). Each showcase that
  needs a `Fava` opens with `run!("<setup>")`; `subscriptions-req-debounce` keeps its
  three `Fava::new` calls because the debounce is what it shows, and the `nip19-*` scripts use no
  `Fava`; the event-builder scripts use `plain` before any named-person
  command (A125). Agent decisions:
  (1) a setup replaces `$fava` and nothing else a showcase reads, so the user's init file cannot
  skew a showcase and the run lines drop `-c /dev/null`; the init file still runs first, and its
  variables are ones no showcase reads. The person commands of the next paragraph are the other
  thing a showcase reads that a command binds. (2) The test harness keeps passing `-c /dev/null`, so a
  test never depends on a person's init file or their `~/.config` commands. (3) `routing` and
  `publication-progress` share `routed`, so `routing` now keeps its cache in memory
  (it takes no `$cache`) and `publication-progress` has an empty app router in addition. This
  supersedes the sentence in A116 that kept `-c /dev/null` in run lines.

  The user then asked about the names of these commands and for people as commands
  (2026-11-06; session id and exact UTC message times unavailable):

  > but why are those "showcases" and not "commands"?
  >
  > I think it would ber better to have run!("commands/alice") and then the same for bob, carol, etc

  Agent decisions: (4) the setups are commands anyone at the REPL can run, so the `showcase/`
  prefix is dropped: `run!("plain")`, `run!("plain-sqlite")`, `run!("debounced")`,
  `run!("routed")`, `run!("real-relays")`. (5) `run!` names are relative to the commands
  directory, so his `commands/alice` is `run!("alice")`. `alice`, `bob` and `carol` are bundled
  commands: each binds `$<name>_signer = LocalSigner::generate()` and `$<name> =
  $<name>_signer.public_key()`; A125 gives each its `$fava.log_in` call. Showcases that wrote those two
  lines by hand call them, and each such script's header comment says where `$alice` and the
  others come from. Other people (`pablo`, `dave`, `erin`, a project account) stay written in the
  script, as do the lines in `account-accounts` and `nip19-events` where making or encoding the
  key is the point. (6) No follow or unfollow command ships and it waits on the user; `new-profile` was
  deleted on 2026-11-08 at the user's word ("delete new-profile").
- A121. **`/hide` removes a widget; `/collapse` and `/expand` show it; `/show` is deleted
  (2026-11-06; built).** The user's words are under "Hiding a widget", Requested, and change the
  earlier "go with /show and /hide". The terminal has three instructions, each naming a bound
  variable that holds a widget-capable value:
  - `/hide $x` takes the widget off the status bar and out of the body. It is what `x` does on a
    focused chip. It prints nothing, and neither does anything that later happens to the value
    while the widget is hidden: a widget hidden while live prints no summary when its value ends,
    and a hidden pool or relay widget prints none when the program exits (A86 and A89 limit that
    summary to chips still on the bar). Hiding a widget that is already off does nothing.
  - `/collapse $x` puts the widget on the bar as a chip with no card; `/expand $x` puts it on the
    bar as a chip with its card. Either brings back a widget that is off, and that widget then
    stays on the bar even once its value is over, until it is hidden. On a widget already on the
    bar they change only the card, and do not pin it, so it still leaves when its value is over.
    If the value was bound with output disabled (A130), the same widget owner creates its widget
    on this first request to show it. A quiet binding creates no widget or rendering watcher;
    `/hide` before it has been shown does nothing.
  - There is no `/show`. `` `/show` `` is an unknown instruction and the unknown-instruction error
    lists the three. Without a terminal, `/hide $x` accepts a bound variable and does nothing;
    `/collapse` and `/expand` remain terminal-only.
  - The cards' `x hide` action runs `/hide $x`, so it removes the widget and no longer collapses
    the card; collapsing a card is Down to its chip, then Enter. This supersedes the statements
    in A85, A86, A89 and A105 that `/show` expands and `/hide` or `x hide` collapses.
- A122. **`Network` is a transport the REPL can take offline (2026-11-06; built).** The user
  asked: "I want to be able to have an "offline" simulator on the repl. the idea would be to be able
  to easily play with the offline-first featues of fava." ([EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)).
  The REPL gets `modules/network/`, its own module that binds no fava crate and changes none:
  `Network::new(transport)` wraps any `fava_relay::Transport`, `$net.offline()` closes every open
  connection and fails every later connect and NIP-11 fetch with "offline", `$net.online()` lets
  them through. The pool takes it where it takes a transport
  (`FavaRelayPools::builder($net)`), so fava sees an ordinary failing network. The bundled
  `init.fava` builds `$net`, so it is there in every session, and its widget is a status bar chip
  next to the pool's (`● online`, `✕ offline`). Agent decisions: (1) the name `Network` clashed
  with nothing in the REPL's bindings or the specs. (2) Per-relay offline is not built: it was
  not asked. (3) After a long outage `online()` can take minutes to take effect: `fava-relay`
  waits 200 ms after a first failed connect, doubling to 5 minutes, and `online()` does not
  shorten it (measured: 40 s offline, 11 s more to reconnect). The `offline-first` showcase runs
  the sequence against a local relay. The user's 2026-11-09 request above extends it to show
  relay-specific optimism: an existing subscription, a new subscription and a one-shot query
  restricted to the intended relay all return the note while the network remains offline and the
  publication has no answer. The new subscription uses no relay work. Both subscriptions retain the
  note after acceptance; a second client with an independent cache then reads it from the relay.
- A117. **No terminal emulator in the tests (2026-11-06; built).** The user asked: "I want to get
  rid of e2e-terminal and any test that uses it -- if anything wants to check tht something works
  as expected from a human perspective it could just use zellij instead of remaking a terminal
  multiplexer from scratch... that makes no sense! but regardless, using a terminal emulator to
  test a widget sounds kinda like something stupid is being done somewhere...."
  ([EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)). `examples/crates/e2e-terminal` and
  every test that used it are deleted: `tests/pty.rs` and `modules/{fava,fava_feed,
  fava_publications,fava_relay}/tests/{pty,terminal}.rs`, with their Cargo `[[test]]` and Bazel
  targets, the workspace member, and the `portable-pty` and `vt100` pins. No other emulator
  replaces them. The terminal tests of A7, A47, A84, A85, A86, A88 and A89 no longer exist; the
  statements of those assumptions about what a card or the editor draws describe the product, not
  a test. `tests/terminal.rs` keeps the startup-argument tests (init file, file argument), which
  never used a terminal. Agent decision: the REPL's product code (resize handling, cursor
  queries) stays.
- A115. **Hashtags of the follows' interests, as a showcase (2026-11-06; built).** The user asked
  "what would it look like to make a subscription that shows a feed of hashtags the people that
  the user follows have subscribed to? everything should be reactive such that a change in my
  follow list and/or the lists of my follows would make the thing change" and then "no, it's ok
  to read the 1xxxx for now from the normal relays; I want to see a fava repl showcase showing
  this; can we have that? use fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52
  as the pubkey to show follows from". He then rejected waiting in it: "why is there a wait at
  all?! this is supposed to be reactive! why is ANY waiting required? things should render as
  they happen, not by some wait statement! if soemthing needs to wait then that means we need to
  fix things either on fava or on fava-repl", and asked for a renderer: "ValueSubscription would
  be a good fallback, but, like I said, for, for example, the hashtags shit we should have a
  fava-repl renderer like relay traffic shit has … `$tags_widget = TagMapWidget($tags)` … also,
  why does $fava.follows(...) and the $tags subscription need the .start()? if it's nested under
  the $feed subscription; shouldn't they get auto-started?", then "yes, and check if the REQ
  effectively runs only once or if it (incorrectly) duplicates" (2026-11-06).
  `showcase/feed-hashtags` runs against real relays at a terminal, with no `wait!`, sleep,
  snapshot print or `.start()`:

  ```text
  $follows = $fava.follows($pubkey)
  $tags = $fava.subscribe({ kinds: 10015, authors: $follows }).flat_map(hashtags)
  $tags_widget = TagMapWidget::new($tags)
  $feed = Feed::new([$fava.subscribe({ kinds: 1, "#t": $tags, limit: 50 })])
  /expand $tags_widget
  /expand $feed
  ```

  The queries need no `.start()`: an unstarted query in a field is started by the operation that
  reads the field, as `fava` already did. `TagMapWidget::new($tags)` is a REPL type, like
  `TrafficLog`: it takes an unstarted `LiveQuery` of text, starts it `.sorted(By::Count)` as its
  own operation, and its card draws the ranking live, each hashtag with a bar and how many follows
  list it; its chip is `#N`. A started `ValueSubscription` bound at a terminal gets the fallback
  card: chip `● {N}` (its relay requests' EOSE, then how many values) and a card with the relay
  requests and the values, sorted ones with their event counts; like a `Subscription`'s, the card
  holds the query weakly, so dropping the variable closes it. Agent decision: `/expand` replaces
  the requested `/show`, which A121 deleted, so the script does not run piped.

  The REQ is not duplicated. `$tags` is read by two operations (the widget and the feed), so each
  starts its own kind 3 and kind 10015 subscriptions, and the relay shares them (relays A8, A46):
  measured with `TrafficLog` on the ordinary fixture, one `REQ` each for kind 3 and kind 10015,
  each with two holders, whether the feed starts in the same instant as the widget or after the
  widget's values arrived; on `wss://relay.damus.io` the same, with a second kind 10015 `REQ`
  only for the 168 authors the outbox router added later, also with two holders.
  `showcase/feed-hashtags-reactive` runs the chain on the ordinary fixture and shows a follow-list
  change and a follow's interests-list change each updating the ranking and the feed. The one
  binding added for this is `hashtags` (text, for `#t`) in `fava_primitives`, the Rust
  `fava_primitives::hashtags`; A103's deferral of it is lifted.
- A116. **`tools/fava-repl` runs the REPL in the caller's directory (2026-11-06; built).** The
  user asked "why such a crazy command line to simply run fava-repl? "tools/bazelw run
  //examples/fava-repl:fava-repl" ?? -c /dev/null? why do I need that?". `tools/fava-repl` is a
  launcher like `tools/bazelw`: it builds `//examples/fava-repl:fava-repl` then executes that
  launcher from the caller's directory (A127), so relative file arguments and redirections
  resolve where the person is. Showcase run lines use it. Shared setup commands are A120.
  The normal launcher uses an optimized Bazel build (`-c opt`) with the same REPL arguments
  and caller-directory behavior (2026-11-09, reviewed CPU correction).
- A113. **`modules/` is named after the fava crates it binds; stories live in `showcase/stories/`
  (2026-11-06; built; the stories part is superseded by A114).** The user asked of `fava-repl`: "follows is defined in the repl as its own
  thing instead of using fava-follows?" It is not: `fava_follows` was bound in
  `modules/replaceable_update/`, a name taken from a showcase script. He answered "yes, and any
  other modules that had the same showcase-naming issue should also be fixed". Every file or
  directory of `modules/` is now the module it exports: `fava_signer_local/`,
  `fava_event_builder/`, `fava_feed/`, `fava_follows/`, `fava_nip19/`, `fava_publications/`,
  `fava_relay/`, `fava_router_outbox/`, `fava_relay_pools.rs`, `fava_router_app.rs`,
  `fava_router_fallback.rs`, `fava_event_store.rs`, `fava_event_store_memory.rs`,
  `fava_event_store_sqlite.rs`, `fava_transport_websocket.rs`, `fava_publications_store_memory.rs`, `fava/`,
  `primitives.rs` and `live.rs` (agent decision: the last two keep their short names, which the
  user left as they were). The old `assembly.rs` is split by crate; the shared pieces are
  `objects.rs` (the values `Fava.new` takes and the pool builder's moved handle) and
  `relay_list.rs` (the relay list the three routers have alike). A directory holds what is drawn
  or tested only through its crate: `fava/` holds `Subscription`'s card and the subscription
  tests, `fava_relay/` the cards of the pool and of a relay (one card
  file, since the two cards share their state words), `fava_router_outbox/` the routing
  script test. A module `README.md` told a story of an app, not the binding, so each moved to
  `showcase/stories/<story>.md` (`account`, `event-builder`, `feed`, `nip19`,
  `publication-progress`, `relays`, `replaceable-update`, `routing`, `subscriptions`), beside the
  scripts it runs. Test targets are `<crate>_scripts` and `<crate>_terminal`
  (`//examples/fava-repl:fava_feed_scripts`). There is no REPL-own `routing` module: its
  `Fava::router` binding is in `fava/`. Earlier assumptions below that name `modules/account`,
  `modules/relays` and the like record history.

- A112. **Bazel runs the REPL and its fixture scenarios (2026-11-06).** The standalone command is
  `tools/fava-repl` (a launcher that builds then executes `//examples/fava-repl:fava-repl` in the
  caller's directory, so file arguments are relative; A116). The `:with-relay` target takes the existing
  fixture profile as its first argument and the REPL's arguments after it; it supplies the REPL,
  ordinary relay and existing supervisor as declared runfiles. The supervisor owns the fixture
  lifecycle and substitutes the profile's addresses as before. File arguments are absolute;
  stdin redirection resolves in the invoking shell. Tests resolve only declared Bazel runfiles.

- A124. **`showcase/subscriptions-close-on-eose` shows `close_on_eose` in the live traffic cards
  (2026-11-08; built; the user's words are under "End-to-end apps" in
  [EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)).** Agent decisions: (1) it is an ordinary
  `Fava` and the existing `TrafficLog` cards, one per fixture relay; the script adds no REPL
  subscription lifecycle and no monitoring. (2) A plain subscription stays open on both relays
  as the control, and the one-shot subscription's `REQ`, `EVENT`, `EOSE` and `CLOSE` show on each
  card, then a live note reaches the control. The fixture relays answer promptly, so the showcase
  does not claim to show a slow relay. (3) It is terminal-only for the cards (`/expand`); the
  regression in `modules/fava/tests/scripts.rs` runs it piped without the `/expand` lines and
  asserts the captured `REQ`, `EOSE` and `CLOSE` frames of both relays. (4) The interactive run
  now starts its own relays through `run!("relays/ordinary")` and runs with `tools/fava-repl`
  and a relative script path (A127).

- A123. **A value has only the members its Rust type has (2026-11-06; built; the user's words are
  under "A value has only its Rust type's members" above).** Supersedes the "Fields stay" part of
  A111 and the `npub`, `nsec`, `private_key`, `public_key` and `pubkey` text reads of A41, A68 and
  A14.
  - **Removed.** `Native::text_fields` (`examples/fava-repl/src/value.rs`) and what existed only
    for it: `Value::field_names` (`help!`'s `Fields:` and Tab completion read the rendering's
    members through `to_json`, as before), the `npub` helper, the text-field tests and the README
    paragraph. `PublicKey` and `LocalSigner` have no fields; they have methods
    (`PublicKey::to_hex`, `LocalSigner::public_key`, `private_key_bytes`). `$signer.nsec` is a
    REPL error, `LocalSigner has no field `nsec``.
  - **Kept.** A key prints as hex and a `LocalSigner` as its private key hex (A111, Printing and
    Comparison). A string interpolates a `PublicKey` as bare hex and a `LocalSigner` as its
    private key in hex, the text each prints, so `cmd!("nak event --sec ${signer} ..")` works. This
    adds no member: it is the printed value.
  - **How a user gets an npub or nsec.** Through the real `fava_nip19` module the REPL mounts:
    `encode(Nip19::Npub($alice))` and `encode(Nip19::Nsec($signer.private_key_bytes()))`
    (`Nip19::encode_pubkey($alice, [])` for an npub too). `LocalSigner::try_from(<nsec>)` converts
    the text back (A70).
  - **Scripts.** `$alice.pubkey` on a key is `$alice`; `${signer.private_key}` is `${signer}`; in a
    list of text, `"${alice}"`.

- A111. **A key prints as its hex and a `LocalSigner` as its private key (2026-11-05; built; the
  user's words are under "What a method result prints" above).**
  - **Printing.** A `PublicKey` prints as its 64 hex digits, on a line alone and inside any other
    value. A `LocalSigner`, so `LocalSigner::generate()` and `LocalSigner::try_from(..)`, prints
    its private key as 64 hex digits (the same text as `private_key_bytes()`). Hex is the user's
    ruling, not an agent choice: "public key is ALWAYS hex" and "secret key is ALWAYS hex (and
    should be called "private key", not "secret")" (ledger, End-to-end apps, key vocabulary;
    found again by the DigDig check). The variable still holds the `PublicKey` or `LocalSigner`,
    and the library returns are unchanged.
  - **Fields stay. Superseded by A123 (2026-11-06): the text fields are removed.** The user used `$alice.npub` in an interpolation and `$alice.nsec` as an
    input (DigDig check, 2026-11-05), so the text fields remain, read with `.name` and
    independent of what the value prints: `PublicKey` has `npub` and `pubkey`; `LocalSigner` has
    `private_key`, `public_key`, `nsec` and `npub`. Agent decisions: their one source is
    `Native::text_fields` (`examples/fava-repl/src/value.rs`), which `.name`, `help!`'s `Fields:`
    and Tab completion all read, and `${key}` interpolates a `PublicKey` as bare hex.
  - **Comparison.** `assert_eq!` compares what the values print, so the separate `compared` form
    is deleted: a key and its hex text still compare equal.
  - **Not removed.** The other renderings the user asked what is "smart" about (a
    `Subscription`'s `heard`, `RelayMap` as a list, a `Filter` as a one-element list, the opaque
    type names, a captured error as `{ error, message }`) are untouched; the user has not ruled
    on them.

- A108. **A statement whose value is an unfinished `QueryBuilder` runs it (2026-11-04; built;
  the user's "sure I guess" is under "Requested" above).** `$fava.query({ kinds: 1 })` and
  `$fava.query($f).only_on_relays([$r])` show the events, and `$x = $fava.query($f)` binds them,
  as a list of events newest first. `.get()` still works, so a REPL line and Rust code match.
  Only a statement's own resulting value is run: a builder passed as an argument or held in a
  list is not. Rust's `QueryBuilder` is unchanged; the rule lives in the REPL engine
  (`examples/fava-repl/src/engine.rs`, `expression`). The showcase scripts keep `.get()`.
- A110. **`cmd!` runs a shell command; `fixture::seed` and the `fixture` module are deleted
  (2026-11-04; the user's words are under "Requested" above).** The REPL has one macro whose
  result is bound: `[ $name = ] cmd!(text)`. Agent decisions, each an assumption:
  - **Argument.** One expression that evaluates to text; any other value is a REPL error. The
    string interpolates `${..}` as every string does (`${signer}` is its private key in hex,
    `${note.id}` is an id). Interpolated values are not shell-escaped; a script quotes with `'..'`.
  - **Process.** `sh -c <text>` with stdin closed, stdout and stderr captured, the REPL's
    environment and working directory, and the process killed when the statement's 30 s deadline
    drops it (`kill_on_drop`; a compound command can leave grandchildren, and no process-group
    machinery is added).
  - **Value.** Stdout, trimmed at the end, must be UTF-8. When the whole text parses as JSON the
    value is that JSON, otherwise it is text. Bound, it binds; unbound, it prints as an expression
    line does. `nak event` prints the signed event as one JSON line, so `$note.id` is the id and
    `wait!($feed.events == [$note])` compares as JSON (A48).
  - **Failure.** A spawn error or a non-zero exit is the REPL's own error and ends the script,
    even under `$e =` (A49): `` `cmd!` exited with status N: <stderr> ``. The stderr of a run that
    succeeds is dropped, so a script's stderr stays empty. nak exits 0 when a relay rejects the
    event, so a rejection shows at the script's next assertion; no check of nak's text is added.
  - **nak.** The host's `nak`, found on `PATH` as `python3` is. The user named it as a test tool
    ("using `nak` to also prove using an existing nsec"); the repo pins no copy. nak publishes and
    waits for each relay's OK before it exits, so the relay has answered when `cmd!` returns.
    Without `-c` nak's content is its default text, so a script writes `-c ''` for none.
  - **Grammar.** `statement = comment / [ binding ] macro / [ binding ] expr`; only `cmd` takes
    a binding, and binding another macro is a parse error naming `cmd!`. A `cmd!` is not chained
    or passed. It is a macro because the user said so and because it is the REPL's own, not a
    fava call (A67).
  - **Deleted.** `examples/fava-repl/modules/fixture/` (`seed`) and its mount. A script that
    needs an event on a relay writes
    `$note = cmd!("nak event --sec ${signer} -k 1 -c 'hi' --ts 1700000010 ${relay}")`;
    `tag_event($a)` becomes `-e ${a.id}`. No JSON-to-`Event` conversion exists or is needed.
  - **Consequence.** `fixture::seed` built its own `Fava` with a client sharing nothing with the
    session; nak is that client. The tokio `process` feature is enabled for `fava-repl`.
- A109. **`fixture::occurrences` and `$feed.seen_on` are deleted as redundant (2026-11-04;
  built; the user's words are under "Requested" above).** Each event in `routing` and
  `feed-relay-cases` is seeded on exactly one relay, so its appearing in a subscription or feed
  already shows which relay it came from, and `routing` still asserts `requests()` and the
  relay's `subscriptions()`. Deleted with them: the feed's `on_event_seen` collector (`Seen`),
  the per-event relays on the feed card, and `event_rows_with`'s aside column. These items do
  not wait for a relay-information API; they are gone. `modules/feed/seen.rs` is now
  `held.rs`, holding only the card's held-back state.
- A107. **Every REPL script is `showcase/<slug>/<slug>.fava` (2026-11-04; built; the user's words
  are under "Requested" above).** The 24 `modules/*/scripts/*.txt` scripts moved to
  `examples/fava-repl/showcase/<slug>/<slug>.fava`, one directory and a README each, listed in
  `showcase/README.md`. A module's scripts take the module's name as the slug prefix (agent
  decision: names collide across modules, `events` in `account` and `nip19`, `relays` in `feed`
  and `relays`): `account-events`, `nip19-events`, `feed-relay-cases`, `relays-pool`. The
  module tests read them through `support::script(slug)`, and Bazel gathers them with a
  `showcase/<prefix>-*/*.fava` glob. Earlier assumptions below name scripts by their old
  `.txt` names and module paths where they record history; the live scripts are the slugs in
  `showcase/`.

- A106. **`fava-repl <file>` runs a file as the session's input, and `showcase/` holds runnable
  scripts (2026-11-04; built; the user's words are under "Requested" above).** The user asked
  for `examples/fava-repl/showcase/<slug>/<slug>.fava` with a README each, a
  `showcase/README.md` listing them, and "ideally" `cargo run -p fava-repl <path>`.
  - **The file.** One positional argument, after the init file has run (A98). At a terminal
    (standard input and standard output both terminals) its statements, split as a script splits
    them (a statement may span lines; blank lines and comments are skipped), run through the
    script runner before the first prompt, with display governed by A130 and live widgets
    available. The first failing statement stops the rest, and the session stays at the prompt.
    When standard output is not a terminal, the file runs exactly as the same text piped on
    standard input would (A130 display, exit 1 at the first failure), and standard
    input is not read. A file that cannot be read is a usage error (exit 2). A second file is a
    usage error. No flag (agent decision: the user named none).
  - **Invocation.** `tools/fava-repl <path>` passes the file to the REPL (A112, A116).
  - **Showcase scripts.** Each opens with `run!` of a setup command that binds `$fava` (A120), so
    it runs with the default init file or `-c /dev/null`. `relay-pool-states` drives the pool through every `Relay::connection()` state
    ([Relays](relays.md) A51) with real public relays and `ws://127.0.0.1:9`, with `$pool` bound
    for its chip (A101). It is not run by a test, because it needs the public internet; the file
    argument's behaviour is tested offline.

- A105. **The REPL records raw connection callbacks and draws a traffic widget (2026-11-04).**
  `showcase/relays-traffic-folding/relays-traffic-folding.fava` is the dedicated complete demonstration, from
  setup through the growth and callback-removal statements a person enters at the prompt.
  The existing terminal `-c` init-file workflow runs its setup with a relay URL supplied as
  `$relay`, executes `/expand $traffic`, and leaves capture and the subscriptions active.
  The file also documents the growth, peer-drop and stop statements to enter while watching the
  card. A terminal run against the ordinary local fixture exercises the same file. There is
  one scenario file and no separate launcher or split setup script.
  The REPL binds `TrafficLog::new(&Relay)` (2026-11-06; the user: "I think this should be
  explicit like $traffic = TrafficWidget::new($relay) or something like that", after "what irks me
  is that there's some hack that calling on_traffic() makes up some bullshit"; the name `TrafficLog` is the agent's:
  values are named for what they are). It replaces a REPL
  `TransportConnection::on_traffic()` that took no callback and returned a collector, and the
  REPL's `Relay::transport()`. Agent decision: the log follows the relay, installing its
  callback on the current connection and on every later one, one history across them, because
  a reader of `TrafficLog::new($relay)` expects the relay captured, not one socket. The frames
  a connection writes before the callback attaches are missed, so the showcase still connects
  first. `stop()` removes the callback and ends following. As with `SubscribeBuilder::start`,
  the REPL supplies its own collector where Rust takes a callback. The collector appends
  sending/received text and send-failure diagnostics in callback order (A132), assigns their
  capture numbers and notifies its change signal. `TrafficLog` supplies its own `Widget`
  and change notifications through the existing type binding. Binding it creates a status-bar
  chip; normal chip selection or `/expand $traffic` expands its card, `/collapse $traffic`
  collapses it and `/hide $traffic` removes it (A121). The card wraps complete message text; PageUp/PageDown browse its history, Home
  reaches the beginning, and End resumes following new observations. Its browsing state belongs
  to the traffic widget. A generic widget key hook routes input only to the selected expanded
  widget through `Widget::key`, whose default leaves a key unhandled. Each widget handles its
  own view state. Every captured entry remains in the REPL's retained history when redraws
  coalesce, and `$traffic.entries` exposes that history to assertions. Rendering uses the
  existing widget lifecycle; the callback only appends and notifies.
  Capture starts when `TrafficLog::new` returns on an open connection;
  detachment is awaited before claiming capture has stopped. Only the REPL owns this history.
  The local demonstration uses high-level `Fava::subscribe` throughout (2026-11-05). Its setup
  chooses a two-second `req_debounce`, warms the connection with a kind-0 subscription, then
  starts the `TrafficLog`. Adjacent starts subscribe to kind-1 notes by Alice and by Bob; the first
  takes a shared mutable `Filter`. They merge within the debounce into one REQ for Alice and
  Bob. While both subscriptions remain live, `$filter.authors([$alice, $carol])` changes the
  first subscription automatically and backfills Carol with a separate REQ. The shared base
  remains while the peer needs Bob, so consolidation waits. The optional `drop($peer)` makes
  the main subscription the sole holder: a fresh REQ for its current Alice-and-Carol filter
  with `limit:1`, its EOSE and the older CLOSEs show consolidation ([relays](relays.md)
  A57–A60). The app changes the filter it supplied; the library retains and updates its `Req`.

- A42. **Proposed NIP-19 REPL (2026-10-27), design only.** The consumer proposal is
  [`examples/fava-repl/modules/fava_nip19/README.md`](../../examples/fava-repl/modules/fava_nip19/README.md) (A87, A114). The app mounts shared
  account and event commands and owns only NIP-19 input projections and result records.
  A42 to A47 were the 2026-10-27 design in the slash-command language, which A67 deleted; A93
  records what replaced each. No second object registry or variable language was introduced.
- A43. **Codec commands, replaced.** The proposed `/encode <value> <format> [--relay ..]` and
  `/decode <text>` are `encode(Nip19::..)`, `Nip19::encode_event($event, [..])` and `decode(..)`
  of the `fava_nip19` module (A93); `/decode`'s record is the printed `Nip19` (A93). Formats were
  bare prefixes without `1`; they are now `Nip19` variant names, since a line calls fava's own
  names (A67).
- A44. **Object projections, replaced.** "Encoding leaves the event as it was, and never
  finalizes, signs, rehashes or verifies it" holds: `Nip19::encode_event` reads a finished
  `Event` (a draft where an `Event` is expected fails naming `EventBuilder`, A70) and `naddr`
  comes from `Event::coordinate()`. The choice between `nevent` and `naddr` is `fava-nip19`'s,
  by kind, not the REPL's ([fava-nip19](nip19.md) A7). The proposed `/encode $bob npub` over an
  account is `encode(Nip19::Npub($bob))`.
- A45. **Scalar inputs and relay hints, partly dropped.** Keys and ids convert from hex or their
  NIP-19 text (A70), which is what the proposal said for the one-field values. Not built: the
  `naddr` input from `kind:pubkey:identifier` text, re-encoding with replaced hints, and any
  `--relay` flag; both had no fava function behind them. Writing `nprofile`, `nevent` or `naddr`
  from loose fields is the struct literal (A11, A93). Relay hints stay raw strings in order,
  duplicates kept, never inferred.
- A46. **Decoded records, replaced.** `decode` prints the `Nip19` in serde's externally tagged
  form (A68) rather than a record with `prefix`: `{ "Nevent": { "id", "relays", "author",
  "kind" } }`, `{ "Npub": "<hex>" }`. Fields keep the proposal's names; keys and ids are hex,
  kinds are numbers, an absent `nevent` author or kind is `null`; the variant name is the old
  `prefix`. A script reads `$d.Nevent.id`, so a field of another variant fails instead of
  reading `null`.
- A47. **Delivery sequence, done.** Superseded by A77 step 6 (A93).

- A41. **Key input and output (2026-10-27).** Shared `e2e-repl` renders public keys as
  lowercase hex. A `LocalSigner` (`/key generate` on master) read `private_key` and
  `public_key` as 64-character hex, plus `nsec` and `npub` as their Bech32 encodings. Private-key
  text converts from hex or nsec (A70). **Changed by A111 (2026-11-05) and A123 (2026-11-06):** a `PublicKey` prints as
  hex and a `LocalSigner` as its private key hex; the `npub`, `nsec`, `private_key` and
  `public_key` reads are gone, so a user encodes with `fava_nip19`. (Before, an account's `PublicKey` printed as
  `{ npub, pubkey }` and a `LocalSigner` as an object of the four, A68.) User-facing
  key parsers accept the matching Bech32 encoding as well as hex; `fava-nip19` owns the NIP-19
  conversion, while `fava-signer-local` checks the private-key scalar and derives its public key.

- A37. **Event-builder REPL (2026-10-27), implemented.** Package `fava2-event-builder`
  ([module README](../../examples/fava-repl/modules/fava_event_builder/README.md), A87, A114) builds, edits, signs, validates and
  inspects events by name. It defines no command: on master it mounts the shared `/key`,
  `/account`, `/event` and `/inspect`; under A72 it mounts `fava_signer_local`,
  `fava_event_builder` and `fava`, and is the first app converted (A77). It replaces the earlier proposed `/builder` and `/set` interface. Its
  checked scripts need no relay, so the relay-fixture assumptions A3/A4 do not extend to it; the
  scripts run the real binary and check the signed events with `Event::verify`, outside the app.
  The older proposals that this replaces: the optional author belonging to a named draft (the
  account is an argument of `/event sign`), `/builder finalize` (signing finalizes a draft), a draft
  view with invented author, id and signature fields (a draft shows only the builder's four
  fields), and signing by `event.pubkey` with no `/account new` ([fava-signer](signer.md)
  A24).

- A36. **Finish the current example surface (2026-10-18).** Keep the four meaningful REPLs supported
  by current owners: account, replaceable-update, publication-progress and the query/routing
  explorer. Migrate their source, scripts, manifests and build targets together. Remove executable
  shells for group-dependent reactive-feed, simple-groups and relay-auth because their required
  group/auth implementations are absent. Their requested capabilities remain specified and
  unimplemented, not withdrawn. Add no compatibility APIs, polling or new domain feature merely to
  run an example.
- A1. **Changed by A87.** One package, `fava-repl` in `examples/fava-repl`, a root workspace
  member with its Bazel tests under `//examples/fava-repl/...`, is the REPL; its showcases are
  scripts in `examples/fava-repl/showcase/<slug>` (A107, A114), over the bindings in
  `examples/fava-repl/modules/<crate>` (A113). There is no `examples/e2e`.
  `fixtures/e2e-support` owns the shared test server launcher ([Verification](verification.md)
  A31). `e2e-terminal` (a pseudo-terminal with a screen) is deleted (A117).
- A2. **Changed by A87.** `fava-repl` reads statements from its user and runs the same lines as a
  script, as the user demanded on 2026-08-27 20:24. Its showcases are `account`,
  `event_builder`, `nip19`, `publication_progress`, `replaceable_update`, `subscriptions`,
  `relays` and `routing`.
- A3. **Changed by A87 and A112.** Every checked showcase script has an automated Bazel run
  (`//examples/fava-repl:<crate>_scripts`, A113)
  that runs the `fava-repl` binary through the shared launcher against local relays; a showcase
  whose scripts need no relay (`event_builder`, `nip19`, `account`'s `account-accounts`) starts the
  binary directly.
- A4. Relays in automated runs are local processes started by one launcher,
  `fixtures/e2e-support/live/run-supervised.py`, for one named profile
  (`--profile`), each bound to a loopback port the system picks and passed to the app by filling
  the `{name}` placeholders of its arguments (A98).
- A5. Keys, the app's and the fixtures', are made for each run and discarded; no app keeps key
  material.
- A6. An automated run never reaches the network. A person may point a read at any relay; it is
  never a publication destination unless the person names it in a publishing command. The
  fixed explorer's `wss://`-only rule and cap of three relays are gone (A34).
- A7. **Changed by A87.** Each showcase's README is a story an app developer follows: what a
  client does for its user with the feature (posting, replying in a thread, sharing a link,
  switching accounts), told in runnable lines, with the Rust behind anything the language cannot
  write and how to run its scripts. Its title is the showcase's directory name. Every REPL line it
  shows is a line of one of the showcase's scripts, so the scripts prove the story; a line only a
  terminal can run (a password prompt, a live card) is not proven by a test (A117). It does
  not restate the language (`fava-repl`'s README) or a method's contract (the crate's README); it
  links to them. The user asked for a README that shows an app developer how the app uses fava2
  (2026-08-27 20:50), and on 2026-10-28 for one per showcase "that showcased the beauty of each
  part in a real-world-ish way", and for event builder "a readme that explains the real world use
  of event builder".
- A8. Apps reach fava2 only through its public API: no mock, no direct store or transport access,
  no relay socket of their own, no polling; each wait is bounded and ends on a change signal.
  Fixture controls stay at fixture boundaries, outside fava2.
- A9. The e2e rules the user gave the fava e2e-builder agent (2026-09-01) are kept in this spec,
  not in a rules directory; fava2 has no `examples/docs/rules`.
- A10. The REPL's engine is `src/` of `fava-repl` (a library crate, `e2e-repl`, until A87); the
  bindings and the REPL's own modules are its `modules/`; `e2e-support` stays the fixture
  owner. It uses `ratatui` with `crossterm` for the interactive terminal (an inline viewport under
  the shell's own scrollback), `ratatui-textarea` for line editing, and `winnow` for the input
  grammar (A11). Session history and completion are the engine's; `reedline` is gone. Help and
  completion come from the bindings (A72), so the engine uses no `clap`. The user asked for "a proper and good repl crate" and floated shared crates as an
  idea; the one-crate split and the crate choices are the agent's. The user's words for the
  scope of a REPL are "across different verticals" (2026-09-12). Shared waiting is the `wait!`
  macro over `Live` values (A71); the library adds no wait combinator (`live-values.md` A12).
- A11. **Input grammar (2026-10-28 design; master runs the 2026-10-27 command grammar until
  A77 lands).** Every statement the REPL reads, at a terminal or from a script, is this grammar,
  parsed by `winnow`. `/` is ordered choice, `[ x ]` optional, `{ x }` zero or more, `{ x }-` one
  or more, `( not a, b )` any character but those, and `!x` a lookahead that consumes nothing
  (`x` must not follow). Between any two tokens there may be spaces, tabs, or `\` followed by a
  line break; `ws` marks the one place where one is required.

  ```text
  statement  = comment / [ binding ] ( macro / expr ) [ display ]   ; only cmd! and run! take a binding, A110, A118
  comment    = "#" { any character up to the end of the line }
  display    = "//" { any character up to the end of the line }   ; input/output flags, A130
  macro      = name "!" "(" [ marg { "," marg } [ "," ] ] ")"   ; name and arguments per macro, A71, A110
  marg       = path ( "," / ")" lookahead ) / expr [ ( "==" / "!=" ) expr ]
  binding    = "$" name "="                            ; name is not "env" or "fava"
  expr       = postfix [ "??" expr ]                   ; the left is a reference, A119
  postfix    = primary { "." ( name "(" [ args ] ")" / field ) }
  primary    = reference / call / struct / literal
  reference  = "$" ( name / { digit }- )               ; $1 is a command's argument, A118
  call       = path "(" [ args ] ")" / "input!" "(" expr [ "," expr ] ")"   ; A119
  struct     = path "{" [ init { "," init } [ "," ] ] "}"
  init       = name ":" expr
  path       = name { "::" name }
  args       = expr { "," expr } [ "," ]
  field      = name / { digit }-
  name       = ( letter / "_" ) { letter / digit / "_" }
  literal    = string / number / "true" / "false" / "null" / array / object
  array      = "[" [ expr { "," expr } [ "," ] ] "]"
  object     = "{" [ member { "," member } [ "," ] ] "}"
  member     = string ":" expr
  string     = '"' { escape / interp / !"${" ( any character but '"' and "\" ) } '"'
  interp     = "${" ( name / { digit }- ) { "." field } "}"
  escape     = "\" ( '"' / "\" / "/" / "$" / "b" / "f" / "n" / "r" / "t" / "u" 4 hex digits )
  number     = RFC 8259 number
  ```

  A `struct` is Rust's struct literal, for a struct or a struct-like enum variant:
  `Nip19::Nprofile { public_key: $bob, relays: ["wss://a"] }`. It is a `{` right after a `path`,
  where a JSON `object` (`{ "k": v }`, a string key, only ever at the start of a `primary`) cannot
  begin, and its fields are `name`s, so the two never read alike. The binding names the fields in
  declaration order; each value converts by its field's Rust type as an argument does (A70, so an
  `Option` field takes `null` and every field is written, as in Rust). A field the type does not
  have, one given twice, or one left out is an error naming it, and the error shows the type's
  field list. A tuple variant or function is a `call` and a struct is a `struct`: writing the
  other form fails, naming the right one. Fields evaluate in the order written (2026-10-28, the
  user's "sure" under "NIP-19 REPL", Requested).

  A blank line does nothing. The three forms of A67 are the three alternatives: a `macro`
  (`assert_eq!(..)`), a `call` of a `path` (`EventBuilder::new()`, or `fava_event_builder::EventBuilder::new()`; a first name that is not a module is looked up among the mounted modules' items, A72),
  and a method `name(...)` after `.`; a `.` with no parentheses reads a `field` (A68). A `macro`
  takes its arguments as unevaluated expressions: the parser reads each as an `expr`, optionally
  compared with another (`assert!($a == $b)`, `wait!($sub.event_count == 2)`), or as a bare
  `path` that is no call (`help!(EventBuilder)`), and the macro's name says how many arguments of
  which shape it takes (A71); another shape is a parse error naming the macro's form. A `macro` is
  a statement: it is not chained, passed or a method, and only `cmd!` and `run!` are bound (A110,
  A118), so `$x = assert!(..)` and `$x.assert!(..)` are errors, and no `/` starts a statement. An
  array or object whose members are all JSON literals is JSON; its members may also be any expression
  (`[$alice, $bob]`). There are no bare words: text is a quoted `string`, so a relay is
  `"wss://a"`. The one bare path is a function named and not called, passed to `flat_map`
  (A103). A script reads no environment variable; `--var` binds text (A98). The parse result carries the
  meaning, so nothing after parsing re-reads text. Unlike RFC 8259, a `string` may contain line
  breaks. A string's escapes are JSON's plus `\$`, a literal `$`: `\n` is a line break, and any
  other backslash sequence is an error.

  A string interpolates `${name.field}`, a variable and its field reads (no calls), as a
  JavaScript template literal does: `"hi from ${alice}"`, `"${event.pubkey}/keys"`. A `$` not
  followed by `{` is text, so `"${ x}"` is an error. When the statement runs, each interpolation is
  resolved as `$name.field` would be and replaced by the value's text if it is text, otherwise by the
  value as one line of JSON, as a script prints it (A14). The result is text, never a reference.

  Input that ends inside a `string`, `array`, `object` or an open `(`, or right after a `\`
  outside a string, is unfinished, not wrong; so every `"`, `(`, `{` and `[`, and a trailing `\`,
  continue. A chain broken over lines continues only inside an open bracket or after a `\`. Input that ends
  inside an `interp` is an error, since no line break can finish a path. At a terminal, Enter on
  unfinished input starts a new line of the same statement (Enter asks the parser; Alt-Enter
  always breaks the line). In a script the next line joins the statement after a line break; a script ending
  inside one fails with `line N: … is never closed` (A12). An unclosed `"` therefore takes the
  following lines into the string up to the next `"`. A prompt answer (A13) does not continue.
  So this continues at a terminal and works in a script:

  ```text
  $draft = EventBuilder::try_from({
    "content": "hello world",
    "created_at": 10000
  })
  ```

  The user offered `=> $variable` (2026-08-27) and then both `=> [variable]` and
  `bobPubkey = /command` (2026-09-09) as ideas; the grammar takes `$name = `. The field edits
  `$x.field = v` and `$x.field << v` of the 2026-10-27 grammar are deleted ("yes, remove field
  edits", 2026-10-28); see A76 for their replacements.
- A12. Terminal input runs interactively; any other input runs as a script, with statement
  display governed by A130, stopping at the first failing statement with `line N: message`
  (N its first line) on standard error and exit status 1, else exit 0. No pty is involved.
- A13. A call with fewer arguments than its function has parameters asks, at a terminal, for
  each missing one by its Rust name and type (`kind: u16`), and fails the line in a
  script. The reply is one expression (A11), converted like a typed argument (A70). This keeps
  the 2026-08-27 and 2026-08-28 rule that an omitted argument is asked for interactively and fails
  in a replay.
- A14. A script result selected for output (A130) prints to standard output as one JSON value on one line (keys
  and event ids as hex; the Bech32 encodings come from `fava_nip19`, A123); errors print to standard error naming the fava2 error. At a
  terminal only, results are indented and coloured (keys, text, numbers, null), errors are red,
  Tab completes the macro names at the start of a statement, `$` names from the bound variables, after `$x.` the methods and fields of `$x`'s
  value, the mounted modules and their items, bare or after `Path::` (A72), and the prompt shows
  the current account (shortened hexadecimal public key, or `fava` with none). The user approved a
  polished REPL with colours on 2026-08-28.
- A15. A script checks results with `assert_eq!`, `assert_ne!` and `assert!` (A48); a must-fail command is captured by a binding
  (A49). There is no `dump` of variables for an outside checker, which the user sketched on
  2026-08-27. Readback names the relay explicitly and checks its observed relay fact.
- A16. Every command fails after 30 seconds of execution, not counting time spent waiting for a
  human answer or password (A60, A129).
- A17. App-owned numbers retain event subscriptions across lines. A current-account author input
  is derived from `Fava::defaults()`' live state, rather than maintained as an app copy of account selection.
- A18. The account app mounts shared `/key generate` and `/account add-signer|select`, then its
  own `/status`, `/publish`, `/read`, `/follow` and `/changed`. It also mounts the shared
  `/event` commands (A73): signing names the account that signs. Publishing takes a signed event
  object (`/publish $event --relay URL...`). The user's `/login new alice`, `/login switch` were
  illustrations, not fixed command spellings. Under the object-shaped REPL the app mounts fava's
  modules and its own `account` module with `follow` only (A81).
- A20. **Changed by A87.** A read or a publication whose scope names no relays goes where the
  session's routers send it: fava-router-outbox, then fava-router-fallback, both installed empty
  when the session starts, so with neither given a relay it goes nowhere.
- A21. The account app follows the user's 2026-08-30 scope (account and what is immediately
  related: publishing with the account it names, a query that follows the current account across a
  switch). `/follow --kind <n>` subscribes with the authors as a live set of the current
  account; its script publishes as two accounts, follows one, switches, and checks the
  same subscription now shows the other's event and none of the first's. Selection drives
  `/follow` only; it does not choose the signer (A73). Profile work is not in
  the app (the plan the user agreed to on 2026-08-30 11:52 removed it): publishing with the
  account that signed and reading the relay's copy back use the shared `/event sign`, `/publish`
  and `/read`.
- A22. Signing requires a kind and treats no kind as special (2026-08-28: "no content kind
  should be treated special"): a draft without `kind` fails to sign with `MissingKind`.
- A23. Generated private-key material prints in full (2026-08-29, 2026-08-30); its field names
  and encodings follow A41.
- A24. An app keeps state that outlives a line (a live composition, say) in a variable or in a
  value of its own type (`Native::App`, A72). The engine keeps no app-specific field and no
  session state (A100 deleted `Session`, `State` and `Call::state`).
- A25. There is no `run.sh` (2026-10-28: "I don't want a run.sh -- delete it"). A person starts
  the REPL with `tools/fava-repl`; a showcase's script drives the same binary, piped
  into the launcher's fixture profile, and its test (`modules/<crate>/tests/scripts.rs`, A113)
  asserts the script completes with exit status 0 and nothing on standard error. Statement
  echo is chosen by the script under A130.
- A26. A replacement scenario fixes event timestamps so the intended winner does not depend on
  same-second ID ordering. `/scope apply
  --relay <url>...` is `Fava::apply` with `on_relays`, so an app whose subscriptions have no
  router asks a default relay. A script that needs an event to win or lose by time fixes
  `--created-at`, since it has no arithmetic.
- A27. The group-dependent reactive workflow is the account → follows → related groups →
  metadata/content chain. `simple-groups-followed` lists bookmarked OR administered groups and
  feeds bookmarked OR administered OR membered groups, with person attribution and explicit
  group hosts. Its terminal group-list presentation is A126; the ordinary native query and
  feed own its state and lifecycle ([Protocols](protocols.md) A30).
- A28. `replaceable-update` opens the author's kind-3 records through `Scoped::subscribe`, retains
  that observation, and passes the selected record's event to `follow` or `unfollow`. A built edit
  is immutable app intent: a replacement arriving before publish does not silently rebase it.
  Publishing finalizes the builder for the REPL's author (the scope's account, else the current
  account), signs it through the scoped signing operation and publishes the signed event
  through the same scope.
- A29. **Live publication demo (2026-10-25; rewritten for the object-shaped REPL, A83).**
  `publication-progress` publishes unsigned events with `Scoped::publish` and reads each one as
  the `Live<PublicationState>` of `Scoped::publication(id)`; the script waits on it with `wait!`
  and stops one with `stop_publication`. The state shows the signature, targets, exact relay
  answers, routing completion, stopping and any signing error. The real relay fixture exercises
  acceptance, refusal, routing and cancellation. Signing failure is `fava-publications`' own
  test: the REPL binds only `LocalSigner`, which does not fail. A pending unsigned event is
  awaiting a signature only while unstopped and without an error. The separate configurable
  published-success policy is not represented as durable terminality.
- A30. NIP-29 group creation, state, management, saved-group and multi-host behavior remain required
  as specified in [Protocols](protocols.md); raw generic event commands do not stand in for group
  semantics.
- A31. Current examples use the ordinary relay fixture and do not claim authentication support.
  Connection-owned challenge handling and app-selected policy remain the intended behavior in
  [Authentication](authentication.md).
- A32. The shared REPL owns line parsing, evaluation, values and their rendering (A68), argument
  conversion (A70), the macros (A71) and the bindings of fava's crates (A72). The session has no
  setup of the engine's: the init file builds `$fava` with fava2's own constructors (A100). The Rust helpers apps call (`collect_events`,
  `live_author_filters`, `wait_for_events`) stay while an app module uses them.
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
- A48. `assert_eq!(a, b)` and `assert_ne!(a, b)` evaluate both expressions and compare them
  as JSON values, as they print (A14), so `assert_eq!(1, 1)` holds and `assert_eq!("1", 1)` does
  not. `assert!(a == b)` and `assert!(a != b)` are the same two checks as Rust writes them, and
  `assert!(a)` holds when `a` evaluates to `true`. On success a macro prints the value of its
  left side (`true` for `assert!(a)`). Resolving a missing variable, field or index is an error,
  never a pass.
- A49. `$x = <expr>` binds `{error: true, message}` and continues the script when a function or
  method the expression calls returns `Err` (A68); the message is the error's `Debug` form, so
  `VerifyError::Id` reads `Id`. The first `Err` in a chain stops it. Errors the REPL raises itself
  (parse errors, an unknown name, a module not mounted, an argument that does not convert, a
  missing argument in a script, an unbound or moved variable, the 30 s deadline) end the script,
  and only `cmd!` and `run!` are bound (`$x = assert_eq!(..)` does not parse, A110, A118); a
  `cmd!` or `run!` that fails ends the script even under `$e =`. A failing line without `$x =` ends the script. Successes carry no `error` field.
- A50. `.count` after a list yields its length, so `assert_eq!($x.pending.count, 0)` checks that a
  list ends. Commands do not return hand-made count fields.
- A51. `/expect-failure` is removed. A must-fail case is `$e = <command>` followed by
  `assert_eq!($e.error, true)` and `assert_eq!($e.message, "<exact message>")`.
- A52. **One meaning per command (2026-10-27).** The user: "I do want commands to mean
  consistently the same thing; we shouldn't have the possibility of having one app defining what
  /event means and another defining it in a differetn way". Under A67 a name means one thing by
  construction: a fava item has one binding, in shared `e2e-repl` (A72), and an app's own
  functions live in a module named by the app's crate (`relay_query_routing_explorer::seed`), so
  no app can give a fava name, or another app's name, a meaning of its own. Not every app mounts
  every module.
- A67. **Three forms (2026-10-28 design).** The user's words are under "The object-shaped REPL" (Requested). Besides a
  `$x = ` binding, a statement is one of three forms:
  - `name!(...)` is the REPL's own: `assert_eq!`, `assert_ne!`, `assert!`, `wait!`, `help!`
    (A71), `cmd!` (A110) and `run!` (A118), the two macros that are bound. A `!` call is never a fava method or an app function, and no statement starts with `/`
    (a line that does is an instruction to the terminal, A85).
  - `Path::function(args)` calls an associated or free function of a mounted module (A72):
    `fava_event_builder::EventBuilder::new()`, or `EventBuilder::new()`, which looks the name up
    among the mounted modules (A72).
  - `$value.method(args)` calls a public method of the value's Rust type, with fava's name, fava's
    parameters in fava's order, and fava's result.

  Calls are expressions and chain (`EventBuilder::new().kind(1).set_content("hi")`); a line that is
  an expression prints its value. A call that waits (an `async fn`, or a returned `Future`) blocks
  its line until done, within the 30 s deadline (A16); there is no `.await`. `$fava` is an
  ordinary variable the init file binds to a `Fava` it builds (A100); a session starts with no name
  but the `--var` names (A98).
  Rust's prelude `drop` is the one function in scope that no module defines
  (A69). When a line needs something fava lacks, it is a fava gap (A75), never a REPL operation;
  the one exception is argument conversion (A70), which the user approved and which hides gaps 1
  and 6 of A75.
- A68. **Values (2026-10-28 design).** A variable holds one value: a value of a Rust type
  `e2e-repl` has a binding for (A72), or plain data (JSON from a literal).
  - A call's result maps as in Rust: `Ok(x)` is `x`, and `Err(e)` fails the line, captured by
    `$e =` (A49); `Some(x)` is `x` and `None` is `null`; `()` is `null`.
  - A binding renders its type as one JSON value; that is what the line prints. `Event` renders
    as its serialization; `EventBuilder` as its `Serialize`, the seven fields of an event
    `{ id, pubkey, created_at, kind, tags, content, sig }`, each unset one `null`
    ([fava-event-builder](event-builder.md) A7); a `PublicKey` as its hex and a
    `LocalSigner` as its private key hex (A111; until 2026-11-05 a `PublicKey` that was a line's
    whole value printed `{ npub, pubkey }`, from the user's 2026-10-27 request of `add-signer`'s
    result, "the result should show me npub: <npub1....> as well as pubkey: <hex-pubkey>", and a
    `LocalSigner` printed `{ private_key, public_key, nsec, npub }`, A41); a `Live<T>` as its current
    `T`; an enum or a nested `Result` in serde's externally tagged form, so a unit variant is its
    name (`ReqState::Pending` is `"Pending"`) and `ReqState::Closed` is
    `{ "Closed": "<message>" }`.
  - `.name` reads a field: the Rust value of a public field where the type has one (so
    `$p.snapshot().record.is_terminal()` calls a method on it), else the field of the rendering
    (`$sub.events`). `.N` indexes a list and `.count` is a list's length (A50). A
    read gives the value when it runs, so a subscription's events or a `Live` show their
    current state; there is no operation that copies a value, since a read is the Rust value and
    a variable keeps what it was bound to (A71).
    Whether a public Rust field may be assigned is open (A78). Keys read as hex wherever they
    show or compare (`assert_eq!`, interpolation), so `$event.pubkey == $alice` holds
    whether each side is a `PublicKey` or its hexadecimal text (the user: "public key is
    ALWAYS hex").
  - A call whose result type has no binding fails naming the type; the fix is the binding.
- A69. **Calls and ownership (2026-10-28 design).** The user: "yes, switch interfaces to
  whatever is rust-idiomatic". A receiver and an argument are passed as their Rust signature
  takes them:
  - `&self`, `&mut self` and `&T` use the bound value itself; variables are mutable.
  - `self` and `T` take a clone when the type is `Clone`: `$d.kind(1)` prints the new builder and
    leaves `$d` as it was. When a line is only a by-value method call on a variable and the result
    has the variable's type, it also prints `not bound: $d is unchanged; $d = $d.kind(1) keeps
    it`. Chaining needs one binding: `$d = $d.kind(1).tag_pubkey($alice)`.
  - A value whose type is not `Clone` (a `Subscription`) is moved, as in Rust: the variable is
    then unbound, and using it fails `$sub was moved on line N`.
  - `drop($x)` moves `$x` and drops it. A subscription ends this way once no value it returned
    that keeps it alive (`requests()`) is still bound. `$sub.close()` and
    `$sub.stop()` end it while such values are still bound ([fava](fava.md) A24, A75 item 3).
  - `$y = $x` clones a `Clone` value and moves any other, as `let y = x` does. A clone of a
    handle (`Scoped`, a `Live`) shares its owner's state, as in Rust.
  - **Arrays and objects (2026-11-04, agent decision with the prepared-router list).** Evaluating
    a plain array or object literal moves nothing: its value carries, with each non-`Clone`
    element, the variable it came from (a pending origin), nested literals included
    (`[$app, $outbox]`, `{r: $app}`). Only an assignment or a by-value call consumes the value
    and moves those variables, and only after every element is checked: a line that fails
    (`[[$app], $typo]`) leaves every variable in it bound, and a variable repeated in one literal
    (`[$app, $app]`) is rejected before anything is moved. A bare expression statement prints its
    value without moving. Consuming a non-`Clone` field or list index (`$x.field`, `$x.0`) moves
    its owning variable: there is no partial-field ownership. The rule is bounded to aggregate,
    field and index ownership; an arbitrary call that fails halfway is not rolled back.
- A70. **Arguments convert to the parameter's type (2026-10-28 design).** The user: "yes, we
  don't need to make it super verbose on the repl". Each parameter's binding converts its
  argument:
  - a `LocalSigner` to an `Arc<dyn Signer>` parameter (`Scope::with_signer($alice_signer)`); an
    account is a `PublicKey`, written `$alice_signer.public_key()`, since fava has no `Account`
    type (the agent had proposed passing an account where a `PublicKey` is expected and the user
    answered "yes, we don't need to make it super verbose on the repl", 2026-10-28, under
    Requested);
  - text to `RelayUrl`; to `PublicKey` from hex, `npub` or `nprofile`; to `EventId` from hex,
    `note` or `nevent`; to private-key bytes (`[u8; 32]`) from hex, `nsec`, or `ncryptsec1…`,
    which asks for a password (A60). `fava-nip19` and `fava-nip49` decode;
  - a number to `Timestamp`, or an integer type that holds it;
  - a filter literal to a `Filter`, and a list of them to `Vec<Filter>`, read by `subscribe` and
    `query` (A97, A99);
  - an array of strings to a `Tag`; an array to `Vec<T>` or `impl IntoIterator<Item = T>`, item
    by item;
  - a value of the parameter's type, or one its `impl Into<T>` accepts, passes as it is; `Arc<T>`
    and `Arc<dyn Trait>` wrap it, so `with_signer($signer)` needs no `Arc::new`
    (A75 item 1);
  - `null` to an `Option<T>` parameter is `None`; anything else is `Some` of its conversion.
  - A struct literal's field (A11) converts by its Rust type like a parameter, and the error
    names it as `argument `field: Type``.

  No other conversion exists: a draft where an `Event` is expected fails naming `EventBuilder`.
  A failed conversion is the REPL's error, naming the parameter and its Rust type; it ends a script
  even under `$e =` (A49), except the password case of A60.
- A71. **Macros (2026-10-28 design).** The user: "can't we remove /expect, /wait and that stuff in
  favor of a repl module so it would be expect(....)", then, of the agent's recommended Rust-style
  macros, "ok, cool" (Requested). A macro `name!(args)` takes its arguments as unevaluated
  expressions and decides which to evaluate and when; that is why a plain function cannot do the
  job (`wait!` evaluates its condition again on every change, `assert_eq!` sees both sides). The
  macros are always available, as Rust's standard macros are, and are a statement of
  their own (A11). They are the REPL's own and no fava operation: `assert_eq!`, `assert_ne!` and
  `assert!` take Rust's names, `wait!` and `help!` exist only here, and `cmd!` (A110) runs a shell
  command. The slash built-ins are not in
  this language; the terminal's `/hide`, `/collapse` and `/expand` are not statements (A85, A121).
  - `assert_eq!(a, b)` and `assert_ne!(a, b)`, `assert!(a == b)`, `assert!(a != b)` and
    `assert!(a)` (A48).
  - `wait!(<expr> == <expr>)` and `!=` evaluate as `assert!` does. While the comparison fails, the
    line waits for a change of any `Live` the evaluation read (a `Live` value, or a binding field
    backed by one, such as a subscription's `events`) and evaluates again. It returns when the
    comparison holds; it fails when a `Live` it waits on closes, when the evaluation read no
    `Live` (`nothing in this line can change`), or at the 30 s deadline, showing the last value.
    It is the loop an app writes over `snapshot()` and `changed()` ([fava-live](live-values.md)
    A12), and calls no fava operation. Whether fava should own this wait is open (A78). `wait!`
    arrived with the first `Live` binding (A77 step 2, A79).
  - There is no `inspect!`: a line that is an expression prints its value (A67), and a field
    read is the Rust value (A68), so a copy would freeze nothing that `$x = <expr>` does not. The
    user's list "/expect, /inspect, etc" named it before the object-shaped language gave every
    expression a printed value.
  - `help!()` lists the forms and the mounted modules; `help!(Path)` and `help!($x)` list an
    item's or a value's functions and methods with their Rust signatures and doc lines (A72).
    `help!(EventBuilder)` reaches an item by its bare name.

  A macro never captures under `$e =`: it is not an expression. A macro asks for nothing: an
  argument it lacks, or one of the wrong shape, is a parse error naming the macro's form (the
  slash built-ins asked for a missing operand at a terminal; a parenthesised argument list has no
  place to ask).
  `assert!($e.verify().is_ok())`, the user-agreed shape, has no `is_ok()` to call: a `Result` is
  not a value (A68), so a script reads `$e.verify()` as `null` for valid and `assert_eq!($e.verify(), null)`
  (or `$v = $e.verify()` and `assert_eq!($v.message, "Id")`) for the failure.
- A72. **Modules (2026-10-28 design).** The user: "we could have like "modules" that
  make dsl available in the repl … use fava_event_builder::EventBuilder".
  - A module is the bindings of one crate's public items, named by the crate's Rust name
    (`fava_event_builder`). The bindings of fava's crates live in `e2e-repl`; no fava crate knows
    the REPL. An app's own functions are a module named by the app's crate
    (`relay_query_routing_explorer`), kept in the app ("app helpers become modules").
  - A binding is Rust that calls the item: one forward per function or method that converts the
    arguments (A70) and renders the result (A68), carrying the item's Rust signature and one doc
    line for help and completion. A change to fava's API breaks the forward when it compiles, so a
    binding cannot drift from fava.
  - An app lists the modules it mounts; that list replaces its clap command enum. (It once also
    listed `event_cache` and `configure`, deleted by A100.) Every mounted module's types and functions are in scope by their bare name from the
    first line, and `module::Item::f()` also works (2026-10-29: `use` is deleted; the user's words are
    under "Mounted modules are in scope without `use`"). A name two mounted modules export fails
    only when used, naming both: ``follow is in account and fava_follows; write the full path``.
    A first name that is neither a mounted module nor a mounted item is
    ``no module or item is named `X`; `help!()` lists the modules``. A script starts with the `--var`
    names and whatever the init file (A100) bound, `drop`, the macros (A71) and every mounted item.
  - Mounting decides only which names resolve. A value's methods are callable
    whatever crate its type is from, as inherent methods are in Rust, so `$fava.scoped(..)` works
    in every app.
  - Help and completion come from the bindings (A14, A71).
- A73. **Keys, accounts and events (2026-10-28 design).** These replace the shared `/key`,
  `/account` and `/event` commands, the field edits and their tagging rules. The behaviour is
  fava's:
  - `LocalSigner::generate()` makes a key and its signer; `.public_key()` is its account, a
    `PublicKey`. `LocalSigner::try_from(<hex, nsec or ncryptsec1>)` imports one: the REPL converts the text to
    the `[u8; 32]` that `TryFrom<[u8; 32]>` takes (A70), and an invalid key is the returned error.
    fava keeps no registry of accounts: the script holds its signers in variables.
    `$fava.apply(Scope::new().with_signer($alice_signer))` makes one the default signer and
    changes the default scope; nothing else selects an account.
  - `EventBuilder::new()`, `EventBuilder::try_from(<json>)`, `EventBuilder::from($event)` and
    `EventBuilder::reply($parent)` make drafts; `.kind`, `.content`, `.created_at`, `.id`,
    `.pubkey`, `.sig`, `.tag`, `.tags`, `.tag_pubkey` and `.tag_event` build them, and the
    builder chooses every row ([fava-event-builder](event-builder.md) A3, A10, A11, A13, A14,
    A16, A19). The user's `EventBuilder::from({ .. })` is written `try_from`, as in Rust, so a
    `from` with an object is not a second spelling.
  - `$d.finalize($pubkey)` returns the unsigned `Event` (failing `MissingKind` without a kind,
    A22). Signing takes the draft: `$scoped.sign($d)` finalizes it as the scope's signer, keeps the
    fields the draft sets, and returns the event signed. As a named account:
    `$fava.scoped(Scope::new().with_signer($alice_signer)).sign($d)`. Through the default scope
    (the user, 2026-10-27: "obviously when no account is provided it uses the default fava scope
    (i.e. fava.default().sign(event))"): `$fava.default().sign($d)`. With no default signer,
    signing fails `NoSigner`. A failed signing leaves the bound draft as it was. Since 2026-10-28
    `Scoped::sign` also takes an `Event`, which becomes a fresh draft (author, time, id and
    signature replaced), so an event of another author is re-authored rather than rejected
    ([fava-signer](signer.md) A3 still binds `Signer::signature`, which no binding exposes).
  - `$e.verify()` is `Event::verify`: `null` when valid, else `Id`, `Unsigned` or `Signature`
    (`$v = $e.verify()`, `assert_eq!($v.message, "Id")`).
- A74. **Scopes, subscriptions, relays, routers and publications (2026-10-28 design; the
  `Scope`, `Scoped`, `apply`, `scoped` and `default` bindings below were replaced on 2026-11-02 by
  chained relay settings on `$fava.subscribe`, `$fava.publish` and `$fava.query`, with `LocalSigner`'s
  `sign` for signing as a signer that is not logged in, and `--relay <url>` for the `AppRouter` the
  REPL installs at startup (replaced on 2026-11-03 by `--app-router-relay`, [routing](routing.md) A33, and then by the session's settings, A98, and then by the init file, A100): [fava-scope](scope.md) A28, "As built (build step 10)").** These
  replace `/scope`, `/subscribe`, `/wait $sub`, `/close`, `/relay`, `/router` and the apps'
  publishing commands.
  - A scope is `Scope::new()` with `with_signer`, `with_on_relays`, `with_exclusive_relays` and
    the rest of [fava-scope](scope.md) A24 and A25, and prints from its getters: `use_relays` and
    `on_relays` are `Option`, `null` where inherited; `account` (a public key) and `exclusive_relays` are
    `Setting`, printed by A68's enum rule as `"Inherit"`, `{ "Set": .. }` or `"Clear"`. `$fava.apply($scope)` changes the defaults; `$fava.scoped($scope)` and
    `$fava.default()` return `Scoped` handles.
  - `$scoped.subscribe(<filters>)` returns the `SubscribeBuilder` (A91), and its `.start()` takes
    no callbacks: the REPL has no closures, and `start` attaches the REPL's collector
    (`collect_events`). It is the one binding whose behavior differs from fava's
    (fava A20 keeps event collections with their consumers). `start()` returns the `Subscription`
    with the events collected: `requests()` is fava's; the fields `events` (the held
    `Event` values, newest first, so `$sub.events.0` passes where an `Event` is expected),
    `event_count` read the collection's `Live`, and `heard` reads what the subscription's
    callbacks heard (A66). It prints
    `{ heard, event_count, events }`. `drop($sub)` closes it and releases its relay requests; the
    variable is gone, so no closed state is read.
  - A relay's answer is awaited with `wait!($sub.heard.eose == [$relay])`, and a count with
    `wait!($sub.event_count == 2)`. `assert_eq!($sub.event_count, 0)` after the first proves
    absence. After a relay's `CLOSED` the first waits to the deadline and shows the relay and
    its message under `heard.closed`.
  - The relay pool is `$fava.pool()`. `.relays()` prints every relay the pool holds, ordered by
    URL, each `{ relay, connected, connect_error, subscriptions }` (`connect_error` is the
    failure text or null, [relays](relays.md) A41), with each subscription
    printed as its own `RelaySubscription` value, its `progress` nested ([relays](relays.md) A39);
    it creates and connects nothing. `$doc = $fava.pool().relay($url).nip11()` reads a NIP-11 document,
    awaited with `wait!($doc != null)`.
  - The explorer's `configure` installs `OutboxRouter` then `FallbackRouter`, both empty
    ([routing](routing.md) A29; since 2026-11-03 only the routers the session's settings name, A33, A98; since the same day the routers a script installs itself, A100), and
    `$outbox_router` and `$fallback_router` (also `$fava.router("OutboxRouter")`) are their handles:
    `$outbox_router.add($url)` is the user's "outbox.add(<relay>)" (2026-10-28) and
    `.relays()` reads them.
  - Publishing is `$id = $scoped.publish($event)`, read with `$p = $scoped.publication($id)` (a
    `Live<PublicationState>`), awaited with `wait!` on what the script checks
    (`$p.snapshot().record.is_terminal() == true`), and stopped with
    `$scoped.stop_publication($id)`.
- A75. **Fava gaps the REPL shows (2026-10-28).** Under the user's rule that what is uncomfortable
  here is feedback for the fava crates (Requested), each item is what a REPL line, or the Rust an
  app writes, has to carry. None is filled with a REPL operation; each waits on a fava decision.
  1. `Scope::with_signer` takes `Arc<dyn Signer>`, so every app writes `Arc::new(..)`; the
     REPL's conversion hides it (A70). Candidate: `with_signer(impl Signer + 'static)`.
  2. Waiting on a `Live`: fava-live has no wait (the user kept combinators out on 2026-09-15);
     the REPL spells the app's loop `wait!` (A71). The user's `wait_until_eose(500)` is open
     (A78).
  3. Closing a `Subscription`: filled. Drop could not end a subscription while a value it
     returned was still held, so the user asked for `close()` (relay REQs only) and `stop()`
     (everything), both on `&self` ([fava](fava.md) A24; Requested, "Ending a held
     subscription"). This replaces the earlier reading that `close()` would be a second way to
     do what drop does.
  4. **Closed 2026-11-03 by the live `Filter`** (A95): `Filter::new().kinds(1).authors(follows($fava, ..))`
     is a REPL line, exercised by `showcase/feed-following`. `account::follow` and
     `subscriptions::query` (with its `Query` and `set_author`) are deleted; A95 and A96 say what
     replaced each. It was: authors that follow the current account or a follow list need
     `Live::map` with a closure (`live_author_filters`), which no REPL line can write. The
     account app's `/follow` and the explorer's `query` stayed app-module functions until fava had
     the reactive filter the user asked for ("authors: the current user's follows",
     `docs/notes/wanted-capabilities.md`). Proposed 2026-11-02 ([fava](fava.md) A29,
     [Protocols](protocols.md) A28, [fava](fava.md) A32): the account
     module's `defaults().map(..)` becomes `fava.default().account()`, `follows` takes it as it is,
     and `Filter::new().kinds(k).authors(live)` is a method chain a REPL line can bind, so
     `live_author_filters` goes and this item closes when that lands. Found
     then: `live_author_filters` builds `authors: []` for a signed-out account, which today reads
     every author ([fava-primitives](primitives.md) A19).
  5. Which relays showed an event: `Scoped` returns no `EventWithRelays`; the explorer's
     `sent` and `occurrences` read the event cache the app built itself. They did not wait for
     a relay-information API: `sent` and `occurrences` were deleted as redundant (A108, A109).
  6. Resolved 2026-10-28: a private key from text is `LocalSigner::try_from(fava_nip19::decode(nsec)?)`
     or `LocalSigner::try_from(fava_nip49::decrypt(ncryptsec, password)?)`
     ([fava-signer](signer.md) A8). The REPL's `LocalSigner::try_from` binding converts hex,
     `nsec` and `ncryptsec1` text (A70) to the bytes `TryFrom<[u8; 32]>` takes.
  7. Resolved 2026-10-28: signing a draft no longer names the account twice;
     `Scoped::sign(draft)` takes an `EventBuilder` (or an `Event`, which becomes a fresh draft)
     and finalizes as the scope's signer ([fava](fava.md) A22, [fava-signer](signer.md) A10). The
     `Scoped.sign` binding takes the same `EventBuilder` or `Event`, and the e2e scripts pass
     drafts.
  8. Every app that needs a subscription's current events writes its own collector
     (`collect_events`). fava A20 and the user's 2026-10-22 ruling keep collections with
     consumers; listed because it is why `subscribe` is the one binding unlike fava (A74).
  9. Mentions: `fava-event-builder`'s `content!` macro (`content!("hello {}", bob)`, the user's
     own DSL of 2026-08-19 in [Boundaries](boundaries.md)) is a macro, and a macro cannot be bound
     as a function. No current script uses mentions. Candidate: a function form of `content!` in
     `fava-event-builder`; a `!` call is the REPL's own (A71) and never a fava operation, so the
     REPL has no way to write mentions until one is chosen.
  11. A replaceable event reached a subscription's `on_change` as `Removed` then
      `AddedOrUpdated`, so a collection of one replaceable event read empty between them: a
      script's `wait!($sub.events.0.id == $new.id)` ended with `0 is past the end` (observed in
      `query.txt` while the follow list was replaced). Resolved 2026-10-28: a replacement is one
      change listing both ([fava-observations](observations.md) A15).
  12. A dropped `Subscription` releases its relay request after the drop: the REQ stays in
      `Relay::subscriptions()` with fewer holders until its `CLOSE` is written ([relays](relays.md)
      A39), so a script waits on the pool (`wait!($fava.pool().relays().0.subscriptions.count
      == 0)`) instead of reading it at once.
  13. A script asks which relays a routed read reached by waiting on `requests().count` and the
      pool's REQs: `requests()` is ordered by URL, which the fixture's random ports make
      unpredictable, and the REPL has no list-membership operation (fava has none to bind).
  (Item 14, the id serialization, is closed by publications A42, A83. Item 15, writing
  `Nprofile`, `Nevent` and `Naddr` from fields, is closed by the grammar's struct literal, A11.)
- A76. **Migration (2026-10-28 design).** Each current line and its replacement. `use` lines of the 2026-10-28 design are
  omitted. `R` is a relay URL, `K` a public key.

  | Current line | New line |
  | --- | --- |
  | `$k = /key generate` | `$k = LocalSigner::generate()` |
  | `$a = /account new` | `$a_signer = LocalSigner::generate()`, `$a = $a_signer.public_key()` |
  | `$a = /account add-signer $k.private_key` | `$a_signer = $k`, `$a = $a_signer.public_key()` |
  | `/account add-signer ncryptsec1…`, `Password:` | `LocalSigner::try_from("ncryptsec1…")`, `Password:` |
  | `/account select $a.pubkey` | `$fava.apply(Scope::new().with_signer($a_signer))` |
  | `/status` (`account`) | `$fava.defaults().account()` and the script's own variables |
  | `$e = /event new` | `$e = EventBuilder::new()` |
  | `$e = /event from {..}` | `$e = EventBuilder::try_from({..})` |
  | `$e.kind = 1`, `$e.content = "hi"` | `$e = $e.kind(1).set_content("hi")` |
  | `$e.created_at = 10000` | `$e = $e.created_at(10000)` |
  | `$e.tags << ["client", "repl"]` | `$e = $e.tag(["client", "repl"])` |
  | `$e.tags << $alice`; `$e.tags << $note` | `$e = $e.tag_pubkey($alice)`; `$e = $e.tag_event($note)` |
  | `$e.tags = [..]`, `$e.kind = null` (a draft) | none: `EventBuilder` has no method that replaces tags or clears a kind; the script builds the draft again |
  | `$event.id = ..`, `$event.sig = null` (a finished event) | none: build the event with the fields preset, `EventBuilder::try_from({"id": X, "kind": 1}).finalize(K)` or `EventBuilder::new().kind(1).sig($other.sig).finalize(K)`; an unsigned event is one never signed; `EventBuilder::from($event)` derives a new event from one ([fava-event-builder](event-builder.md) A16 to A19) |
  | `$r = /event reply $note` | `$r = EventBuilder::reply($note)` |
  | `/event sign $e $alice` | `$e = $fava.scoped(Scope::new().with_signer($alice_signer)).sign($e)` |
  | `/event sign $e` | `$e = $fava.default().sign($e)` |
  | `/event validate $e`; `$v = /event validate $e` | `$e.verify()`; `$v = $e.verify()` |
  | `/scope apply --relay R` | `$fava.apply(Scope::new().with_on_relays([R]))` |
  | `$s = /scope new --exclusive-relay R --account K` | `$s = Scope::new().with_exclusive_relays([R]).with_signer($k_signer)` |
  | `$sub = /subscribe --scope $s {..}`; without `--scope` | `$sub = $fava.scoped($s).subscribe({..}).start()`; `$fava.subscribe({..}).start()` |
  | `/wait $sub` | `wait!($sub.heard.eose == [R])` |
  | `/wait $sub --event-count 2` | `wait!($sub.heard.eose == [R])`, then `wait!($sub.event_count == 2)` |
  | `/expect $sub.eose == true` | `assert_eq!($sub.heard.eose, [R])` |
  | `/expect a == b`; `/expect a != b` (any app) | `assert_eq!(a, b)`; `assert_ne!(a, b)` |
  | `/help`, `/help P`, `/help $x` | `help!()`, `help!(P)`, `help!($x)` |
  | `/close $sub` | `drop($sub)` |
  | `/read $id --relay R` (`account`) | `$r = $fava.scoped(Scope::new().with_exclusive_relays([R])).subscribe({"ids": [$id]})`, `wait!($r.event_count == 1)` |
  | `/follow --kind 1 --relay R` (`account`) | `$f = $fava.subscribe(Filter::new().kinds(1).authors($fava.current_pubkey())).only_on_relays([R]).start()` (A75 item 4, A95) |
  | `/changed $f $e` (`account`) | `wait!($f.events == [$e])` (A81; `$f.events.0.id` fails on an empty list) |
  | `/publish $e --relay R` (`account`) | `$id = $fava.scoped(Scope::new().with_exclusive_relays([R])).publish($e)` |
  | `/event publish "c" --kind 1 --as K --relay R` (explorer, `replaceable-update`) | `$s = $fava.scoped(Scope::new().with_signer($k_signer).with_exclusive_relays([R]))`, `$e = $s.sign(EventBuilder::new().kind(1).set_content("c"))`, `$id = $s.publish($e)`, `wait!($s.publication($id).snapshot().record.is_terminal() == true)` |
  | `/publication publish ..` (`publication-progress`) | `$id = $s.publish(EventBuilder::new()..finalize(K))` with the author's signer in the scope: without it `publish` fails at once with `NoSigner` |
  | `/publication show N`; `/publication stop N` | `$s.publication($id)`; `$s.stop_publication($id)` |
  | `/publication wait N` | `wait!` on the condition the next line checks |
  | `/follow winner K E` (`replaceable-update`) | `$w = $fava.default().subscribe({"kinds": [3], "authors": [K]}).start()` and `wait!($w.events == [$e])` (A82) |
  | `/follow add K k1 k2`; `/follow remove K k1` | `$edit = FollowList::from($w.events.0).follow(k1).follow(k2)`; `FollowList::from($w.events.0).unfollow(k1)` (A94) |
  | `/follow publish N --relay R [--created-at T]` | `$fava.publish($edit)`; `--created-at T` is `$edit.created_at(T)` before publishing (A94) |
  | `/relay list`; `/relay show R` | `$fava.pool().relays()` |
  | `/relay document R` | `$doc = $fava.pool().relay(R).nip11()`, `wait!($doc != null)` |
  | `/relay sent R --id X` | `sent(R, {"ids": [X]})` (explorer module, A75 item 5; deleted, A109) |
  | `/router list`; `/router outbox add R` | `$outbox_router.relays()`, `$fallback_router.relays()`; `$outbox_router.add(R)` |
  | `/seed ..`; `/query open ..`, `/query author ..`, `/query wait ..` | `cmd!("nak event ..")` (A110); `$fava.subscribe(Filter::new().kinds(1).authors(follows($fava, K))).only_on_relays([R]).start()`, `wait!` on its events (A75 item 4, A95, A96) |
  | `/route open ..`; `/route wait ..` | `$fava.default().subscribe(..).start()`; `wait!` on its events, then `$sub.requests()` for the relays asked |
  | `$e = ..` checks of the REPL's own messages (a draft passed as an event, a second `/close`, an unknown publication number, an account operand appended to a non-`tags` field) | deleted: under A49 the REPL's own errors end a script and are not captured, a moved `$sub` cannot be closed twice, and `$s.publication(..)` of an unknown id is `null`. The no-account cases stay capturable as fava's `NoSigner` from `sign` |
- A77. **Implementation order (2026-10-28 design).** Each step lands with its scripts passing
  and deletes what it replaces. Apps not yet converted keep running through their own entry
  point (A79).
  1. The engine: grammar (A11), evaluation, values, ownership, conversion and modules
     (A67 to A70, A72), `$fava`, the macros `assert_eq!`, `assert_ne!`, `assert!` and `help!`
     (A71; `wait!` came with step 2), completion from bindings; bindings for `fava` (`Fava`, `Scoped`, `Scope`),
     `fava_signer_local`, `fava_event_builder` and `Event`. `event-builder` converts whole, its
     README too, with `event-builder-tampering` building its events through the builder (A78). Field
     edits are deleted.
  2. `relay-query-routing-explorer` (landed): `subscribe`, `Subscription`, `Live`, `drop` and
     `wait!` (A71, A74), `fava_relay_pools` and `fava_relay` bindings, and the explorer module
     (`seed`, `sent`, `query`, `outbox`, `fallback`; `occurrences` was deleted by A109, `seed` by A110). `/subscribe`, `/wait`,
     `/close`, `/relay` and `/router` are deleted, with `Native::Once`, which existed to test
     moves until `Subscription` did. See A79 for how it was built.
  3. `account`, with its module's `follow` (landed, A81).
  4. `replaceable-update`, with `fava_follows` bindings; `/scope` is deleted (landed, A82).
  5. `publication-progress`, with the publication bindings (landed, A83). Then the shared `/key`,
     `/account` and `/event` commands, clap, `Commands`, `Objects`, `ObjectRef` and
     `parse_object` are deleted, along with `Session::signers`, `add_signer`, `signer` and
     `accounts` in `examples/crates/e2e-repl/src/run.rs`, which existed only for slash commands
     naming accounts by public key, and `e2e-repl`'s README is rewritten. Done.
  6. The NIP-19 proposal (A42 to A47) is rewritten as a `fava_nip19` module (landed, A93).
- A78. **Open: the user's decisions (2026-10-28).**
  - Whether waiting stays the REPL's `wait!` (A71) or becomes a fava method, as the user's
    `$sub1.wait_until_eose(500)` sketched; the user kept wait combinators out of fava-live on
    2026-09-15.
  - Answered 2026-10-28 (Requested): `$event.field = value` is not added; the event builder sets
    every field, including `id` and `sig`, and `finalize` keeps them
    ([fava-event-builder](event-builder.md) A16 to A21). `event-builder-tampering` builds its `Id`,
    `Unsigned` and `Signature` cases that way.
- A79. **Step 1 as built (2026-10-28).** Where A67 to A77 leave a detail open, the engine does
  this, and a later step may change it:
  - `e2e_repl::run::<App>()` is the one entry point; the slash-command language and its
    `run_commands` ended with step 5 (A83).
  - `wait!` is not in step 1: no `Live` value is bound yet (A77 step 2). Step 1 as it landed
    first had slash built-ins; the macros replaced them the same day (A71, Requested).
  - The `not bound:` hint (A69) prints on standard output, on the line after the result.
  - A script prints each key sorted, so a draft prints `{content, created_at, id, kind, pubkey,
    sig, tags}` whatever order `EventBuilder` serializes in.
  - `Fava` prints as `"Fava"`, `Scoped` as `{ account }`;
    `LocalSigner::private_key_bytes()` returns hex
    text, and `LocalSigner::try_from` of a key the curve rejects returns the error value.
  - There is no `/inspect` (A71): a bare expression line prints the same thing. No `/` line
    exists in this language; the macros are statements that are not bindable: A11 puts `macro`
    outside `binding`.
  - Field reads (A68): `Event` is the one bound type with public fields, and `pubkey` is the
    only one whose type has a binding, so `$event.pubkey` is the `PublicKey` (`$event.pubkey.to_hex()`
    calls `fava_primitives::PublicKey::to_hex`, bound for this) and the other fields (`id`,
    `created_at`, `kind`, `tags`, `content`, `sig`) read as they print. A type with no public
    field (`EventBuilder`, `Scope`) reads the field of its rendering. A `PublicKey` and a
    `LocalSigner` have no fields (A123). A `PublicKey` prints as hex alone and inside another
    value, and `assert_eq!` compares and a string interpolates it as hex, so
    `assert_eq!($event1.pubkey, $alice)` holds.
  - A by-value argument or receiver is moved when the call returns `Ok` or `Err`, as in Rust. It
    is not moved when the REPL itself rejects the call (an argument that does not convert, A70).
  - `Scope::new()` works with no `use` (2026-10-29, A72). ``no module or item is named `X`;
    `help!()` lists the modules`` is
    for a name no module has (A87).
  - Text typed for a prompt the 30 s deadline abandoned is the next line the REPL reads, not
    lost.
  - Bindings cannot read how a forward uses an argument (a forward is a closure), so each
    function lists its receiver and parameters beside its Rust signature; a test holds the two to
    each other.
  - **Step 2 as built (2026-10-28).**
  - A `Live<T>` is a `LiveView` value: it reads as its current `T`, `.name` reads a field of that
    `T`, and its one method is `snapshot()`, which gives the `T` (`fava_live` module). `wait!`
    (A71) takes, for every value an evaluation produces, the cursors of the `Live` it is or holds
    (`Live::changes`, created before the value is read, so a change in between wakes the wait),
    waits for any, and evaluates again. A `Subscription` holds its collection's `Live`, so any
    read of `$sub` or of a field of it is watched; `FavaRelayPools::relays()` also watches each
    relay's `connection()` and `subscriptions()`. An evaluation error in a `wait!` (a missing
    index, an unbound variable) ends it like any other line: a `wait!` on `$sub.events.0.id`
    needs a collection that is never empty.
  - `Subscription` is the one non-`Clone` bound type: its binding is an `Arc` of the
    subscription and the collection, `is_clone` is false, and `drop($sub)` or a move releases it.
    `Native::Once` is deleted.
  - `Event`, `PublicationId` (printed as its 32 hex digits), `PublicationState` (its `record` field
    is the `PublicationRecord`, whose `is_terminal()` and `accepted_relays()` are bound) and
    `ReqState` (printed `"Pending"`, `"Active"` or `{"Closed": "<message>"}`) are the
    bound results; `requests()` prints each `RelayRequest` as `{ relay, connection, connect_error, filters,
    progress }` (`relay` the URL; `connection` and `connect_error` the status of the connection
    holding the REQ, [fava-subscriptions](subscriptions.md) A37) and
    a relay's REQ as `{ id, filters, holders, progress }`, `progress` being
    `{ state: "Pending" | "Active" | {"Closed": message}, eose }`. `nip11()` prints `null`,
    `{"Ok": document}` or `{"Err": reason}`.
  - An app's module is built with `Module::new`, `.function`, `.with_type`; a function converts
    its arguments with the `Call` accessors, and a value of a type the app defines is an
    `AppObject`, which is how the `feed` module returns its `Feed`. The first cut kept
    the session's `Fava`, the routers and the event cache in statics, because a function received
    only its call; A80 replaces that.
  - `seed(signer, relay, draft)` took the signing key and the draft as values and returned the
    signed event (deleted, A110); `sent(relay, filters)` was a cache read of A75 item 5 (deleted, A109).
  - A `wait!` that finds the comparison false and no `Live` read fails at once with `nothing in
    this line can change`, and the 30 s deadline error ends with the last value it found.
- A80. **An app module function got the session (2026-10-28 design; deleted 2026-11-03, A100).**
  The step-2 explorer kept its `Fava`, routers and event cache in statics because a function
  received only its call, so the call carried the session: `Call::fava()`, `Call::event_cache()`
  and `Call::state::<T>()`, filled by `App::configure`. A100 deleted them with the session: a
  function that needs the `Fava` or the cache takes it as an argument, and a value an app defines (`AppObject`) carries its own state.

  Interpreted: `Fava` exposes no accessor to its cache, so a function that reads the cache is
  given the one the script built `Fava` with.
- A81. **Step 3 as built (2026-10-28).** The `account` app is the object-shaped REPL with one
  module of its own:
  - `account::follow(kind, relay)` returns a `Subscription` (A74) on that relay whose authors are
    the default scope's current account: `fava.defaults().map(|d| d.account())` into
    `live_author_filters`. `$fava.apply(Scope::new().with_signer($bob_signer))` changes the
    authors of the same subscription and its relay demand. A76 wrote `follow(1)`; the relay is a
    parameter because the old `/follow` took `--relay` and the REPL's `Fava` installs no routers
    (A20), so the read has no other way to name one.
  - `wait!($f.events == [$e])` replaces `/changed`: the old command waited for the read to hold
    that one event and no other, and an index (`$f.events.0.id`) fails while the list is empty,
    which it is between the old author's event leaving and the new one arriving (A75 item 11).
  - `/status` is deleted with its `accounts` list, which only existed for slash commands naming
    accounts by public key. The script holds its signers in variables (A73), and
    `$fava.default().account()` reads the selection. The password terminal tests (deleted, A117) called
    `LocalSigner::try_from("ncryptsec1…")` (A60); the two tests that checked that
    a cancelled or wrong password "attaches nothing" now check that the call returns the error
    and the session reads the next line, since there is nothing to attach.
  - Publishing a signed event needs no signer in the scope: `$on_relay.publish($signed)` with
    `Scope::new().with_exclusive_relays([R])` is accepted by the relay.
  - Deleted with the app's use of them: the shared `/event` commands (`EventCommand`,
    `stored_event`, `src/event.rs` in `e2e-repl`), whose last consumer was this app.
    `/key` and `/account` went with step 5 (A83). `Call::kind` reads a
    number as a `u16` kind for an app's module function (A70).
  - Fava gap: none new. The reactive filter is A75 item 4.
- A82. **Step 4 as built (2026-10-28).** `replaceable-update` mounts `fava`, `fava_signer_local`,
  `fava_event_builder`, `fava_follows`, `fava_live`, `fava_publications` and `fava_primitives`, and
  defines no function of its own: `Follows`, `PublicationOptions`, `EventCommand` and the clap
  enum are gone.
  - `fava_follows` is the new binding in `e2e-repl`: `follow(base, keys)` and
    `unfollow(base, keys)` as free functions of the module (`follow` is also `account::follow`, so it is
    written `fava_follows::follow`). `follow`'s `base` is `null` for a new list.
  - `/follow winner K E` is `$list = $fava.default().subscribe({"kinds": [3], "authors": [K]}).start()` and
    `wait!($list.events == [$e])`; the comparison replaces the old command's "exactly this one
    list, signed" check, and `wait!($list.events.0.id == E)` would fail on an empty list (A75 item
    11). `/follow add` and `remove` are `follow($list.events.0, [..])` and
    `unfollow($list.events.0, [..])`, which the script reads as the draft (`$edit.tags.4.1`).
  - `--created-at` on `/follow publish` is the builder's `created_at` before `finalize`, so an
    unset time is stamped when the edit is signed, not when it is published. The script's
    "stamped now" check reads the signed event's `created_at`.
  - The race check waits for the late edit's publication to be terminal
    (`wait!($s.publication($id).snapshot().record.is_terminal() == true)`) before asserting that
    the list shown is still the rival; the old script asserted it with no wait, which a relay
    answer could not be shown to precede.
  - Deleted: the shared `/scope` command (`scope.rs`, `ScopeCommand`), whose last consumer was this
    app. `/key`, `/account` and `/event` went with step 5 (A83).
  - Fava gap: none new. A tag row with a key is written as `["p", $k.pubkey]`; `tag_pubkey` takes no
    relay hint, and the REPL has no `Tag` binding (a REPL binding, not a fava gap).
- A83. **Step 5 as built (2026-10-28).** `publication-progress` mounts `fava`,
  `fava_signer_local`, `fava_event_builder`, `fava_live`, `fava_publications` and
  `fava_primitives`, defines no function of its own, and keeps one Rust hook: `configure` installs
  a `FallbackRouter` router targeting the fixture's two relays, as before. The old language is deleted.
  Changed by A85: `configure` installs the `FallbackRouter` empty, so the app starts with no
  environment, and the app's module `publication_progress` has one function, `fallback()`, as the
  explorer's has (A74); the script gives it the fixture's two relays with `$fallback_router.add(..)` (it installs the outbox and fallback routers itself in its opening statements, A100).
  - Deleted from `e2e-repl`: `run_commands`, `Commands`, `Session`, `States`, clap and its
    workspace dependency, `KeyCommand` and `AccountCommand` (`/key`, `/account`), the object
    system (`Objects`, `ObjectRef`, `ObjectId`, `Binding`, `parse_object`), the slash-command
    parser and evaluator (`/expect`, `/inspect`, `$x.field = ..`), `Output` and its
    renderers, the clap tree completer, `wait_until`, `parse_public_key`, `parse_private_key`,
    `event_output` and `tags_output`. `Session::signers`, `add_signer`, `signer` and `accounts`
    went with `Session`. `Interpreter` had one implementor and became `Engine`'s own methods.
    `CommandError` stays as the error of a line. The helpers `collect_events`, `subscribe_on`,
    `wait_for_events` and `live_author_filters` stay, because the `account` and explorer module
    functions call them.
  - `/publication publish` is `publish` on a scope with the author's signer (A76). `show` is
    `publication(id)`, whose variable shows the current state on every read; `wait` is `wait!` on
    the condition the next line checks (`wait!($p.record.is_terminal() == true)`); `stop` is
    `$fava.default().stop_publication($id)`.
  - `PublicationState` and `PublicationRecord` print through their own `Serialize` (publications
    A42): the id as hex text, `answers` as an object keyed by relay URL holding serde's
    externally tagged `RelayAnswer`, and `signing_error` as its display text or `null`. A URL is
    not a `.field` path step, so the script checks `answers.count` (an object's member count when it
    has no member named `count`) and `accepted_relays()`. The old output's `pending` and
    `awaiting_signature` fields are not printed: `is_terminal()` and the event's `sig` say the
    same.
  - Dropped checks. The three unknown-number cases (`wait 999`, `stop 999`, `show 999`) have no
    equivalent, since the numbers were the app's aliases (A76). The unit test that drove a
    declining signer through the app's `wait_for_change` is deleted with that helper; signing
    failure is covered by `fava-publications`' own tests, and the REPL binds no failing signer.
  - The id serialization gap listed as A75 item 14 is closed by publications A42.
- A84. **The terminal front end (2026-10-28; the user's words are under "The terminal front
  end", Requested).** The interactive REPL runs on `ratatui`'s inline viewport, so the engine can
  later draw output that changes. Replaces `reedline` and the engine's own terminal, password and
  input-thread code.
  - One `Console` is the engine's only handle on input and output: lines, prompt answers,
    passwords and printing go through one request channel, served in order. Two servers answer
    it: the terminal screen for a person, and a reader of standard input for a script (which
    echoes each statement as `> line` and prints to stdout and stderr exactly as before).
  - The screen holds the entry being typed and its completion menu in the viewport; echoed
    lines, results, help and errors go above it into the real scrollback. One entry type serves a
    command line, a prompt answer and a password (masked). A command line continues while the
    parser reports unfinished input (Enter asks it; Alt-Enter always breaks the line), recalls
    prompt history with Up and Down (A140), completes with Tab (the only choice, else the shared prefix
    and a list that Tab cycles, Enter accepting the choice) from `LanguageCompleter`, and takes
    bracketed paste as one edit. Keys typed while a command runs wait for the next question;
    Ctrl-C then ends the program.
  - A key-reader thread reads terminal events a short poll at a time. ratatui asks the terminal
    where the cursor is when the viewport changes height and when the window resizes; the answer
    arrives on standard input, so those queries pause the reader. crossterm's `EventStream`
    cannot be used: it holds the event reader while it waits and its wake-up on drop makes the
    next query time out. The viewport leaves two rows of the window above it, because
    xterm-like terminals ignore a scroll region under two rows.
  - `examples/crates/e2e-terminal`, which ran a program on a pty of a given size and read its
    screen through `vt100`, and the terminal tests that used it (password entry, line editing,
    completion, paste, the viewport's height changes and a window resize) are deleted (A117).
- A85. **Live widgets (2026-10-28; the user's words are under "Live widgets", Requested).** At a
  terminal, a value that keeps changing is drawn and redrawn between the output and the prompt.
  - A widget belongs to a value type, not to a call. The binding of a type supplies it
    (`TypeBinding::with_widget`), beside the type's methods, so the code that owns the type's
    rendering owns its drawing; an app gives a type of its own a widget the same way. The
    engine and the screen know nothing about what a widget draws. A widget says its height,
    draws into the area it is given, lists the rows a person can select with each row's key
    actions, says when the value is over, and gives a one-line summary.
  - A line at a terminal with output enabled (A130) that binds a variable to a `Live` currently
    holding a type with a widget shows the widget in place of the value's JSON
    (A89 says where: a chip on the status bar,
    expanded into the card on request), and the widget follows the `Live`'s changes while the
    person types other lines. A line that only reads a variable (`$p`) prints it; `/expand` brings
    its widget back. Without the terminal screen, a result selected for output prints as JSON.
  - A widget's actions are ordinary lines, which it writes on the value's variable. A key runs
    the line as if typed: echoed, answered to the prompt and kept in the history, so an action
    has no second path into fava (one door). What was half typed comes back at the next prompt.
  - Superseded by A89: an unbound line whose value has a widget was once bound to `$w1`, `$w2`,
    ... and printed `not bound: its widget names it $w1`. A value bound to no variable now gets no
    widget. Binding a name to another value forgets its widget.
  - Layout (A89 moved the hint and added the bar): the viewport holds a blank row, the expanded
    cards in start order (the newest keep their rows when the window is short), the entry and its
    menu, the status bar and a dim hint row. A widget whose value is over leaves, and its summary
    (`$p: ...`) goes into the scrollback between blank rows at that moment, after the output of a
    line still running, and then scrolls with the rest. The animation ticks every 100 ms while a
    widget is on the bar; a value is read only when it changes.
  - Keyboard (A89 replaced Option+Up with Option+Down into the bar; the card rows' keys are as
    before): ↑ and ↓ move through the rows of the expanded cards; a listed key runs its action;
    Esc goes back to the prompt. Ruled by the user on 2026-10-28 (see the ledger): Cmd is not
    reliably delivered, so the gesture is Option. iTerm2 3.7 with Option on Normal sends it as
    `ESC [ 1;3 B`, with or without the kitty keyboard protocol, so the app pushes no keyboard
    flags. With Esc+ in iTerm2, or "Use Option as Meta key" in Terminal.app, it arrives as
    `ESC ESC [ B`, which crossterm reads as Esc, `[`, `B`; the key reader folds those three, when
    they arrive together, into Alt+Down (and `ESC ESC [ A` into Alt+Up). Terminal.app with
    defaults sends a plain `ESC [ B`, the same as Down, so there "Use Option as Meta key" must be
    on.
  - Slash lines at the normal prompt go to the terminal before the grammar. A134 adds the
    loaded client's aliases. A121 defines three shared widget instructions (A89 had two,
    `/show` and `/hide`): `/hide $p` takes the widget of `$p`'s value off the screen, `/collapse
    $p` puts it on the bar as a chip and `/expand $p` as a chip with its card. `$p` must be bound
    and hold the value a line showed a widget for (`/hide: $p never had a widget` otherwise). A
    script rejects `/collapse` and `/expand`; `/hide` is harmless headlessly (A121).
  - The publication card is `fava_publications`' widget for `PublicationState` (proposal A): a
    title bar with a status badge (awaiting signature, sending, delivered, partly delivered,
    refused, stopped, signing failed), a spinner and the seconds shown, the content, the
    signature and event id, a row per target relay, and a progress bar with
    `N of M relays answered`. A stopped publication's unanswered relay reads
    `not sent · stopped` and the bar `N of M relays answered · stopped`; a stop leaves the
    destination unsettled ([publications](publications.md) A14), so a late answer still turns
    the row. The title bar and each relay row offer `s stop` while delivery goes on:
    `$fava.default().stop_publication($p.record.id)`. A relay that refused a signed event offers
    `r retry`, publications A25's new publication of the signed event to that relay only, read
    as a live publication into `$p_retry` (A89) so it gets a chip and a card of its own:
    `$p_retry = $fava.default().publication($fava.scoped(fava::Scope::new().with_exclusive_relays(["R"])).publish($p.record.event))`.
    It needs `fava` mounted, as every app does. The summary says how it ended:
    `delivered to 1 of 2 relays (r refused: ..)`, `stopped after N of M relays answered`.
  - The REPL binding these lines needed: `PublicationRecord`'s public fields `id` and `event` read
    as the bound `PublicationId` and `Event` (A68's field rule), so they pass where fava takes
    them. No fava change.
  - `publication-progress` starts with no environment (A83):
    `tools/fava-repl`, then `$fallback_router.add(..)` or exclusive
    relays in a scope.
  - The pty tests of the card (the live redraw, the summary's place and scroll, selection and
    stop by key, the retry line, `/show` and `/hide` (since replaced by A121), the last rows and a resize) are deleted
    (A117). The engine's tests check the card's lines run as ordinary lines, that only a bound value has a
    widget and that a script rejects terminal-only slash lines.
- A86. **Relay pool and relay cards (2026-10-28; the user's words are under "Live widgets",
  Requested).** Two more widgets in the publication card's visual language (A85), sharing its
  palette and row drawing.
  - The pool card is `fava_relay_pools`' widget for `RelayMap`, the value
    `$fava.pool().relays()` holds. That `Live` now holds the `RelayMap` itself
    (`Native::RelayMap`), which prints as the same list as before, so scripts are unchanged. A
    title bar with a badge `N OF M CONNECTED`, the relay count, how many are connecting,
    retrying and disconnected, and the REQs on
    every wire; then a row per relay in the pool's order: its host, `connected`, `connecting`,
    `retrying` with the connection error, or `disconnected`, its REQ count. These are what
    fava-relay exposes: `connection`, `connect_error` and `subscriptions` (A101). It has no
    connection time, so the card shows none.
  - A relay row offers `o open`, the line
    `$relay_HOST = $fava.pool().relay("URL")` (A89: `HOST` is the host with every
    character a name cannot hold turned into `_`). `FavaRelayPools::relay` returns
    the pool's relay for that URL, so the line reads the relay the row shows; no binding was added.
  - The relay card is `fava_relay`'s widget for `Relay`: a badge with the connection state, the
    URL and the REQ count; the last connection error while the relay is retrying; the NIP-11
    document's `name`, `description`, `pubkey`, `contact`, `software`, `version`,
    `supported_nips` and `limitation` (the fields present), or that it is being fetched, or why
    there is none; and each REQ on the wire with its id, `pending`/`active`/`closed` (with the
    relay's message), EOSE, holders and filters. A line at a terminal whose value is a `Relay`
    asks the card what wakes it, and that first `Relay::nip11` call starts the fetch: the person
    asked for the relay's details, and the document is one. A script never fetches it this way.
  - A `Relay` is not a `Live`: it changes through `Live`s of its own. A widget can name the
    changes that wake its type (`Widget::changes`, empty by default, not asked of a value held in
    a `Live`); a line whose value is of a type whose widget names some draws it as A85 draws a
    `Live`. A relay's `connection`, `connect_error` and `subscriptions` are one list
    (`relay_changes`): `wait!` on a `Relay` wakes on them, the pool's `Live` wakes on every
    relay's, and the relay card adds `nip11`. `wait!` leaves `nip11` out because asking for it
    starts a fetch. Nothing polls.
  - Neither widget ends: the pool and its relays live as long as fava. Each stays on the bar
    until taken off, and every row offers `x hide`, which removes the widget (A121).
    The summaries, printed when the program ends with the chips on the bar:
    `$pool: 2 relays, 1 connected, 0 connecting, 1 retrying, 0 disconnected, 2 REQs (127.0.0.1:9: <error>)` and
    `$relay_relay_example: wss://relay.example connected, 1 REQ`.
  - Actions: fava offers no operation on a relay's REQ by id (a REQ closes when its last `Req`
    holder drops), so the relay card offers only `x hide`. `drop($sub)` on the subscription that
    holds a REQ closes it, and both cards follow.
  - The pty tests of the two cards (the empty pool, a row connecting and one failing, `o open`
    and the relay card with the fixture's NIP-11 name and an active REQ with EOSE, the REQ
    leaving both cards on `drop`, `/hide` and `x hide`, and the traffic history) are deleted
    (A117).
- A88. **Subscription card (2026-10-28; the user's words are under "Live widgets", Requested).**
  The third card of A85/A86, `Subscription`'s widget (`modules/fava/subscription_card.rs`),
  bound on the `fava` module's `Subscription` type. It draws only what fava exposes:
  - A badge from `Subscription::eose` (`waiting for eose`, `eose received`, `closed by relay` with
    the relay and its `CLOSED` message, `no relay requests` while it holds none), the number of
    relay requests and of events collected.
  - A row per `RelayRequest` from `Subscription::requests`: the relay's host, the REQ's state
    (`pending`, `active`, `closed` with the relay's message), its EOSE, `not connected` with the
    relay's `connect_error`, and the filters sent to that relay. fava keeps no filter on the
    `Subscription` itself, so the filters are the ones each relay was sent (routing can narrow
    them).
  - The events the REPL's collector holds, newest first: kind, author, age and content (first
    eight, then a count). The collector is the REPL's own (A74), so these are what
    `$sub.events` reads.
  - Nothing polls: the card wakes on the collector's changes, `requests()`, and each request's
    `progress`, `connection` and `connect_error`.
  - Actions: the title bar offers `c close REQs` (`$sub.close()`), `s stop` (`$sub.stop()`),
    `d drop` (`drop($sub)`, the language's) and `x hide`; a relay row offers `o open`, the line
    `$relay_HOST = $fava.pool().relay("URL")` (A86, A89), and `x hide`. One URL is one relay.
  - `drop($sub)` ends the card, and its summary says what it last showed:
    `$sub: dropped, 1 event, EOSE received, 1 relay request`. A `Live` taken from a
    `Subscription` is a holder, so the screen must not hold one: `Widget::kept` gives the screen
    a value that reads the subscription through a `Weak` and takes short-lived `Live`s from it,
    and `Collected`'s `Drop` tells the card, which keeps the last reading. Dropping the variable
    still closes the REQs.
  - An unassigned `subscribe` line gets no widget (A89), so the subscription drops at once, as it
    does in a script, and the line says so: `dropped: assign it to keep it open`.
  - Not shown, because fava exposes none: whether `close()` or `stop()` was called (after
    `close()` the card reads `no relay requests`; `stop()` leaves nothing to read), the
    filter as the caller gave it, a subscription's age, and per-relay event counts.
  - The pty test of this card (an unassigned `subscribe` is dropped and says so, a bound one is a
    chip with EOSE, `o open` reads the relay, and `drop($sub)` closes the REQ and leaves the
    summary) is deleted (A117).
- A89. **Status bar of minimized widgets (2026-10-29; the user's words are under "Live widgets",
  Requested).** Replaces where A85 to A88 put a widget. Terminal only; a script draws nothing.
  - **Which values.** Only a value a variable holds gets a widget: a line that binds
    (`$p = ...`) to a value whose type has one. A value bound to nothing is printed as before, with
    no widget, and does not register one. `$w1`, `$w2` naming and `not bound: its widget names it`
    are gone. A type whose value dies when dropped (a `Subscription`: its REQs close with its last
    holder) says so (`Widget::ends_when_dropped`), and the line that gives such a value and binds
    it to nothing adds `dropped: assign it to keep it open` after the printed value. Binding a
    name to another value takes the old value's chip off the bar with no summary.
  - **Widgets are chips first.** A widget starts as one chip on a status bar under the input. The
    bar holds the assigned widgets side by side in start order, one column apart, and wraps onto
    more rows when they do not fit on one. The widget draws its own chip: `Widget::chip` is a new
    required method of the trait, beside `draw`, and returns a few spans (foreground colours; the
    screen adds the chip's background). The screen frames it with a mark column and a trailing
    space and shows the variable's name (`$sub `) only on the focused chip, to save width. The
    chips use glyphs and numbers, not words:

    | widget | chip | glyphs |
    |---|---|---|
    | subscription | `◐ ↓37` | `◐◓◑◒` (turning) waiting for EOSE, `●` EOSE received, `✕` a relay closed its request, `○` no relay requests; `↓N` events collected |
    | relay | `● damus.io ⇄2` | `●` connected, `◌` connecting, `✕` retrying, `○` disconnected; host; `⇄N` REQs on the wire (A101) |
    | relay pool | `● 3 ◌ 1 ✕ 1 ○ 2` | relays connected, connecting, retrying, disconnected; a state with none is left out (A101) |
    | publication | `⠹ 1/2` | spinner while sending with relays answered/targets; `✓ 2/2` delivered, `◑ 1/2` partly, `✕ 0/2` refused, `■ 0/2` stopped (all count accepted over targets once over, answered while stopped), `✎` awaiting a signature, `✕` signing failed |

    A focused chip reads `$sub ◐ ↓37`. An expanded chip's mark column is `▾`.
  - **Expanded cards** render where A85 draws cards (between the output and the entry), in start
    order; several may be expanded; their rows' keys are unchanged. A card's `x hide` removes
    the widget (A121).
  - **Keyboard (one way in).** Option+Down at the prompt (no menu open) moves into the bar, onto
    the first chip. Left and Right move between chips, Enter expands or collapses the focused
    chip's card, `x` takes the chip off the bar (the value stays alive until its variable drops
    or is rebound; `/collapse` or `/expand` brings the chip back), Esc returns to the prompt. Up from a chip
    selects the rows of the expanded cards (the focused chip's own card first), where Up and Down
    move between rows, a row's listed keys run their lines, Down from the last row goes back to
    the chip, and Esc returns to the prompt. The agent chose Option+Down and removed A85's
    Option+Up: the bar is under the input, so Down is where it is, one gesture reaches every
    widget, and the cards (above the input) are reached from the bar. The user's "some
    combination to go down to them" asked for a combination; the key reader still folds
    `ESC ESC [ B` into Alt+Down (A85's Option notes apply).
  - **`/hide $x`, `/collapse $x` and `/expand $x`** (A121 replaced `/show` and `/hide`). `/hide`
    takes the widget off the bar and prints nothing; `/collapse` and `/expand` put it on the bar
    (it then stays even once its value is over, until hidden) as a chip or with its card. None
    prints a summary.
  - **Finishing.** When a value is over (a publication settles, a subscription is dropped) its
    one-line summary is printed into the output as A85 has it and its chip leaves the bar.
    Widgets that never end (the pool, a relay) print their summary only when the program exits.
  - **Viewport.** The viewport holds, top to bottom, a blank row and the expanded cards, the
    entry, its menu, the bar and one dim hint row (`⌥↓ status bar`; what the focus can do while
    focused). The entry and menu keep their rows first, then the bar and its hint, then the
    newest cards, as A85 kept the entry before the cards. The terminal constraints stand: the
    viewport is fixed by ratatui when its terminal is made and re-made when its height changes,
    every cursor query runs inside `Input::pausing`, and two rows of the window stay above it.
  - **Actions that open values.** A row's action line that reads a value into a widget now binds
    it: publication retry runs `$p_retry = ...` (A85), `o open` runs
    `$relay_HOST = $fava.pool().relay(..)` (A86). Rebinding the same name (a second retry)
    replaces the earlier chip.
  - **The pty tests** that drove the bar (the chip, its glyphs and counts, the hidden name,
    `/show` and `/hide`, ⌥↓ with the chips' keys, rows by Up, removal and the unassigned warning)
    are deleted (A117). The engine's tests check that only
    bound values have a widget and the screen's tests check the plan with a bar and the chip
    wrapping.
- A87. **One REPL, with showcases (2026-10-28; the user's words are under "One REPL, with
  showcases", Requested).** The six e2e apps had become lists of mounted modules plus a little
  app code, so they are one binary, `fava-repl` (`examples/fava-repl`), and the units the apps
  were are showcases.
  - **Layout.** `src/` is the engine (A10). `modules/` holds what a session mounts: `fava/`,
    `primitives.rs`, `live.rs` and `card.rs`, which every showcase uses; one file or directory
    per bound crate, named after it (A113). A directory holds the binding (`mod.rs`), what is
    drawn through it and its `tests/`. A directory module's `README.md` shows how an app uses the
    feature (A114, which supersedes A113's `showcase/stories/`); the scripts are in `showcase/`
    (A107), each with a README that says what it shows and how the behavior works inside.
  - **The showcases** are the things the apps' scripts did, not one per crate: `account`
    (`fava_signer_local`), `event_builder` (`fava_event_builder`), `nip19` (`fava_nip19`),
    `publication_progress` (`fava_publications` and its card), `replaceable_update`
    (`fava_follows`), `subscriptions` (the old explorer's
    `subscriptions-subscribe`; `subscriptions-staleness` covers `.accepted_staleness(..)`, bound on the `SubscribeBuilder` that
    `subscribe(filters)` returns in the `fava` module (A66, A91), and shows what was sent to which relay through `requests()` and the card, per
    the user, 2026-10-29: "just show what was sent to which relays and that's it"),
    `relays` (`fava_relay_pools`, `fava_relay` and their cards; `relays-pool`) and `routing`
    (`fava_router_app`, `fava_router_outbox`, `fava_router_fallback` and the `routing` module; `routing`). The
    relay-query-routing-explorer was three things an app does, so it is three showcases.
    `fava_follows` lives with `replaceable_update`, its only user, though the user named that
    showcase as one that needs no one-to-one crate.
  - **Every module is mounted.** `App::modules` is every module (A72's per-app list is gone), and
    a name no module has fails (2026-10-29: `use` is deleted, A72). With one REPL, "not mounted in this app" named an
    app that no longer exists, so the error says what is wrong and where to look:
    ``no module or item is named `fava_groups`; `help!()` lists the modules`` for the first name of a path.
  - **Startup.** The session installs fava-router-outbox then fava-router-fallback, both empty, as
    routing A29 has the REPL do; `$fava.router("OutboxRouter")` and `("FallbackRouter")` hand them out (`routing::outbox()` and `routing::fallback()` are deleted; they
    were `relay_query_routing_explorer::{outbox, fallback}` and `publication_progress::fallback`).
    Per-app `configure` code is gone. The event cache is an argument of `Fava::new`, so a script
    chooses it itself (A100): `EventStore::new(SqliteStoreBackend::open($cache))` keeps it in a
    SQLite file (the explorer's), and `EventStore::new(MemoryStoreBackend::new(1000))` in memory.
    `App::event_cache` is gone.
  - **The REPL's own functions live with their showcase.** `query` (the explorer's) and `follow`
    (the account app's) were `subscriptions::query` and `account::follow`; both are deleted now
    that fava has a reactive follows filter (A75 item 4, A95, A96).
  - **`fixture` (deleted 2026-11-04, A110).** It held `seed` (an event put on a relay through a
    client that shares nothing with the session; `occurrences` was deleted by A109); a script now
    publishes with `cmd!("nak event ..")`. The explorer's `sent(relay, filters)` is
    gone: it was fava's own subscribe on an exclusive relay, a wait for EOSE and `occurrences`,
    which a script writes as those lines (one way to do a thing), and with it the engine's
    `subscribe_on`, `wait_for_events` and `Call::filters`, which only it used.
  - **Stories.** The `account`, `event_builder`, `nip19`, `publication_progress` and
    `replaceable_update` READMEs were the old app READMEs, a method reference that repeated the
    language and the crates. They are rewritten as stories (A7), and their scripts use the
    stories' lines and content so the scripts prove them; `showcase/publication-progress`
    gained the retry of a refused post. A113 moved the stories to `showcase/stories/`; A114
    removed that directory and put their content on the module READMEs and the showcase READMEs.
  - **Script changes.** Only `use` lines (deleted 2026-10-29) (`fixture::..`, `routing::..`), and one line in
    `showcase/publication-progress`: `$outbox_router.add($indexer)` before
    the routed publication. With fava-router-outbox installed and no indexer, an author it knows
    no list for stays unresolved and the publication's routing never finishes (`OutboxRouter::new`'s
    documented behaviour); with the profile's indexer it finds no list and fava-router-fallback's
    two relays are the targets, as before.
  - **Tests.** `tests/support.rs` finds the binary, a showcase's scripts and the fixture under
    Bazel, so each showcase has one test file where each app had a Cargo and a Bazel
    twin. `examples/fava-repl/tests/terminal.rs` holds the startup-argument tests (init file, file
    argument); its pseudo-terminal tests and the cards' are deleted (A117).
  - **The engine** is part of the binary, not a library: nothing but the apps depended on it, and
    the bindings reach into the engine's values (`Native` names every bound type), so a library
    split would have made that surface public for one consumer. `App` stays as the seam between
    the engine and what a session mounts: `fava-repl` has one (`bindings::Repl`), the engine's
    tests have their own.
  - Deleted: `examples/e2e` (six packages `fava2-<app>`, their `main.rs`, their BUILD and Cargo
    manifests, their Bazel test twins and per-app runners), the `e2e-repl` package name and its
    workspace dependency, the app index README, `Collected::subscription` and
    `Collected::events`, which only apps called.
  - What this changes in the as-built records: A37's package `fava2-event-builder`, A79's
    `e2e_repl::run::<App>()`, A80's "app's `configure`", A81's `account::follow`, A83 and A85's
    `publication_progress::fallback()` and `cargo run -p fava2-publication-progress` read as
    `fava-repl`, `routing::fallback()` and `account::follow` now; A75 item 5's `sent` is gone.
- A90. **Mounted modules are in scope; `use` is deleted (2026-10-29).** The user's words are
  under "Mounted modules are in scope without `use`" (Requested).
  - Every mounted module's types and functions are in scope by their bare name from the first line:
    `Scope::new()`, `LocalSigner::generate()`. `module::Item::f()` still works and is how a name two modules
    export is written. The grammar has no `use` statement, and no `use ` completion; Tab completes
    the mounted items' bare names beside the module names.
  - A path whose first name is a mounted module is already full. Any other first name is looked up
    among the items of every mounted module. One owner resolves it; none is
    ``no module or item is named `X`; `help!()` lists the modules``; two or more fail only where
    the name is used: ``follow is in account and fava_follows; write the full path``.
  - Collisions today (search: every `Module::new` item listed by `help!(<module>)` for each of
    the 16 mounted modules of `bindings::Repl`, compared for equal names): `follow` (`account` and
    `fava_follows`). The showcases write `account::follow(..)` and `fava_follows::follow(..)`.
    No other item name is exported by two modules. (`fava_follows` exports `FollowList` since
    A94, so `follow` is no longer a collision.)
  - Modules that are not mounted stay unreachable.
- A59. **Interpolation is a grammar rule, not a crate.** The user wanted interpolation and
  allowed a crate (2026-10-27). The interpolation crates (`subst`, `shellexpand`, `strfmt`)
  substitute names from a map into finished text. Used here, one would re-read a string after
  the parser had decoded it, with a second escape syntax that would expand a decoded `\$` again.
  The `winnow` parser already reads strings and references, so `interp` is one rule in it. The
  braced-only `${path}` follows JavaScript template literals, which keeps a bare `$` in event
  content as text; rendering a non-text value as its JSON follows `jq`'s string interpolation.
  The trailing `\` is the shell's and Python's line continuation, kept because a long chain
  outside brackets has no other way to continue.
- A60. **Encrypted private keys (2026-10-27; moved to argument conversion 2026-10-28).** The
  user's `ncryptsc11...` is read as the protocol's `ncryptsec1`; no misspelt alias is accepted.
  Converting text whose first ten characters are `ncryptsec1` (any letter case) to private-key
  bytes (A70), as in `LocalSigner::try_from("ncryptsec1…")`, asks for one
  `Password:` and decrypts with `fava-nip49`. Hex and nsec convert as in A41. The prompt exists
  only at a terminal. In a script the conversion fails with `a password is needed but this input
  cannot ask for one`, and, unlike other conversion failures (A49), a capturing binding
  (`$e = LocalSigner::try_from("ncryptsec1…")`)
  receives that error and the script continues, as it did before; no following line is read as a
  password. A bound call at a terminal prompts as usual. Typing is masked with `*`; Backspace erases, Enter accepts, Ctrl-C or Ctrl-D
  cancels (`password entry cancelled`). The password is read outside the line grammar (A59): it
  is verbatim, with no `$` or `${}` interpolation, JSON, continuation, history or completion. A
  wrong password reports `fava-nip49`'s message and attaches nothing. The terminal screen owns
  every read, so an abandoned request cannot stop it; the password is typed in the line editor,
  masked with `*`. The 30 s deadline (A16) moves later by the time a command spent waiting
  for a password; the credit belongs to that command only. Export, a password flag, environment
  or configuration source and retry are not added.
- A66. **Each relay's answer is heard, not rolled up (2026-11-02, the user's "a single eose() is
  not justified, as it masks things that shouldn't be masked"; replaces the 2026-10-28
  `Subscription::eose()`).** Under "The REPL as a model of fava's API" (Requested), a subscription
  reports a relay's `EOSE`, `CLOSED` and skip through callbacks ([fava](fava.md) A23,
  [fava-subscriptions](subscriptions.md) A35, A45). The REPL's `collect` records what the
  callbacks hear, per relay, in a `Conversation`; `Subscription` values
  print and expose it as `heard`: `eose` (relays that sent `EOSE`; a reconnect does not clear
  it), `closed` (relay to its `CLOSED` message), `skipped` (relays a recent check covers)
  and `events_seen` (verified events seen, repeats included; a forged, deleted or expired event is not counted, [relays](relays.md) A50). Under A74 a script reads it as the REPL gives it, `wait!($sub.heard.eose == [$relay])`. With no relay
  request (a scope with no relay work, or routers that chose no relay) `heard` stays empty.
  `subscribe(filters)` is the REPL's `SubscribeBuilder` (A91); Rust closures do not exist in the
  REPL, so `.start()` passes the collector's callbacks. Per-relay displays read `requests()`
  and `heard`.
- A91. **The REPL's `subscribe` is Rust's builder (2026-11-02, agent decision; replaces
  `subscribe_with_staleness`).** The REPL mirrors fava's API, and `groupable(false)` needed a
  second option next to `accepted_staleness`, which a second `subscribe_with_*` function per option
  would not scale to. `$scoped.subscribe(filters)` returns a `SubscribeBuilder` value; its
  `accepted_staleness(seconds)` and `groupable(bool)` return a changed copy, as the `Scope`
  `with_*` methods do; `start()` attaches the collector and returns the `Subscription`. A
  `subscribe` line without `.start()` starts nothing. An unbound `.start()` line is dropped
  on the spot (A88).
- A92. **The feed card shows each relay (2026-11-02; the user's "no more questions; any gaps solve
  them and implement, cleanly and completely and comprehensively ... don't let bikeshedding creep
  in, use common sense", [fava-feed](feed.md) Requested).** Agent decisions:
  - `Feed::new` takes the REPL's `SubscribeBuilder` values (A91), `Source` is deleted
    ([fava-feed](feed.md) A1). The binding turns each into a real `fava::SubscribeBuilder`
    (`Subscribing::builder`, settings kept, no collector). (It also added an `on_event_seen` that
    recorded provenance for `$feed.seen_on(id)` and the card's per-event relays; deleted, A109.)
  - `$feed.relays` is `Feed::relays()` as rows of `subscription`, `relay`, `head_answered`,
    `pages`, `cursor`, `status` (`not_connected`, `loading`, `ready`, `ended`, `unpaged`,
    `closed`) and `message` (the `CLOSED` text or `null`). The card has one logical row per relay
    under the events. Height counts logical rows without constructing the styled body; drawing
    formats only relay rows fitting the allocated terminal area. The native relay list, paging
    and actions retain their full state. There is no `skipped` status: the feed clears `accepted_staleness`
    ([fava-feed](feed.md) A15).
  - Live arrivals do not shift the card. The card is settled once no relay is loading its first
    request and one has answered; its top is then the newest event it shows, and events newer
    than the top are counted (`↑N new` on the chip and the card, field `$feed.pending`) and not
    drawn. `n` runs `$feed.reveal()`, which moves the top to the newest event. Before it settles,
    and for events older than the top (a page), the card follows the list. `$feed.events` never
    holds anything back. `reveal` is not a `fava-feed` call: it is the REPL's
    card state, bound as a function because a card key runs a REPL line (A85).
  - Misbehaving relays for scripts are in a profile, `feed`, of the shared launcher
    (`run-supervised.py`): two ordinary relays, the unreachable endpoint
    (`{offline}`, HTTP 503 on connect) and three instances of
    `run-scripted-relay.py`, a relay that stores what it is given and misbehaves in one scripted
    way: `closed` (`{closing}`: CLOSED on every REQ), `reversed`
    (`{reversed}`: oldest first), `capped` (`{capped}`: two events at most
    per filter). The ordinary relay cannot misbehave, and the repository's existing in-process
    fake relay belongs to `fava-feed`'s unit tests, which cover the same cases. A scripted relay
    does not push events to an open REQ, so live arrivals use the ordinary relays.
  - `showcase/feed-relay-cases` runs the five cases of the request: one relay offline while the feed fills
    from the others, a relay sending CLOSED, a relay returning oldest first, a relay capping
    `limit` below the page, and the end of history. A relay that caps below the events it holds at
    one second loses the extra ones (the feed moves on after asking that second again and one
    second below it, [fava-feed](feed.md) A8); the script asserts four of five events.
- A94. **`fava_follows` binds `FollowList` (2026-11-02, agent decision; replaces the free
  `follow` and `unfollow`, [fava-nip51](nip51.md) A12).** `FollowList::new()`,
  `FollowList::from(event)`, `.follow(key)`, `.unfollow(key)`, `.created_at(t)` and the async
  `.finalize(signer)`, which takes a `LocalSigner` (or `null`: `NoSigner`) where Rust takes
  `Option<&Arc<dyn Signer>>`, as `Scoped::signer` shows only a public key here. `finalize`
  returns the unsigned event, so the script stamps no time at `Scoped::sign` (which restamps an
  event) and publishes the finalized event: the scope's signer signs it and keeps its time. The
  list is an `AppObject`; one key per call, chained for several. Changed 2026-11-05
  ([fava-publications](publications.md) A43): `finalize` is gone; `$fava.publish($list)` takes the
  list through `AppObject::builder`, the REPL's `From<FollowList> for EventBuilder`, and finalizes
  it as the publishing session.
- A95. **A signed-in "Following" feed from REPL lines (2026-11-02, agent decision; the user's
  question: "can I do something on repl where I login with my nsec and get a feed of people I
  follow in a reactive way? such that if I follow someone new it will include their events, and
  if I unfollow someone it iwll remove theirs?").** `modules/fava.rs` binds `Filter` (`new`,
  `kinds`, `authors`, whose argument is a value, a list or a `Live`) and `skip_cache` on
  `SubscribeBuilder`; `subscribe` and `query` take a `Filter` or the JSON filters they took.
  `current_pubkey()` returns a live value (`LiveView` keeps the `Live<T>` itself, so a call that
  takes a `Live` gets it, not its snapshot) and `assert_eq!` compares through a `Live`.
  `fava_follows` binds `follows(fava, authors)`. `account::follow` is deleted: A75 item 4's
  condition (a reactive follows filter) holds, and its line is
  `$fava.subscribe(Filter::new().kinds(1).authors($fava.current_pubkey())).only_on_relays([$relay]).start()`.
  The scenario is `showcase/feed-following`. The JSON filter takes no live member:
  `Filter` is the one way to a live field.
- A96. **`subscriptions::query` is deleted (2026-11-03; the user's "repl has a query()????").**
  Its own doc said it existed "until fava has a reactive follows filter" (A75 item 4), and A95
  made that filter a REPL line. `query(relay, direct, live_author, viewer)`, its `Query` type and
  `set_author`, its `query.txt` script and test, the `subscriptions` module in `modules/mod.rs`,
  and the fallback router it needed (it added its relay to the fallback
  router so `follows` could read the kind-3 list) are gone; `modules/subscriptions/` keeps
  `Subscription`'s card, `subscribe.txt` and `staleness.txt` (now `subscriptions-subscribe` and `subscriptions-staleness`). Replacements: a read whose authors
  follow a kind-3 list is `Filter::new().kinds(1).authors(follows($fava, ..))` (the `feed`
  showcase's `feed-following`); an authors set that changes while the subscription is open is
  that same script (follow Carol, unfollow Bob, log out) and, for a settable `Live` filter,
  `fava-feed`'s tests (`a_live_filter_change_stops_the_pages` and the two after it).
  The old script's fixed ∪ settable ∪ followed union is not kept: no REPL line sets a `Live`, and
  adding a settable value to the REPL for it would be the bespoke function again. The relay
  named on the subscription (`only_on_relays`) replaces the fallback-router entry. The
  `/query open ..`, `/query author ..`, `/query wait ..` mapping row now reads `seed(..)` (since A110, `cmd!`) and
  the `feed-following` lines.
- A97. **A filter is a casual object literal on the REPL (2026-11-03; the user's words are in the
  ledger; supersedes A95's `Filter` plus strict-JSON forms).** The bare `{ ... }` literal is the
  way to write a filter: `$filter = { kinds: 1, authors: $follows }`. The parser takes an object
  key as a name (`kinds`), `#` and a letter (`#e`) or a quoted string, so strict JSON still
  parses and the macro wrapper the user allowed as a fallback is not needed. A parameter that
  takes `impl Into<Vec<Filter>>` (`subscribe`, `query`; A99) converts the literal, or a list of them,
  to the live `fava::Filter` through `Filter`'s own setters: one path, and no
  `FilterSnapshot` conversion in the REPL. Every field is accepted (`ids`, `authors`, `kinds`,
  `since`, `until`, `limit`, `#e`, `#p` and any other `#<letter>`). A field that takes `Values`
  takes one value as a list of one (`kinds: 1`, `authors: $alice`), and a `$variable` in a field
  is whatever it holds, a `Live` staying live; no variable name is special. A bad field is an
  error naming it (`filter field `kinds`: expected a number, got text "x"`). A literal assigned to
  a variable stays an object until a `Filter` parameter reads it, so each read builds its own
  `Filter` over the same live values. `Filter::new().kinds(1)` stays as the binding of the Rust
  API. The scripts and READMEs write the literal. `Call::fava()` is deleted (its one caller was a
  test function), and `Subscribing` reads its filters from `SubscribeBuilder::filter_input()`.
  A99 changes the parameter type (`impl Into<Vec<Filter>>`) and the reader
  (`SubscribeBuilder::filters()`).
- A98. **The environment lookup is deleted; the launcher takes flags; `--var` binds text
  (2026-11-03; the user's words are in the ledger; supersedes the environment variables A4's
  launcher passed addresses in). The session settings it first introduced (flags, a TOML config
  file, `setup!`) were replaced the same day by the init file (A100).**
  The user:

  > I want to be able to have some kind of configuration so that I can set defaults like routers
  > to enable, which configuration they would have (i.e. outbox with relay1, relay2, etc), event
  > cache adapter x with configuration y, etc

  > don't replace the parameters -- when using the parameters the config file is ignored

  > add a -c <config> to load the config from somewhere else

  > relays, nor anything else should come at all from $env -- in fact $env should likely not be
  > defined; I don't know what it's even doing there

  > do the e2e scripts we have; are they able to establish which routers to use and how to
  > configure them? should they?

  > go with setup!, update the proposal

  - **The settings are gone.** The `Settings` struct, `Raw`, `src/settings.rs`, the TOML config
    file, `--event-cache`, `--routers`, the three `--<router>-router-relay` flags and the
    `setup!` macro this item introduced are deleted (A100): the session is a script.
  - **The environment lookup is deleted** from the language, `help!()`, completion and the
    READMEs: no variable reads the environment, and `env` is an ordinary name. `--var
    <name>=<text>` (repeatable) binds `$<name>` as text before the init file runs; a URL is
    checked where it is used. Any name may be a `--var` name, `fava` included: the init file
    rebinds it.
  - **The launcher takes flags.** `run-supervised.py --profile <name> --relay-bin <path> --
    <app> <args>` replaces the environment variables that named the profile and the relay
    executable, and fills each `{name}` in the app's arguments with the address of the profile's
    fixture of that name (the fixtures in lowercase: `relay`, `indexer`, `fallback`,
    `failure_indexer`, `offline`, `closing`, `reversed`, `capped`, `failure`, `accept`, `refuse`,
    `silence`, `later`, `silence_receipt_socket`) instead of exporting one variable per address;
    a name the profile lacks is an error. The launcher stays generic. Its other inputs that
    configured it are flags too: `--total-timeout`, `--cleanup-timeout`,
    `--fault-required-fixture`, and the app command is only what follows `--` (the JSON command
    override is gone). What stays environment is the contract with the processes it starts (the
    relay script's binary, port and ready FIFO, and the ownership descriptor) and `TMPDIR`.
    Bazel supplies the relay executable through declared runfiles, and tests pass its path as
    `--relay-bin`.
  - **Scripts.** The module scripts bind what they use with `--var` (`relay`, `fallback`,
    `indexer`, `offline`, `closing`, `reversed`, `capped`, `accept`, `refuse`, `cache`) and build
    their own `$fava` in their opening statements (A100; since A120 through `run!` of a setup command); their tests pass
    `-c /dev/null`, `--var name={name}` and `--var cache=<temp file>`. A hand run matches the test:
    `python3 fixtures/e2e-support/live/run-supervised.py --profile ordinary --relay-bin
    <path> -- fava-repl -c /dev/null --var relay={relay} --var indexer={indexer} --var
    fallback={fallback} --var cache=/tmp/routing.db < examples/fava-repl/showcase/routing/routing.fava`.
- A99. **The REPL passes only `Filter`s (decided 2026-11-03 on the user's "go" to "apps should see
  only `Filter`"; built 2026-11-03; [fava-observations](observations.md) A18).** `FilterInput` is
  deleted and `subscribe`, `query` and `with_filters` take `impl Into<Vec<Filter>>`
  ([fava](fava.md) A30). On top of A97: the conversion of a filter literal, a list of them or a
  `Filter` argument returns `Vec<Filter>`, and `Subscribing::new` takes it. `Subscribing` reads a
  builder's filters from `SubscribeBuilder::filters()`. Showing a `Filter` as JSON reads its
  current value through `fava_observations::snapshot(&filter)` (since 2026-11-03 `fava::snapshot`,
  A102; the REPL no longer depends on `fava-observations`). The help
  strings that mirror `subscribe` and `query` read `filters: impl Into<Vec<Filter>>`.
- A100. **`$fava` is an ordinary variable that an init file builds (2026-11-03; built; supersedes
  the settings of A98 and the app hooks of A24 and A72; the user's words are in the ledger).**
  The user, on the config holding REPL lines:

  > let's add some way to run some arbitrary repl when the repl starts; that way we'll load the
  > session signer

  then:

  > this is a really good idea and you know wht it's starting to sound like to me? like we might
  > be able to not define $fava at all hardcoded. we could literally just ship with a default
  > init.fava that configures $fava like [... $fava = FavaBuilder::new()...., $limit = 50,
  > $filter1 = { kinds: [1], ..., $fava.log_in($alice)]

  and on the flags:

  > I'm fine with killing the flags

  - **The REPL builds nothing.** `Engine::new` takes the registry and the variables; there is no
    `Session`, `State`, `App::configure`, `App::predefined`, `Call::state` or `Call::event_cache`,
    no deferred session build, no `RouterOptions`, and the REPL's `toml` dependency is gone.
    `$fava` may be bound by any statement (`$fava = ..` was refused). The prompt reads the key from
    the `$fava` variable when it holds a `Fava`, else it is the plain `fava`.
  - **Superseded 2026-11-04 by [fava](fava.md) A49 and [routing](routing.md) A34.** `Fava::new`
    takes `(publication_store, event_cache, FavaRelayPools::builder(transport), [routers])`;
    the REPL lists `AppRouter::build(..)`, `OutboxRouter::build(..)` and `FallbackRouter::build()`
    in it, and `Routers`, `FavaRouting::install` and `Fava::routing()` are gone from the REPL. The
    constructor names in this bullet are the earlier state.
  - **Constructors, not a builder.** The user's `FavaBuilder::new()` is the shape of his sample;
    fava2 has no `FavaBuilder`, so no one is added (A98's "one door"): `Fava::new(publication_store,
    event_cache, transport)` stays the only way in, and the REPL mounts it with the types it takes:
    `MemoryStoreBackend::new(capacity)`, `SqliteStoreBackend::open(path)`, `EventStore::new(backend)`,
    `WebSocketTransport::new()`, `MemoryPublicationStore::new()`; and for routing
    `AppRouter::new(relays)`, `OutboxRouter::new(&fava)`, `FallbackRouter::new()`,
    `Routers::new().with(router)` and `$fava.routing().install($routers)`. They are
    `Native::App` values (A72), so no fava crate and no `Native` variant knows them.
  - **Clones.** `MemoryStoreBackend`, `SqliteStoreBackend` and `MemoryPublicationStore` derive
    `Clone`, so they are cloned where a call takes them (A69). The pool builder and the prepared
    routers (`PreparedRouter`) are not `Clone`: they are moved by A69's rule, including inside the
    router array (**superseded 2026-11-04: `Routers` is no longer a REPL value**; **the pool
    builder and `PreparedRouter` are `Clone` since 2026-11-06**, [Swift bindings](swift-bindings.md)
    A13). Two `Fava`s can
    share an event cache (`fixture::seed` built a second `Fava`; deleted, A110).
  - **Installed routers (superseded 2026-11-04).** The `ReplFava` record of an install binding
    and the install error are gone with `FavaRouting::install` in the REPL.
    `$fava.router("AppRouter")` binds `Fava::router::<R>()`, which returns an `Option`: a router
    that is not installed on that `Fava` reads as `null`, not an error.
  - **The init file** is `$XDG_CONFIG_HOME/fava-repl/init.fava`, else `~/.config/fava-repl/init.fava`;
    `-c <path>` runs that file instead (it has to exist, else the program exits 2 with
    `error: <path>: ..`); with neither, the REPL runs the `init.fava` embedded in the crate
    (`examples/fava-repl/init.fava`: the memory cache, an app router for
    `wss://relay.primal.net` and an outbox router with the indexer `wss://purplepag.es`, the
    SQLite cache and the sign-in as commented statements). The relays and the memory cache are the
    user's own choice for his default config, said earlier: "make my default config have
    relay.primal.net as app relay and purplepag.es as outbox and in-memory cache" (ledger, "REPL
    init file"); the cache's size of 1000 is the earlier default. It runs before the first input, at a
    terminal and in a script, through the same `statement` path as a typed line (`run_init` in
    `src/run.rs`, over the same `Script` statement splitting): there is no second evaluator. It
    follows the quiet script defaults and per-statement overrides of A130. The user: "I don't
    want the commands to be seen nor their output". A failure is shown (below). There is no control flow: you
    choose by commenting whole statements in and out (`#` comments a whole statement, not a line
    inside brackets, so each choice is a statement of its own; `$routers = $routers.with($a)` is one
    per router).
  - **A failure** prints `<file> line N: message` (`N` is the line the statement starts on;
    a terminal puts `error: ` before it), skips the rest of the file, and then a terminal stays at
    its prompt while a script exits 1 without reading its input.
  - **Flags.** `-c <init>` and `--var <name>=<text>` are the only flags; `--event-cache`,
    `--routers` and the `--<router>-router-relay` flags are deleted. Tests pass `-c /dev/null`, so a
    user's init file never reaches them.
  - **Scripts and tests.** Every script under `modules/*/scripts` that uses `$fava` builds it in its
    opening statements (memory cache, or `EventStore::new(SqliteStoreBackend::open($cache))`
    as `$event_cache`), and installs the routers it uses. The terminal tests type the statement that builds `$fava` as
    their first line (A117 deleted them).
- A103. **A mapping is a Rust function named by its path (2026-11-03; built; replaces the
  deferral in [fava](fava.md) A41).** `SubscribeBuilder.flat_map(f)` takes `f` as a path with no
  call: `$fava.subscribe({ kinds: 3, authors: $fava.current_pubkey() }).flat_map(followed_keys)`.
  The grammar gains a path with no call as an argument (`Path::function`, `function`; at the start of a statement or after `=` it is still an error), which evaluates to a
  function only where a binding marked it a mapping (`Function::mapping`); naming any other
  function without `(` is an error that gives its signature. Seven are bound (`hashtags`, text for
  `#t`, added by A114): `public_keys`
  (`PublicKey`, for `authors` and `#p`), `authors` (`PublicKey`), `event_ids` (`EventId`, for `ids`
  and `#e`), `ids` (`EventId`), `identifier` (text, for `#d` and any `#<letter>`) in
  `fava_primitives`, and `followed_keys` in `fava_follows`. Each is a plain function from `&Event`
  to a collection, so it runs on the event worker; there is no closure syntax. A path with no
  call is also a unit variant of `By` (`By::Count`, `By::Newest`, `By::Oldest`), which
  `LiveQuery.sorted(by)` takes; the sorted query's `start()` reads a list of
  `{ value, events, newest, oldest }` ([fava](fava.md) A47). The
  result is a `LiveQuery` of the function's value type, which a filter field of that type takes
  and `start()` reads (`.live` is a list of keys, event ids as hex, or text); a query put in a
  field of another type fails at the field, naming it. The chain from a NIP-29 shape:
  `{ kinds: 39000, "#d": $fava.subscribe({ kinds: 39001, "#p": follows($fava, $me) }).flat_map(identifier) }`.
  `showcase/feed-composition` runs both against the ordinary fixture.
- A102. **The REPL binds `LiveQuery` and `ValueSubscription` (2026-11-03; built; the user's two
  messages are under [fava](fava.md) A31).** `follows(fava, authors)` returns a `LiveQuery` of keys,
  so a filter field takes it (`{ kinds: 1, authors: follows($fava, $fava.current_pubkey()) }`, and
  `Filter`'s `kinds` and `authors`), and the subscription that reads the filter runs it under its
  own relay settings. `LiveQuery.start()` returns a `ValueSubscription`, which is moved like a
  `Subscription`: `.live` is the set as a list of keys and waits like any `Live`, and `requests`,
  `close` and `stop` are bound. `showcase/feed-following` reads `$following` through `.start()`
  (`wait!($following.live == [$bob])`). `fava::snapshot` replaces `fava_observations::snapshot` in
  showing a filter, so a query field shows as `authors: []` ([fava](fava.md) A36), and the REPL
  drops its `fava-observations` dependency. Mappings are A103. A filter field converts through a
  `Field` of fixed values, live sets and queries, because `Values` cannot be built from a dynamic
  value ([fava](fava.md) A44): the list `authors: [$fava.current_pubkey(), $pablo, $follows]`
  mixes all three, in the form of the user's example `[fava.current_pubkey(), pablo-pubkey]`
  (2026-11-03, [fava](fava.md) A40), and the field is their union. `LiveQuery.without(..)`
  and `LiveQuery.intersect(..)` take the same lists
  (`follows($fava, $me).without($mutes)`). `showcase/feed-lists` runs the user's example, the
  account switch and both operations against the ordinary fixture.
- A101. **The relay pool chip counts relays by connection state (2026-11-03; built; the user's
  words are under "Live widgets", Requested; the state is [Relays](relays.md) A51).** The user
  asked for the pool on the status bar as `[connected-indicator] x [connecting-indicator] y` "and
  whatever other states"; an agent proposed the four states and the user agreed ("yes, that's
  good"), then asked "so it means "disconnected"?" and said yes to naming the resting state
  `Disconnected`.
  - **Chip.** One mark and count per state, in this order and with these colours, a state with no
    relay left out: `● 3` connected (green), `◌ 1` connecting (amber), `✕ 1` retrying (red),
    `○ 2` disconnected (dim), as `● 3 ◌ 1 ✕ 1 ○ 2`. An empty pool reads `no relays` (agent
    decision: an empty chip would be invisible). The relay chip uses the same marks and colours
    for its one state. This replaces the `connected/relays` and a dot of A89.
  - **Cards and JSON.** The pool card's rows and the relay card say `connected`, `connecting`,
    `retrying` (with the connection error), `disconnected`; the pool card's title line counts
    connecting, retrying and disconnected relays. A relay's JSON has `"connection"`: one of
    `"Disconnected"`, `"Connecting"`, `"Connected"`, `"Retrying"`, in place of `"connected"`
    (on the pool's relays and on a `RelayRequest`); `Relay::connection()` is bound in place of
    `connected()` and reads the same string. The subscription card still says `not connected`
    for any state but `Connected`.
  - **Hidden by default (2026-11-11 correction).** The shipped `init.fava` binds
    `$pool = $fava.pool().relays()` under the quiet script defaults (A130), so the value remains
    available and its chip stays off the status bar. A person's own init file is theirs.
- A93. **Step 6 as built: the `nip19` app (2026-10-28; numbered A85 until 2026-11-02, which
  duplicated the live widgets' number).** It mounts `fava`, `fava_signer_local`,
  `fava_event_builder`, `fava_primitives` and the new `fava_nip19`, defines no function of its
  own, needs no relay, and has two checked scripts (`nip19-events`, `nip19-decode`) and
  Bazel tests like the other showcases. Replaces the design-only README of A42 to A47.
  - `fava_nip19` binds `encode(&Nip19)`, `decode(&str)`, `Nip19::encode_event(&Event, relays)` and
    `Nip19::encode_pubkey(&PublicKey, relays)` (the user's rulings, under "NIP-19 REPL", Requested) and the one-field values as functions named for
    their variants, `Nip19::Npub(key)`, `Nsec(key)`, `Note(id)`, `Nrelay(text)`, the way Rust
    writes a tuple variant. Their keys and ids convert as everywhere (A70). `Nprofile`, `Nevent`
    and `Naddr` are struct literals with Rust's field names (A11): `Nip19::Nprofile { public_key,
    relays }`, `Nip19::Nevent { id, relays, author, kind }` (`author` and `kind` take `null`) and
    `Nip19::Naddr { identifier, public_key, kind, relays }`. A binding is a struct (a
    `Function::record`, fields as its parameters) or a function, never both; `help!` shows a
    struct as `Name { field: Type, .. }`.
  - A `Nip19` is a value (`Native::Nip19`) printed in serde's externally tagged form (A68, A46).
    `Nip19` has no `Serialize`; the REPL renders it by hand, as it does `ReqProgress`, which
    `fava-nip19` gains no dependency for.
  - Errors are `fava-nip19`'s `Display` text (`NIP-19 text has invalid Bech32 encoding or
    checksum`), not the `Debug` form `Failure::call` would print (`Error("..")`), which names no
    variant for this one-string error type. A script captures them with `$e =` like fava's own.
  - Interpretations. (1) `Nip19::encode_event` is an associated function of `Nip19`, the user's
    spelling, returning the text ([fava-nip19](nip19.md) A7). (2) The user's "3xxxx" is kind
    30000 to 39999, so a replaceable kind such as 0 or 10002 is an `nevent`. (3) A missing `d` tag
    is the empty identifier. (4) `encode_event` and `encode_pubkey` are the rulings; ids and private keys keep `encode`.
    (5) The proposed `--relay` replacement of carried hints and `kind:pubkey:identifier` input of
    A45 are not rebuilt, since each needs a `fava-nip19` function nobody asked for. (6) The
    script's `nprofile`, `nevent` and `naddr` from loose fields close the original request's
    `/encode $bob nprofile` with relay hints.

- A148. **Open and inspect a channel (2026-12-10).** In the NIP-29 chat showcase, `/chat [channel]`
  opens the transcript on the connected relay. `/info [channel]` reads its metadata,
  administrators, and members from that relay. Neither sends a membership request. Both use a
  group ID, an unambiguous exact name from discovery, or a `#root/child` path whose names and
  parent links were discovered. With no argument, use the selection from `/create`, `/join`,
  or the last `/chat <channel>`. The information card distinguishes missing records from
  received records with empty lists. The relay determines which records are visible.

- A149. **Roster names in channel information (2026-12-12).** The user asked, “would be nice to
  see kind:0 names instead of raw pubkeys...” (2026-12-09, DigDig session `52285`, “Run nip-29
  showcase for Mosaico”). `/info` renders an administrator or member with the kind-0
  `display_name`, then `name`; a missing or blank name renders a shortened pubkey. Administrator
  roles remain beside that rendered identity. It starts one `FavaProfile::profile` read for each
  distinct roster key, all limited to the selected group relay, then gives the whole set one
  second to receive profiles before drawing the roster. That one shared budget returns any names
  already known and leaves the remaining keys as their fallbacks.

## Design

`fava-repl` is a runnable program that uses fava2's public API exactly as an app would (A8),
against real relays, to do something a person can see. It is three things at once: a way to try a
fava2 feature as a user, an end-to-end test that the feature works, and a program an agent runs to
debug fava2 without mocks. Its main measure is developer experience: ceremony, boilerplate,
awkward conversions, or anything a session must own that fava2 should, is a fava2 defect fixed in
fava2, never worked around in the REPL. The same holds for a script that has to narrow what a
feature allows, or carry state (such as the current account) fava2 already has.

### The showcases

Each topic is told from two sides (A114). The README of the module that binds its crate,
`examples/fava-repl/modules/<crate>/README.md`, shows how an app uses the feature, with Rust
samples. The scripts are in `examples/fava-repl/showcase/<slug>/`, each with a README that says what
it shows and how the behavior works inside; the bindings and tests are in
`examples/fava-repl/modules/`, named after their crates (A87, A113).

| Showcase | What it proves |
| --- | --- |
| `account` | Key generation and restore from its `nsec` backup, signers in scopes, named-account signing, publication of the signed event, explicit-relay readback, and one retained subscription that follows current-account switches (A81). |
| `event_builder` | Building, tagging, replying, signing, validating and inspecting several events with several accounts, and events that fail verification, with no relay (A37, A73). |
| `nip19` | `fava-nip19` as an app calls it: `encode`, `decode`, `Nip19::encode_event` for events, `Nip19::encode_pubkey` for keys, all seven formats decoded, errors by message (A93). |
| `publication_progress` | Unsigned fixed/routed publication input, live signing and relay progress, exact answers, a retry of a refused post to its relay, and cancellation, drawn as a card at a terminal (A29, A83, A85). |
| `feed` | One `Feed` over subscriptions on several relays, merged newest first, extended by `load_older`, each relay's paging state (offline, `CLOSED`, oldest first, a capped `limit`, the end of history), the relays each event was seen on, and the card with `l` and `n` (`fava-feed`, A92). |
| `replaceable_update` | Building follow/unfollow edits from a selected record and publishing the unchanged edit after an intervening replacement, without hidden rebasing (A82). |
| `subscriptions` | Scopes and subscriptions: backfill, live arrival, EOSE, exclusive-relay admission, NIP-09 deletion, `close`, `stop`, `limit`, signed relay readback and live author/follow inputs (A74). |
| `relays` | The relay pool, each relay's REQs, holders and EOSE, NIP-11, and retained raw connection traffic, drawn as cards at a terminal (A86, A105). |
| `routing` | Incremental fava-router-outbox/fava-router-fallback routing configured from the REPL through `$fava.router(..)` (A74). |

The simple-group content, management and followed-group composition showcases exercise the
native group operations (A27/A30). The followed-group terminal scene presents the selected
handles through the dedicated card (A126) and content through the native feed. The
`simple-groups-chat` interactive client and `simple-groups-split` fullscreen split-screen
walkthrough run live NIP-29 group chat with reactive kind-0 author resolution in `Transcript`
(A145–A147). `simple-groups-chat` also resolves the displayed `/info` roster through
`fava-profile` (A149). Interactive AUTH scenarios remain the separate authentication work in A33 and
[Authentication](authentication.md).

### The shared REPL

`examples/fava-repl/src` is the engine (A10). Interactive input and scripts use the same
grammar, variables and assertions. As designed on 2026-10-28 (A67 to A83), a session reads like the fava code an app
writes: `name!(..)` macros are the REPL's own, everything else is a fava call. A session, with
what it prints:

```text
$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
# "3bf0…"
$relay = "ws://127.0.0.1:7777"
$as_alice = $fava.scoped(Scope::new().with_signer($alice_signer).with_exclusive_relays([$relay]))

$d = EventBuilder::new().kind(1).set_content("hello")
$d.tag_pubkey($alice)
# {"content":"hello","created_at":null,"kind":1,"tags":[["p","3bf0…"]]}
# not bound: $d is unchanged; $d = $d.tag_pubkey($alice) keeps it
$note = $as_alice.sign($d)
$note.verify()
# null
$id = $as_alice.publish($note)
wait!($as_alice.publication($id).snapshot().record.is_terminal() == true)

$sub = $as_alice.subscribe({"authors": [$alice], "kinds": [1]}).start()
wait!($sub.event_count == 1)
assert_eq!($sub.event_count, 1)
assert_eq!($sub.events.0.id, $note.id)
$reply = EventBuilder::reply($note).set_content("hi back")
drop($sub)
$sub.heard
# error: $sub was moved on line 18
```

The grammar (A11) adds Rust's calls and paths to JSON literals and `${name.field}`
interpolation; an unclosed string, bracket or parenthesis, or a trailing `\`, continues the
statement. The engine owns parsing, evaluation, prompting, JSON output and the macros; the
bindings of fava's crates forward each call to fava (A72). Every module is mounted (A87).
Scripts are quiet by default. A trailing `// input=true output=true` selects a statement's
source echo and output independently; omitted flags keep the script's quiet defaults. The
same statement-local rule governs text, values and widgets (A130).
`/dump [file]` saves the current run's displayed transcript (A149).

Ctrl+R opens prompt history with the newest command first (A140). With a regex match
highlighted, Right clears the query and jumps to that entry in the complete history.
Left restores the query and highlight. With the query empty, Space toggles the highlighted
entry. The `Commands` list below history shows selected commands in the order they were added.
Enter runs that list in order through the ordinary prompt (A150). Known session labels appear in muted text
by default (A151). The label includes the showcase file stem when available and uses an accent
color when the originating showcase matches the current showcase (A154). Checkboxes show which
commands are added. Chevrons mark the jump on the highlighted match and the return to the saved
query (A152). Session labels line up in a column, and focus, selection, and jump cues have
consistent positions across rows (A153).

The REPL builds no `Fava`: the init file creates it within Tokio, with `Fava::builder` over the
event cache, publication store and transport it names, installs its routers and binds it as
`$fava` (A100). A coordinator session can also spawn independent child sessions with `pane!()`,
switching the terminal into fullscreen alternate-screen mode with the coordinator at the top and
side-by-side panes below; `$pane.run()` animates typed commands with focus, pre-submit, and settle
beats, `$pane.eval()` runs quiet statements directly, and leading `/command` tokens highlight in a
distinct accent color in both live input and echoed lines (A145, A146). Bundled people commands
(`alice`, `bob`, `carol`) log in through `$fava` and publish their kind-0 profiles directly, and
`Transcript::new($fava, $messages)` resolves message authors reactively through `fava-profile` and
`fava-live` (A147).

### Running the REPL

`fixtures/e2e-support/live/run-supervised.py` starts a fixture profile, supplies its
bound relay URLs into the `{name}` placeholders of the REPL's arguments (A98), runs the REPL and
tears down the fixture processes.
The ordinary profile serves account, replacement, subscription, relay and routing readback; the
publication profile supplies accepting/refusing destinations and an indexer for live publication
progress. The support package retains its own fixture checks separately.

Each checked script runs the same binary a person uses. A person opens the REPL on a terminal
with `tools/fava-repl` (without relay fixtures: no `--var` names a relay). To use
the fixture relays, a person runs the binary under the launcher, for example
`tools/bazelw run //examples/fava-repl:with-relay -- ordinary --var 'relay={relay}'`
(profile `publication-progress` for that showcase), with the script on standard input to replay it;
the scripts bind `$fava` with a setup command (A120), so they run with any init file. A file path as
the last argument is the session's input in place of standard input (A106).
Automated Bazel runners pass `-c /dev/null` and fail if a command fails or
script execution stops early. Prepared fixture executables and the canonical gate commands
are described in [Testing](../testing.md).

Waiting commands test the record level they need, including observed relay attribution for
readback.

### Public API coverage

Full meaningful
coverage of each owner's public surface remains the product goal. Coverage follows the current scoped/default surface,
with public owner handles for their own operations.
