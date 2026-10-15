# End-to-end apps

The runnable apps under `examples/` that use fava2 the way an app does: to prove a feature works
against real relays, to show where fava2's developer experience is poor, and to give a person or
an agent a real program to try fava2 with. How the build and test gates run them is in
[Verification](verification.md); the rules every area shares are in [Product](product.md). What
each app exercises is specified in its own area: [Accounts](accounts.md),
[Publications](publications.md), [Subscriptions](subscriptions.md),
[Authentication](authentication.md), [Routing](routing.md), [Protocols](protocols.md).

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

2026-08-17 16:44, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. *Adjacent* ([Publications](publications.md)): what an app shows for each publish.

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
[Relays](relays.md).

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
([Product](product.md), [Fava](fava.md)): no caller is no reason to delete a public API.

- An agent recommended, among other cleanups, rewording the `e2e-account-repl` plan to use
  `FavaHandle` in place of a retired type; the user answered "ok" (2026-09-24 17:44, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`).

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way,
> not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent had asked whether to start building part 1 of `e2e-account-repl`. The
"second door" is in [Fava](fava.md).

### Requested, not met by master

The user decided these; master does not do them.

- A public API no app uses is included "in the right e2e app, not to delete it" (2026-09-12).
  Firm. Master: no app calls several `Fava` and `FavaHandle` methods ([Public API owed an
  app](#public-api-owed-an-app)).

## Assumptions

- A1. Apps live in `examples/e2e/<app>`, one Cargo package `fava2-<app>` each, every one a root
  workspace member with its Bazel tests under `//examples/...`. Example-only shared crates live in
  `examples/crates/`: `e2e-support` (relay fixtures) and `event-samples` (benchmark samples, see
  [Verification](verification.md)).
- A2. Every app is a REPL: `account`, `reactive-feed`, `replaceable-update`,
  `publication-progress`, `simple-groups`, `relay-auth` and `relay-query-routing-explorer`. Each
  reads commands from its user and runs the same lines as a script, as the user demanded on
  2026-08-27 20:24 (A19).
- A3. Every app has an automated run in Cargo (`tests/e2e.rs`) and Bazel (`:e2e`) that runs its
  binary through the shared launcher against local relays; `account` also has `:accounts`, which
  pipes its relay-free scripts to the binary. These runs are part of the default suites, not
  opt-in.
- A4. Relays in automated runs are local processes started by one launcher,
  `examples/crates/e2e-support/live/run-supervised.py`, for one named profile
  (`FAVA_E2E_PROFILE`), each bound to a loopback port the system picks and passed to the app as a
  `FAVA_E2E_*` variable. The ordinary relay is a pinned, patched `nostr-rs-relay`
  (`//:nostr-rs-relay`) and the NIP-29 relay a pinned Verse `groups_relay`
  (`//:verse-groups-relay`). The user named Croissant as the relay to run (2026-08-24,
  2026-08-26); fava2 does not use it, since no verified Croissant executable exists in the
  repository.
- A5. Keys, the app's and the fixtures', are made for each run and discarded; no app keeps key
  material.
- A6. An automated run never reaches the network. A person may point `/relay sent` at any relay
  for a read; it is never a publication destination unless the person names it in a publishing
  command. The fixed explorer's `wss://`-only rule and cap of three relays are gone (A34).
- A7. Each app's README says what a person can do with it (a short session), then the Rust that
  does it, taken from the app, and how to run it. Every app's README does. The user asked for a README that shows an app developer how the app uses fava2
  (2026-08-27 20:50).
- A8. Apps reach fava2 only through its public API: no mock, no direct store or transport access,
  no relay socket of their own, no polling; each wait is bounded and ends on a change signal.
  Fixture controls (the simple-groups `enable-self` socket, the publication-progress receipt
  socket) sit at fixture or public boundaries, not inside fava2.
- A9. The e2e rules the user gave the fava e2e-builder agent (2026-09-01) are kept in this spec,
  not in a rules directory; fava2 has no `examples/docs/rules`.
- A10. One example-only engine crate, `examples/crates/e2e-repl`, holds the REPL and the
  plumbing every app shares; each app holds only its own commands; `e2e-support` stays the fixture
  owner. It uses `clap` (arguments and help), `reedline` (line editing, session history) and
  its terminal backend `crossterm`, which the engine does not call itself. The user asked for "a proper and good repl crate" and floated shared crates as an
  idea; the one-crate split and the crate choices are the agent's. The user's words for the
  scope of a REPL are "across different verticals" (2026-09-12). Shared waiting is
  `e2e_repl::wait_until` over a `Live`; the library adds no wait combinator (`live-values.md` A12),
  and each app uses it when it becomes a REPL instead of a local wait helper.
- A11. The line grammar is `/command words`; `$name = /command words` binds the command's whole
  result; `$name.field.N` reads into it; `$env.NAME` reads the environment; `"…"` keeps spaces;
  `#` starts a comment. The user offered `=> $variable` (2026-08-27) and then both
  `=> [variable]` and `bobPubkey = /command` (2026-09-09) as ideas; the engine takes
  `$name = /command`.
- A12. Terminal input runs interactively; any other input runs as a script, echoing each line as
  `> line`, stopping at the first failing line with `line N: message` on standard error and exit
  status 1, else exit 0. No pty is involved.
- A13. A missing required argument is prompted for interactively and fails the line in a script;
  a required argument never defaults.
- A14. In a script each result prints to standard output as one JSON value on one line (public
  keys as `npub`, event ids as hex); errors print to standard error naming the fava2 error. At a
  terminal only, results are indented and coloured (keys, text, numbers, null), errors are red,
  Tab completes command names and flags from the clap command tree, and the prompt shows the
  current account (`npub1…`, or `fava` with none). The user approved a polished REPL with colours
  on 2026-08-28.
- A15. Checks are two commands run inside the script: `/expect <actual> <expected>` (equal text)
  and `/expect-failure <line>`. There is no `dump` of variables for an outside checker, which the
  user sketched on 2026-08-27; a relay's copy is checked by reading it back through fava2 with the
  cache off (`--no-cache`), not at the wire.
- A16. Every command fails after 30 seconds. `/shutdown` is a built-in that shuts the app's `Fava`
  down while lines keep running, so closure can be read; end of input shuts it down.
- A17. Two things are kept across lines, by one shared number: account watches (`/account watch`,
  `/account changed <number>`) and followed event subscriptions (`/event follow`,
  `/event changed <number>`).
- A18. The account app, `examples/e2e/account` (binary `account`), has `/key generate`,
  `/account add-signer|add|select|clear-current|remove|list|watch|changed|sign` named after the
  `Accounts` methods they call (no `log-in`), the shared `/signed create`, and the shared
  `/event publish|publish-signed|count|read|follow|changed`, each but `count` with a required
  `--kind` where it takes one, on named relays. The user's `/login new alice`, `/login switch`
  were illustrations.
- A19. Each app moved into its vertical's REPL in its own change, and was deleted there once
  the REPL exercised every public API its README listed. The account app absorbed the earlier
  command-driven accounts app and `publish-as-account` this way (A35).
- A20. A read with no `--relay` asks no relay; a publishing command requires at least one
  `--relay`, because the REPL's `Fava` installs no routers unless the app does (A29).
- A21. The account app follows the user's 2026-08-30 scope (account and what is immediately
  related: publishing as the selected account, a query that follows the current account across a
  switch). `/event follow --kind <n>` subscribes with the authors as a live set of the current
  account; `scripts/events.txt` publishes as two accounts, follows one, switches, and checks the
  same subscription now shows the other's event and none of the first's. Profile work is not in
  the app (the plan the user agreed to on 2026-08-30 11:52 removed it): publishing as the
  selected account and reading the relay's copy back is `/event publish` and `/event read`.
- A22. `/account sign` requires `--kind`; no kind is a default (2026-08-28: "no content kind
  should be treated special").
- A23. Secrets are test data: a generated `secret_key` prints in full as `nsec`, and nothing hides
  or filters keys in output (2026-08-29, 2026-08-30).
- A24. An app keeps state that outlives a line (a live composition, say) with
  `Session::state::<T>()`: one `Default` value per type, dropped before `Fava` shuts down. The
  engine keeps no app-specific field.
- A25. A converted app's script drives the same binary the app's `run.sh` runs, pipes into the
  launcher's fixture profile, and `tests/e2e.rs` and `tests/bazel_e2e.rs` assert the script exits
  0 and that every command line was echoed, so a script that stops early fails.
- A26. `/event publish` takes `--tags <name> <value>... ; <name> <value>...` (rows separated by a
  `;` word, because a reference substitutes only a whole word) and `--created-at <seconds>`, and
  `/key generate` also returns `public_key_hex`, since a tag names a key in hex. `/scope apply
  --relay <url>...` is `Fava::apply` with `on_relays`, so an app whose subscriptions have no
  router asks a default relay. A script that needs an event to win or lose by time fixes
  `--created-at`, since it has no arithmetic.
- A27. The `reactive-feed` app is the REPL of the live chain from the current account to group
  state: `/feed open` composes `follows` and `saved_by` over the current account, `/feed level
  --group <id> <relay>... --connected <relay>... --disconnected <relay>...` waits until the saved
  groups, the state operation replaced from their snapshot, and the relays `Fava` holds equal the
  arguments, and `/feed provenance --discovery <relay>` reads each relay alone and fails unless it
  sent what the feed shows. Its seed events are published by the session's own `Fava` with
  `/event publish`, where the fixed scenario used a second `Fava`, so the feed also holds them as
  its own publications. `/feed provenance`, which reads the relays alone, is what shows the relays
  hold them; the scenario no longer shows a relay pushing an edit to the open subscription.
- A28. The `replaceable-update` app is the REPL of editing a follow list: `/follow winner <author>
  <event>` opens its own scoped kind-3 query for the author and waits until that event is the one
  list shown and signed, `/follow add|remove <author> <key>...` builds the `follow` or `unfollow`
  edit of the list shown and returns `{ edit, content, tags }`, and `/follow publish <edit>`
  publishes the built edit as built, with the shared publishing flags. Building and publishing
  are two commands because the race in the scenario needs the competing list to land between
  them. Every event result carries `tags` and a publish result carries the published `event`, so
  a script checks what an edit kept. A script fixes `--created-at` where the update must lose or
  win by time (a base at 1700000000, an edit at 1700000001, a competitor at 1700000002); an edit
  published without one is stamped now and differs from the base's time.
- A29. The `publication-progress` app is the REPL of publication outcomes, and the first that
  installs routers. `/publication publish <content> --kind <n> [--as <key>] [--fixed --relay
  <url>...]` publishes without waiting and keeps the publication under a number; `--fixed` sends
  only to the relays named and none is refused (`NoDeliveryPath`), and without it the routers
  choose. `/publication wait <n>` waits until every condition given holds (`--signed`,
  `--terminal`, `--published`, `--destination|--accepted|--refused <url>`) and shows the
  publication; `show <n> [--relay <url>]` shows it as it is with that relay's answer (Accepted,
  Refused, Unanswered); `idle <n> --ms <ms>` fails if the publication changes within the time, so
  the unanswered-relay check is a deadline of the observer; `count` reads how many publications
  `Fava` retains. `/route <n> [--destination <url>...] [--after <revision>]` waits on the route
  the publication kept when made. `/relay drops <url> --count <n> --within-ms <ms>` waits for
  that many ended connections, and `/silence witness <event>` reads the silent relay's fixture
  receipt. A script that drives routing names its fixture relays by `$env.FAVA_E2E_*_URL`. The
  engine gains one hook for this: `Commands::configure(fava)` completes the `Fava` the session
  builds, on the runtime; this app installs one router there that sends every routed publication
  to the accept and refuse relays plus every relay named by a control event (kind 30078, content
  a relay URL) on the indexer. The scenario's controller key is fixed at start, so the router
  reads control events by any account the session holds, where the fixed scenario read the
  controller's only. The old app built one `Fava` for the fixed scenarios and another with the
  router for the routed one; the script uses one session `Fava` with the router installed, and
  fixed publications do not route. The script keeps each answer, the
  refusal's message, both terminal states, the absent OK, the fixture-witnessed EVENT, the
  refused-before-admission publication, and the route that expands. The loopback check of each
  fixture URL and the old `answer_states` map are gone: the scripts read one relay's answer at
  a time.
- A30. The `simple-groups` app is the REPL of NIP-29 groups on their host relays, `/group`:
  `create`, `metadata` and `put-user` publish the management builders to the group's host;
  `post <content> --kind <n> --group <id> <relay>...` publishes one event with an `h` tag for
  each group (`--kind` is always given, since no content kind is special in a group: "no content
  kind should be treated special", 2026-08-28 13:01); `state`, `content` and `saved` open
  `state_of`, `events_in` and `saved_by` on first use, keep them across lines and wait until they
  show what the command names; `release` drops a `state_of` and waits until its host is no longer
  connected, which is what makes a new operation fetch the host's NIP-11 document again;
  `host-key` waits for the document and returns its `self`; `sent-by <relay> <event>` says
  whether that relay alone sent the event; `enable-host-key <socket>` is the fixture's lifecycle
  control, not a fava2 call. `--now` on `state` reads what is shown without waiting, so a script
  states that a group has no state yet. A management builder already carries its group's `h` tag,
  so only `post` adds tags. `scripts/groups.txt` fixes `--created-at` on kind 10009 lists (they
  replace by time) and reads the revision back with `saved --after <revision>`, which fails
  unless the value's revision grew. The fixed scenario's own observation of which relays'
  challenges the app policy answered or declined is gone. What remains proves the answer: with a
  policy that declines every challenge, the script stops at the first `/group state` after a
  group is created, because the group relays send no state to an unauthenticated read.
- A31. Every REPL's `Fava` answers a relay's NIP-42 challenge as the account the relay
  requires, else as the current account, and declines when neither exists, where an app passing
  no policy declines every challenge, unless the app supplies its own (A33). Group relays need
  this; the ordinary fixture relays never challenge. Which challenges an app answered or declined
  is not observed by the engine.
- A32. `e2e_repl::publish_in(session, scope, event)`, where `event` is a builder or an already
  signed event, is the one publishing door: it waits until
  the publication is terminal and returns `{ event_id, event, published, destinations,
  answers }`. `PublishArgs::publish` builds its scope from `--relay` and calls it, and `/group`
  calls it with a group's host scope. `e2e_repl::sent_by` reads what one relay sent by a
  subscription that asks only that relay; `/feed provenance` and `/group sent-by` both use it.
- A33. The `relay-auth` app is the REPL of NIP-42 where the script is the app's policy. The
  policy is built with the session's `Fava`, so the engine gains one hook,
  `Commands::auth_policy(current, states)`, whose default is A31's policy; `states` is the value
  `Session::state` reads, which is how the policy and the app's commands share a queue.
  The app's policy puts every challenge on that queue and waits for a line: `/auth next` takes
  the next one as `{ prompt, relay, attempt, required_account }`, `/auth allow <prompt>
  <account>` and `/auth decline <prompt>` answer it, `/auth cancelled <prompt>` waits until the
  decision is no longer awaited and shows that a late answer is rejected, and `/auth idle` says
  whether no challenge is waiting. The operations that raise a challenge return at once and are
  kept under numbers: `/read open|wait|release` (an explicit-relay subscription; `wait` reads
  until that relay's EOSE and shows the events that relay sent, `release` drops it and waits
  until the relay disconnects), `/publication publish|publish-signed|wait` (a builder or an
  already signed event) and `/send start|settled|unsettled` (`Relay::send`; `unsettled --ms`
  fails if the send settles within the time). `/signed create`, which the engine owns (A35),
  signs with any secret key without adding it to Accounts, for an author absent from Accounts and for a send whose signer
  arrives later; `/account list --account <key>` reads one account's `can_sign`. The expected
  messages are the fixture relays' own, checked whole. Dropped from the fixed run: the
  scenario's stdout witness lines, and its check that a stale attempt is numbered above 1
  exactly (the script checks the first attempt is 1 and the second is not). `--limit 1` and
  the exact-event check stay: the read shows exactly the one event the relay sent.
- A34. The `relay-query-routing-explorer` app is the REPL of reading, on the ordinary fixture
  profile. `/relay document <url>` waits for the NIP-11 document and returns its name; `/relay
  sent <url> [--id|--kind|--author|--within-seconds|--limit]` holds an exact-relay
  subscription and lists each event with the relays the cache saw it on. `/query open --relay
  <url> --direct <key> --live <key>
  --viewer <key>` keeps one subscription on that relay whose authors are three branches of one
  live set (a fixed key, a settable key, the keys the viewer's kind-3 list follows); `/query
  wait <n> --event <id>...` waits until the relay sent EOSE and the notes shown are exactly those
  named, and `/query author <n> <key>` sets the settable key. `/route open <author>` reads one
  author's notes with no relay named and returns the relays first asked; `/route wait <n>
  --asked <url>... --event <id>...` waits until exactly those relays are asked, all sent EOSE and
  the notes are those named. The app assembles its real SQLite cache through `Fava::new`, but no
  command observes persistence completion; a focused test waits for a real SQLite write and then
  reads it through `EventCache`, including a cache-off scoped read. `Commands::configure`
  installs Outbox over the indexer, then Fallback. `/seed` publishes one event signed by a given
  secret key through a second `Fava` of its own, because the session's `Fava` saves every event
  it publishes and Outbox reads relay lists from that cache: a relay list the session published
  would be known before the route opens and the case proving the fallback is asked first would
  not exist. The seeder is the fixed app's own second `Fava`; no engine feature is added.
  `scripts/query.txt` and `scripts/routing.txt` run as separate processes, so each starts with
  an empty cache. Dropped from the fixed app, none kept by a script line: the fresh event store
  for each routed case; the unit tests of its constants and of its reply naming; the ten-second bounds
  (the engine's 30 seconds apply); the loopback check of each fixture URL and the omission of
  keys from output (A23); the `wss://`-only rule and the three-relay cap on a person's reads (A6).
  The fixed app's `QUERY-MILESTONE.md` and `ROUTING-MILESTONE.md` are gone: the scripts and the
  README state what they stated.
- A35. The `publish-as-account` app is folded into `account` and deleted. The engine gains
  `/signed create <secret_key> <content> --kind <n>` (moved out of `relay-auth`, which mounts
  the engine's; one command for signing outside Accounts), `/event publish-signed <event_id>
  --relay <url>...` (publishes an already signed event as signed, through `publish_in`, and
  waits) and `/event count [--kind <n>] [--author <key>]` (`Fava::count`; the only command whose
  kind may be absent, since a count over every kind gives no kind precedence). `/account sign`
  keeps the event it signs by id, in the state `/signed create` uses, so `/event publish-signed`
  publishes either. `scripts/publish.txt` proves publishing as the current and as a named
  account, signing without publishing (the event count stays 0 and the relay holds nothing),
  publishing the signed event with its author and id unchanged, publishing an event by an author
  absent from Accounts, and the refusals with no current account (`NoCurrentAccount`) and with no
  signer (`NoSigner`), after each of which the event count is still 0; `tests/scenarios.rs`
  checks both refusals by name without a relay. The script ends with `/event accept-signed
  <event_id>` (`Fava::accept`, the only e2e use of it): the accepted event counts 1 and the relay
  holds nothing. `scripts/auth.txt` publishes Bob's event to a
  relay that accepts a valid AUTH with no account current, then as Alice current: the session's
  policy answers as the challenge's required account (A31), so acceptance with no current
  account shows the challenge named the event's author. The `e2e` runs use the launcher profile
  `ordinary-auth-accept` for all three scripts and assert that every command line was echoed.
  Dropped from the fixed app, none kept by a script line: a publication whose signer is
  temporarily unavailable (the REPL attaches only local signers; the case depended on parked
  signer work); a switch of the current account while a publication is in flight (`/event
  publish` returns once every destination answered); the counts and revision of `Fava`'s
  publications around a refusal (no engine command reads them; the event count stands in);
  the three declined AUTH deliveries of the old app's `RecordingDecline` policy (a foreign
  author is declined by the `relay-auth` script, where the script is the policy, and the account
  REPL's default policy authenticates as the required account); the loopback check of each
  fixture URL and the ten-second bounds (the engine's 30 seconds apply); the old app's own event
  store and stdout scenario lines.

## Design

An e2e app is a small runnable program that uses fava2's public API exactly as an app would
(A8), against real relays, to do something a person can see. It is three things at once: a way
to try a fava2 feature as a user, an end-to-end test that the feature works, and a program an
agent runs to debug fava2 without mocks. Its main measure is developer experience: ceremony,
boilerplate, awkward conversions, or anything the app must own that fava2 should, is a fava2
defect fixed in fava2, never worked around in the app. The same holds for an app that has to
narrow what a feature allows, or carry state (such as the current account) fava2 already has.

### The apps

| App (`examples/e2e/`) | What it proves |
| --- | --- |
| `account` | The account vertical's REPL: generating keys; adding, selecting, clearing and removing accounts through `Accounts`; two watches across a burst of transitions, and closure after `/shutdown`; signing as the current or a named account; publishing as the current or a named account on a fixture relay and reading it back from the relay with the cache off; signing without publishing and publishing an already signed event, including an author absent from Accounts; the refusals with no current account or no signer; a NIP-42 challenge that names the event author; a subscription that follows the current account across a switch. Driven by five checked-in scripts (A18, A21, A35). |
| `reactive-feed` | A REPL (A27) over a feed that stays live as the current account changes: the current account feeds its follow list, whose authors feed their saved groups, and each group's state; relay connections open and close with that demand. |
| `relay-auth` | A REPL (A33) for NIP-42 where the script is the app's policy: a pending read decision, author-bound publications, a send waiting for a signer, declines, relay rejections, and stale results after reconnect. |
| `simple-groups` | A REPL (A30) for NIP-29 on two real group relays: group state, metadata and membership changes, one event posted to two groups, saved-group lists, and host keys checked against NIP-11, including a key that appears after the relay was first read. |
| `publication-progress` | A REPL (A29) over publication outcomes: exact per-relay answers, terminal fixed publications, routed ones that stay open and expand their route, a relay that drops the connection and one that stays silent. |
| `replaceable-update` | A REPL (A28) for editing a follow list from a chosen current record, and an optimistic race where a later replacement wins without the edit absorbing it. |
| `relay-query-routing-explorer` | A REPL (A33) for reading: NIP-11, a signed round trip read back from the relay, a live query whose authors change with a follow list and a settable key, and routed reads through Outbox then Fallback. Two checked-in scripts. |

Each app is package `fava2-<app>` (A1) with a README of what it does, how to run it and the public
API it exercises (A7). Keys are made for each run (A5). Apps are workspace members, so a change
to fava2's API updates them in the same change.

### The shared REPL

`examples/crates/e2e-repl` is the command engine (A10). A person types lines and a script pipes
the same lines; each result binds to a variable (A11, A12):

```text
# illustrative
$bob = /key generate
$me = /account add-signer $bob.secret_key
/expect $me.public_key $bob.public_key
```

A missing required argument is asked for at the terminal and fails a script (A13). Results are
JSON (A14). Checks are `/expect` and `/expect-failure` (A15). Every command has a 30-second
deadline, and `/shutdown` stops fava2 while the session keeps reading (A16). An app defines one
clap command enum that mounts the shared `/key` and `/account` commands beside its own and calls
`e2e_repl::run`. The engine builds its `Fava` inside the Tokio runtime, as every fava2 owner
requires: `Publications::new` takes the current runtime once and panics off a runtime, as
`fava-relay` does, so the mistake fails where it is made.

### Running an app

`examples/crates/e2e-support/live/run-supervised.py` is the one launcher (A4). It starts the
relays of one profile (`ordinary` and its `ordinary-auth-*` variants, `auth-matrix`,
`simple-groups`, `simple-groups-qualification`, `publication-progress`, `reactive-feed`,
`post-handshake-close`, and the single-relay `auth-*` profiles), passes their URLs to the app as
`FAVA_E2E_*` variables, runs the app, and tears every relay down. An app's `run.sh` (every app
but `account` has one) and its automated run use the same launcher and
binary (A3), so what a person runs is what the suite checks; a converted app's `run.sh` opens its
REPL on a terminal and runs a script given on standard input. `account` runs as
`tools/cargow run -p fava2-account`, interactively or with a script on standard input. Fixture
executables are prepared before tests, as [Verification](verification.md) describes; a missing
one fails the run, and no scenario is skipped. A person can point the explorer's `/relay sent` at
real relays (A6).

### Public API owed an app

The inventory below describes master before the scoped/default-only ruling. It must not preserve a
direct Fava operation: during the current refactor, dependent e2e commands and tests are deleted
rather than repaired merely to keep them compiling. Replacement proof resumes after the new surface
is coherent ([Scope](scope.md), [Verification](verification.md)).

Every public fava2 API is exercised by the e2e app of its area; an API no app uses gets an app
that uses it, and is not deleted for lack of one. Today no app calls `Fava::{accept, query,
watch, log_out, replace_signer}` or `FavaHandle::watch`; `Fava::count` is called by
`/event count`, `FavaHandle::{query, count}` by the REPL's reads and the explorer, and
`Fava::apply` by `/scope apply` (`git grep -n -E
'\.(count|query|watch|accept|apply|log_out|replace_signer)\([^)]' master -- examples/e2e
examples/crates/e2e-repl` finds those and the REPL's own `Session::watch`).
