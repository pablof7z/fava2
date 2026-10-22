# Miscellaneous

The user's demands about fava2 that belong to no area spec: how agents work with the user, how work
is delegated, reviewed and landed, how the user's words are recorded, and the documentation's own
history. Product rules that span every area (one owner per state, no legacy, names) are in
[Product](product.md); tests and gates are in [Verification](verification.md). One-off work
requests, and messages about other tools, are accounted for in the corpus record, not quoted.

## Requested

Quotes before 2026-09-03 were typed in the predecessor repositories (`~/Work/nmp`, `~/Work/fava`),
which fava2 replaced. They are kept where they are directions on how agents work with the user;
they did not change when the repository did. Each subsection is in time order. Repeats of a demand
are not quoted again; the strongest statement and every change of direction are.

### Asking and deciding

> how the fuck could I possibly make a decision when for most of those there's literally a couple of fucking words referring to some obsucre shit I have no idea what it means? each fucking decision needs to have the stuff I need to make a fucking decision

2026-10-14, current conversation; exact UTC time and session attribution unavailable.

> … Ask questions using $tts whenever you have a question that needs me.
>
> …
>
> Let's lean more on exploring stuff that I have already settled at some point, over asking me
> 10000 questions.

2026-07-14 11:35, Codex session `019f6021-3224-7762-a069-f33b203f9226`. A goal objective for
recovering the predecessor's requirements from its issue tracker and history.

> what behavior change? dude you give me zero context and you tell me that I have to decide?

2026-07-27 00:00, Claude Code session `d3584dbb-1a14-480a-9d23-eb4ed1a7b459`. The agent had asked
the user to decide on a behavior change it had not described. Repeated on 2026-08-24 in the
predecessor Fava ("how do you expect me to make a decision if I dont understand what the fuck I'm
deciding?").

> dude, just fucking merge! don't even ask

2026-07-27 00:15, Claude Code session `d3584dbb-1a14-480a-9d23-eb4ed1a7b459`. The agent had asked
whether to merge a finished pull request.

> your questions are asked in a way that makes impossible to answer; "GroupHostAuthority newtype vs
> bare GroupHost(RelayUrl) — you called overengineering on this once, and the newtype now buys only
> gate grep-ability.".... I have no fucking clue what that means... -- none of these questions are
> clearly asked... use examples or something.

2026-07-28 20:08, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. The agent had listed
open design questions in internal names.

> bro, you run that shit, I'm not here to run commands for you

2026-08-12 06:12, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. The agent had given the user
commands to run. Repeated at 08:55 the same day ("bro, why do I have to do that? you do that").

> ok, can you explain what the fuck you've been doing? I asked you for two simple guides to
> brainstorm on what things would look like and you went off into actually PRing them and I have no
> idea what else you'v ebeen doing; I was going to give you feedback on the fuckingguides and ask
> questions and shit!

2026-08-12 10:51, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. The agent had turned a
request for two draft guides into pull requests. The next message: "we are in $whiteboard session
dude". A brainstorming request does not authorize implementation.

> so you agree with whatever I say? if I now say it's an amazing idea you'll say "yeah, you're
> right, it's great"

2026-08-12 20:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`. The agent had reversed its
recommendation as soon as the user questioned it. Repeated in fava2: "are you just agreeing with me?
overfitting to what I said? or is this seriously the right direction?" (2026-09-06 21:19) and "your
answer feels very "yes boss" style" (2026-09-15 11:50).

> I stopped your jobs because we didnt converge on any fucking design! I told you to actually
> explain, with context, what the fuck were the different things that needed design work and you
> just ignored me and started sending fucking subagents to change things without my buy-in! …

2026-08-17 11:15, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. Agents must not change
things on a design the user has not converged on.

> "SourceAuthority renaming fold into #1396 or stay separate" -- bro, I don't give a fuck, I just
> dont like the name, stop asking mechanical stupid questions that YOU should decide

2026-08-17 18:57, Claude Code session `8cd692be-4e6d-425e-98e9-cd119b476aea`. The agent had asked
whether a rename belonged in one change or another. A minute earlier: "I shouldn't be the one
organizing what work goes before another work dude".

> … I only want to be asked for features that we want to support, and I want about the minimal design
> that would cleanly get us there, and before adding a bunch of crap like all these "fail safety"
> bullshit, I want to be asked whether it's worth it or not (with enough context to actually make
> the call)

2026-08-18 20:39, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> Another thing I should say is that many of the things I'm gonna be saying are actual questions
> because I'm very new to Rust. So I don't know how things work. So if I ask something, I expect
> you to send an agent out to check if the thing that I'm asking about makes sense, if it's
> idiomatic within REST and all those kind of things, you know? So just because I say, “Hey, what
> is this?” doesn’t mean it’s wrong. It’s an actual question, unexpected, for you to send the
> subagent to explore, to find out, blah blah blah, and to give me back an explanation so that I
> can understand what’s going on, okay?

2026-08-24 10:05, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. During an API review of the
predecessor Fava. A question from the user is a question, answered after an agent checks it, not a
verdict. Repeated in fava2: "when I ask questions, send general agents to investigate and then tell
me the answer, confirm with ok." (2026-09-10).

> By the way, if what I'm saying is, like, completely stupid, just let me know. And if there's a
> better way of doing this, maybe you know, and you want to suggest some different approach to what
> I'm getting at, what I'm trying to do, just, yeah, just let me know.

2026-08-24 10:15, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. While reviewing a crate
README's layout; an invitation to push back.

> … realize that I have no way of answering this questions; I need your guidance on whether this is
> the right model -- don't ask *me* this questions -- if they are real questions (and not
> make-belief/want-to-feel-that-I'm-doing-something) then send them to a subagent

2026-08-24 10:27, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. The agent had asked whether a
getter rule was meant to apply to every value type.

> my authority???? jesus, never say that again -- learn that right now -- send some sonnet agent to
> review and make sense of it and commit or whatever -- but never stall for some retarded shit like
> that bitch

2026-08-28 15:16, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The agent had said it needed
the user's authority to reconcile a dirty checkout and move `main`.

> don't you think tha a new architectural boundary should require EXPLICIT checking with me? look
> at how we started: I told you a "materializer" namespace is kinda too abstract of a concept for
> end user: that led you, without ANY type of check in with me AT ALL, to BLINDLY modify the
> architectural of the whole system???!??!?!
>
> I'm genuinely curious. Don't run any tools -- only answer. Objectively. No apologies.

2026-08-29 17:51, Codex session `01a04e64-7a70-7f03-b3bf-963ee14d6b69`. A request to hide an
internal name from applications had led an agent to create a new crate. The user then asked for the
general rule that would have stopped it, not one "overfitted to THIS particuarly example" (17:55).
This limits deciding alone: a new architectural boundary is checked with the user.

> … is the attach necessary? if I'm asking for something that demands complexity somewhere else or
> something like that dont just blindly make things happen, maybe I ask for some sugary DSL that
> adds a ton of compleixty somewhere else, if I don't know about the tradeoff then I can't assess
> whether things are worth the trouble.
>
> …
>
> whatever, I don't care. whatever is easier or right.
>
> …
>
> you are asking for a bunch of things, I don't know man, you advice, I want to keep things simple
> and clean architecturally. advice.

2026-09-10 11:45, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Answering a list of
questions about the ordered-routers design. The agent then listed the cost of its own choices; the
user corrected it: "I'm asking you to tell me what the demands I just casually say that would be
cool to have, what those would cost" (11:54).

> … Tell me more about the rules question.l you need me call on. Whenever there’s a question for me
> that I need to rule on because truly it’s very subjective and an answer can’t be extrapolated
> from prior decisions then add it to the pad with enough context, no jargon, examples and a code
> sample or two to help me
> Make the call.

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The same message's
first paragraph, on keeping `count()` (superseded 2026-10-22), is in [E2E apps](e2e-apps.md).

> obviously continue, don't stop mid way, give me something I can use to decide what to do next,
> not asking for permission before investigating further.... be more autonomous you fucking shit

2026-09-23 11:01, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`. The agent had stopped
to ask before investigating stale worktrees further.

> fucking realize how insanely stupid of a question 1 is.... how could this require human
> attention? it's such an obvious fucking answer!
>
> 2. accept and move on
> 3. nothing that was indicated to be deleted should remain with an exception, just fucking delete
>   whatever is there, if I said that "fava-publications-redb." shouldn't exist or whatever the
>   fuck I said, then why are you still keeping fava-publications-redb somewhere? /wtf
> 4. I don't give two fucks! do it in whatever is the right order?! you are asking so much stupid
>   logistical questions that I dont care about! I care about things getting finished, not about
>   fucking process you piece of shit! be pragmatic!

2026-09-23 11:21, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`. Answering four
numbered questions about finishing the open changes.

### Reporting and explaining

> that's too high level; explain the recommendations

2026-07-15 05:53, Codex session `019f6451-1e1d-7281-95c4-443a69f74a9a`. After a short spoken
verdict. Brevity does not replace the explanation.

> … publish a very high level update of what was accomplished once an hour via $tts29 (aim for a
> 60-90 second audio, keep it super high level, assume the listener doesn't know what any issue
> number means so explain for someone vaguely familiar with the high level) ; don't stop working
> until everything has been accomplished and verified and it's architecturally sound. …

2026-07-23 13:52, Codex session `019f8ecb-5339-78e3-8b9e-d113dd43b33b`. A goal objective. Spoken
updates run through the user's text-to-speech tooling; the first such request was "$tts give me your
explanation -- keep it high-level" (2026-07-11 16:12).

> (expand as in, in case I want to understand more what it is)
> avoid internal NMP jargon in the skimmable parts, its ok to use nostr jargon though, in the
> expanded parts, use NMP internal jargon if it makes sense but include a quick definition of what
> the different nouns are (i.e. if you say "The WriteIntent needs to blah blah blah" define in one
> or two sentences what the WriteIntent thing is.

2026-08-13 07:59, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`. For a report on issues,
after "I want to be able to skim this file, so write skimmable parts (terse, no unnecessary words,
short sentences, bulletpoint style) and expand on it below each skimmable/intro section" (07:57).

> when you explain things, explain them in english, not with a lot of internal nmp jargon that I
> wont recognize
>
> "Semantic replay execution"? "Semantic cancellation"?, "First-resource authority"?

2026-08-14 06:50, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`. Repeated through 2026-09-23:
"you are using really long lines with really jargony terms" (2026-08-19), "don't expect me to
know/remember what any fucking slug name means" (2026-09-23, below).

> your whole update report is mostly about the fucking governance bullshit
>
> …
>
> You are not talking about the sematic write, about the breaking of large crates into smaller
> pieces, you are not talking about the actual epics that matter; you are talking about
> make-belief-feels-like-progress bullshit that does LITERALLY nothing to no one.

2026-08-15 16:52, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. A status update is
about the product work that matters, not process or governance.

> … * status must be understandable without knowing internal names or internal jargon
> * must be easily skimmable -- no long sentences, simple english, terse.
> * must record carefully any assumptions that were made and the rationale behind them
> * must update the complete state of a very high level architetural map of any surface that has
>   been touched since the last explicit human checkpoint
>
> …
>
> The goal is that, if I see wake up in the morning I will see a report of everything that has
> been done, including decisions, whether the whole high level architecture of the system has
> drifted towards something that is wrong, etc.
> * while its ok to have an append-only part of the status, that reads more like a changelog --
>   that is NOT what I want -- I want something that keeps me up to date on what happened between
>   time X and time Y
>
> …
>
> I only want things that are relevant in the high level, things that might make me investigate
> if a decision was sound, if a fix was correct, what things are currently known to be working ,
> what things are known to be in flight, if something is blocking, etc, etc, etc.
> * important: every word should earn its keep …

2026-08-16 21:38, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. A skill for status
reports. The elided part of the map item: the map grows to cover every crate touched in the
session, with its responsibilities, until the user resets it. Then (21:52), after the first report:
"your report literally doesn't A SINGLE crate … this should include a map of how the crates relate
to each other in the existing architecture".

> about the skill: there is no "compress the report every X runs" -- the whole point is that every
> time you update it (which you should update every 30 minutes) the report will get removed the
> stuff that is not relevant, but there's no "compress" it must reflect the right state --
> compression every X runs means that every X-1 runs the report accepts irrelevant bullshti that is
> no longer true, or correct.

2026-08-16 22:01, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> what must stay in the report is the log of decisions made and their rationale -- again, at a high
> level and without internal jargon -- for example if in the middle of a session you decide that it
> no longer makes sense to use redb and instead we should just write events into a file (stupid
> example) that decision should be logged and not discarded so I can review it later

2026-08-16 22:03, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> the whole point of the report is that it will be updated -- I ucking obviously mean that every 30
> minutes you should have a cron that reminds you to fucking update it, but you should update it
> whenever something relevant happens, the 30-minute cron is just so you don't decide to forget
> about it

2026-08-16 22:04, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. This refines the
"every 30 minutes" of 22:01: the report is updated when something relevant happens; the timer is a
reminder.

> man, I'm so disgusted by your answers, literally every message you give me is a) an apology for
> something you got wrong before, b) has aboslutely no context of what the fuck you are talking
> about, c) you are not telling me what YES to do, you just keep hammering about how fucking
> useless you are, AND d) completely useless slop

2026-08-17 10:50, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> be specific, no analogies, use real concepts of nmp

2026-08-17 11:22, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. For a written
proposal: plain language does not mean analogies.

> every single fucking answer you provide MUST PROVIDE THE ENTIRE FUCKING CONTEXT I NEED TO
> UNDESRTAND WHAT IT IS YOU'RE FUCKING SAYIN

2026-08-17 15:42, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> motherfucker you are burying me on completely irrelevant things; I CANT POSSIBLY KNOW WHAT THE
> FUCK IS WAIUTING ON ME BECAUSE YOU TELL ME WHEN YOU EDIT A FILE, YOU TELL ME WHEN YOU MADE A
> MISTAKE EDITING THE FILE, I HAVE NO FUCKING WAY OF KNOWING

2026-08-17 15:46, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. The agent had relayed a
subagent's finding that changed nothing the user would do ("then why do you fucking tell me about
it?!", 15:45). A report carries what changes the user's action or waits on the user; the agent's
own edits and mistakes are not that.

> no, literally, add it to some fucking memory -- NEVER SAY IT AGAIN

2026-08-17 15:55, Pi session `01a00f23-e7b5-731b-8bd6-f3c65706d130`. About the phrase "load bearing"
("never say "load bearing" again; I don't know what that means", 15:55). Then:

> also add to your memory words I don't want you to ever use:
>
> * invariant
>
> and add that I want you to speak in simpler terms that I can understand, when you say "The
> uncapped-fan-out entry in the bug-class-ledger (row 4) argues observation delivery is
> waker-driven with a 1,000-handle falsifier" I literally have no fucking clue what you're saying.
>
> Restate it in human language with no fucing internal jargon

2026-08-17 16:02, Pi session `01a00f23-e7b5-731b-8bd6-f3c65706d130`.

> use `say` when you're done and ready for me to read things

2026-08-18 11:30, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. `say` is the spoken
announcement. Said twice the day before ("use `say` when you're done", 2026-08-17 07:08 and 07:18).

> don't talk to me about what the fucking tests do or dont do -- I'm talking about changing design
> and you are talking to me about the fucking tests? who the fuck cares you fucking retard?! never
> do thaat again, remember it right fucking now, moron

2026-08-29 18:31, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. The agent had answered
a design question with what two tests assert. Repeated 2026-08-31: "I don't care about the tests,
don't even mention that shit".

> … YOu have STRICT laconic rules in ~/.claude/CLAUDE.md -- you MUST heed them
>
> …
>
> And AT EVERY SINGLE turn end you MUST expliclty write "I NEED TO REMEMBER TO USE LACONIC MODE
> WHEN WRITING BECAUSE A STUPID FUCKING RETARD THAT FORGETS EVERYTHING"

2026-08-30 15:10, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. The user's
`~/.claude/CLAUDE.md` holds a "Laconic mode" section; the user pasted the same text into a fava
session on 2026-08-24 as the standard for written descriptions (10:59, under Documentation). At
15:12 the agent declined to write that sentence and offered a plain "Laconic mode." marker at each
turn end; the user answered "yes, repwat a reminder to use laconinc mode in EVERY turn end". First
asked 2026-08-19: "fucking re-read ~/.claude/CLAUDE.md
and stop talking like a fucking retarded parrot".

> not just at this, at anything, your answers are always absolute garbage full of padding, fillers,
> you write 1000 words for what could have been said in a single sentence. No matter how hard I
> prompt you, you always revert back to writing all this absoute garbage words.

2026-09-01 06:27, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Then:

> I dont want to say it when you drift; I want you to fix your fucking harness or your system
> prompt so you stop being so insanely useless, or research online via a bg agent how to make claude
> code so inssuferable. …

2026-09-01 06:28, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. The agent had asked
the user to "Say it when I drift"; the fix is enforcement in the harness or system prompt, not the
user reminding the agent.

> … that means there's a fuckload of coupling of responsibilities and you hid the defects in a little
> list of commas....

2026-09-15 10:09, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. The agent had listed defects
inside a sentence.

> use fucking code samples whenever possible to explain things

2026-09-17 11:17, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

> for each thing we explore, use a $pad to help me understand it, keep it brief and high level

2026-09-17 11:18, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

> … don't expect me to know/remember what any fucking slug name means... explain to me what it is,
> what it lands, whats the point …

2026-09-23 11:04, Claude Code session `f677fbe3-70c9-4a05-9801-1e9b246d8e95`. The agent had reported
open work by change names. Repeated 06:54 on 2026-09-24 ("You are simply answering by providing a
bunch of slug names that I don’t know what they actually mean").

### Checking before claiming

> … don't trust what it says: check that what it's saying it's true …

2026-07-14 10:06, Codex session `019f6015-a8d2-7a03-b2b9-e142db1c0434`. Reviewing a skill's
documentation.

> dont go off solely on the github issues; read the code, issues might not be relevant any longer,
> or might be stale, or innacurate

2026-08-12 05:55, Codex session `019ff470-44ba-7d70-bc8c-2d1b6c90d514`. The agent had assessed the
state of Android support from issue titles. Repeated 2026-08-15: "did you read code to arrive at
this conclusion or read some maybe-stale markdown doc?"

> we still have nmp-store/src/memory_store.rs even though you told me you removed it?

2026-08-13 19:29, Codex session `019ffad2-d4c5-7901-9e34-17ebc862225f`. The deletion had been
committed on a local branch and never merged.

> hasnt this already been widely decided? I did a very long session with an agent about all this --
> isnt that kind of stuff captured somewhere? maybe bdd scenarios? maybe an issue? maybe a doc? I
> think there was a PR that was literally just a very long markdown doc explaining this in great
> level of detail

2026-08-14 06:52, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`. The agent had presented a
design question the user had settled in an earlier session.

> why are you presenting me with shit that is a) already documented and b) sometimes already exists
> properly implemented!!!! dude you are making me waste your time! PLEASE fucking VALIDATE before
> presenting ANYTHING that you are not completely bullshiting around something that already fcuking
> exists!!! I don't expect you to say "ah, yes, whatever, I guess Ill do better" I expect A FUCKING
> REAL PROCESS CHANGE THAT WILL IMMEDIATELY ELIMINIATE THIS KIND OF ERROR, IT'S SO FUCKING
> FRUSTRATING!
>
> SO TELL ME LITERALLY HOW YOU ARE NOT GOING TO MAKE THIS KIND OF ERRORS, NOT BY TRYING HARDER (YOU
> WON'T, YOU ARE USELESS), BUT BY CHANGING SOMETHING REAL

2026-08-17 21:31, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> … 4. send one -- or many -- opus agent to review all docs -- not "grep" them, and contrast them
>   with all the findings, both these heuristics, and to read all the markdown files that had been
>   produced now to ensure that things are properly explained -- I want to avoid
>   partially-hallucinated content in these reports. Actually fucking read them; the amount of
>   times I had to re-explain something to you after you had told me something completely
>   incorrect only to turn out that you hadn't looked at the code right and hadn't looked at
>   documentation AT ALL -- I want to completely avoid that.

2026-08-18 10:35, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. Minutes earlier: "why
grepping known gaps instead of actually reading it?"

> are the code samples on the readme real? or are they hallucinated? those API surfaces look
> NOTHING like the stuff in the $pad fava2/architecture

2026-09-06 19:04, Codex session `01a076f8-f2ec-7c71-afe7-8649653db631`. About crate READMEs an agent
had written.

### Delegation and agents

> … your agents should be skeptical and grounded; don't just follow ideas because they sound good or
> legitimate, they need to prove that it's a good direction and that the recommendations are not
> followed just because they're there. I want strong arguments. …

2026-07-12 14:24, Claude Code session `d39dcb3c-b90d-4866-8b0a-331d69a0a26c`. Sending Opus agents to
explore outside feedback on the predecessor NMP.

> go ahead -- background agents -- you are only orchestrating work

2026-07-26 22:14, Claude Code session `d3584dbb-1a14-480a-9d23-eb4ed1a7b459`.

> and you should really stop implementing stuff yourself and instead delegate it to one of your
> subagents; you keep making edits here where you should only be directing subagents for that!

2026-07-28 23:07, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Repeated 2026-08-24
("you are supposed to delegate work, always!") and 2026-09-09 in fava2 ("Don't code yourself, send
subagents to code, review, ideate, sample, test", below under How the user's words are read).

> use multiple subagents to work in parallel whenever possible

2026-08-12 20:14, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. Repeated often, last
2026-09-19 in fava2: "it sounds like the work is going very sequentially and slow -- why?"

> and keep anything you write in the channel, very telegram-like, only tag/reply when seriously
> necessary -- otherwise write without tagging or simply ACK

2026-08-13 21:49, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`. About the channel agents
share. Earlier the same evening: "prefer bulletpoint style updates when having to say multiple
things", "use ack instead of reply when all they need to do is say "ok" or something" (21:24), and
"you seriously didn't need to reply to that 9f1bc1 message, an ACK would have sufficed!" (21:43).

> also, if for a really long period you see no progress whatsoever, agents arent talking, work is
> not being done in worktrees, etc (for >45m) take over and start launching subagents to continue /
> carry on the remaining work.
>
> at all times ensure you protect your context window and ALWAYS delegate any work: exploration,
> research, planning, reviewing, prioritizing, and if it comes to it: development + PRing +
> merging.

2026-08-13 22:15, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. Instructions to a
watcher that oversaw other agents.

> " Never state a premise as fact in a brief. Ask it" is correct, but then you say: " name the
> command that would falsify it and confirm it was run." which mandates how to check. The second
> one is wrong, you should ask, but not mandate what's the way to answer (otherwise that's just
> pointless delegation) …

2026-08-14 07:32, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. Reviewing the agent's
own rules for writing briefs.

> for whatever is about coding, searching for stuff, use sonnet agents, for stuff that requires
> better thinking, use opus subagents

2026-08-15 13:27, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. In the predecessor
Fava on 2026-08-24, after a fast model had misjudged a naming question: "yeah, you used a haiku
(fast) that agent sucks".

> whenever you send a subagent ensure you apply delegate-minimal

2026-08-24 10:06, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. Delegate-minimal is a skill for
delegation briefs that state the outcome and leave the method to the delegate.

> literally your prompt, fucking literaly, doesn't even ASKS the question! literally there's nothing
> for the agent I'm going to give that shit prompt you wrote to to know what I want, what's the high
> level current approach, what's the goal of the exploration/ideation.... nothing

2026-08-25 17:40, Codex session `01a039bd-5819-76c3-80dc-0f577b0d9df0`. A brief leaves the method
out but carries the question, the goal and the current approach. In the same minute: "[Ddon't use
the prompt-optimizer -- it's a fucking piece of shit", repeated in fava2 on 2026-09-04 (below).

> you must NEVER conduct your own research.
>
> FUCKING NEVER

2026-08-31 11:10, Pi session `01a05778-1709-757a-8615-ff510ce0c0d4`. The agent had run searches
itself before delegating an investigation.

> … you DELEGATE WORK, you piece of fuckng garbage, DELEGATE! DELEGATE AND FUCKING TRACK AND ENSURE
> THINGS FUCKING ACTUALLY GET DONE, YOU PIECE OF RELENTLESS SHIT
>
> …
>
> delegations MUST be direct, NEVER micromanage, just tell the agent what needs to happen not HOW
> to make it fucking happen.
>
> …
>
> and if I say "fix x" or "update your fucking prompt to say xxx" I ALWAYS MEAN THAT YOU YOU NEED
> TO DELEGATE THE FUCKING TASK you piece of shit! you track it, so you don't lose track of shit I
> told you to.
>
> before completing a turn you MUST always ask yourself "what would pablo say? how confident am I"
> if you are anywhere somewhat confident, do the thing. Anytime you are asking for authorization,
> some governance bullshit, just fucking act, never ask "should I fix it?" I literally said "ask
> for forgiveness, not permission". …

2026-08-31 11:25, Pi session `01a05778-1709-757a-8615-ff510ce0c0d4`. An idea in the same thread, not
settled: a delegation procedure in the agent's system prompt (gather the request, decide what to
track, draft the brief as a generalist who knows less than the delegate, check it, send it), 11:54.

> wrong, kill that agent -- this should have been a fucking steer to the CURRENT agent you already
> had with context on this -- you fucking moron

2026-08-31 11:42, Pi session `01a05778-1709-757a-8615-ff510ce0c0d4`. The agent had started a new
agent for a follow-up instead of steering the one that had the context.

> … this session MUST NOT write code under any circunstance, you MUST ONLY delegate to ultracode
> workflows, and merge their work, pragmatically, back into main -- no questions, use opus or fable
> subagents to get second opinions. …

2026-09-02 22:14, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. A goal objective. Its
product half (remove polling and arbitrary limits, model state as state machines) is in
[Product](product.md).

> … scope the workflow to ONE thing to see if your shit actually works
>
> …
>
> present gfucking resutls as soon as possible instead of making me wait 10 hours and consuming
> 10000 bviollion fucking tokens …

2026-09-03 11:38, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. A multi-agent mining
workflow for the first fava2 specification. Minutes earlier: "use sonnet agents instead of opus from
the get go".

> dont use the prompt-optimizer skill -- it sucks

2026-09-04 19:02, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`. The agent had said it would
write a research brief with that skill. The second time (first 2026-08-25, above).

> stop, you don't need to do ANYTHING with fucking skills, just fucking delegate SAYING TO FUCKING
> USE THAT STUFF, FUCKING STOP UYOU PIECE OF SHIT, I TOLD YOU TO TELL THE AGENT TO USE THOSE SKILLS
> WHY DONT YOU FUCKING INCLUDEW THAT FUCLING THE WAY I FUCKING SAID IT YOU PIECE OF OVERSTEPPING
> MOTHERFUCKER!

2026-09-15 10:36, Pi session `01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`. What the user tells the
orchestrator to pass to a delegate is passed on as the user said it; the orchestrator does not act on
it itself.

> why are you constnatly using mosaico_wait? is it your way of polling without polling? I dont get
> it, why can't you just wait for the agent to wake up when its done if that's what you're doing?

2026-09-19 10:26, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. The agent had been waiting on
agents with a polling command.

### Reviews

> review profoudnly and guard. If something becomes readily apparent that bad design leaked in, fix
> it properly and completely.

2026-07-26 01:58, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`. A goal objective, repeated
through that session.

> send an opus subagent to review your proposal through /cohesive and /simplify 's vision

2026-08-17 15:08, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> /loop 30m send an opus subagent to review if the work that is being done is sound and simple, if
> there's a simpler approach that accomplishes, pragmatically, and with architectural soundness, a
> similar approach with less machinery. Review all work makes sense, is tested and landed and
> doesn't self-rationalize building things that are totally YAGNI. …

2026-08-18 21:44, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> … I dont know what to do to prevent agents from completely disregarding architectural decisions

2026-09-10 08:39, Pi session `01a08a4c-c111-748f-80bf-21a872f8c030`. The user had pasted another
agent's proposal full of glue code between owners and pointed the session to the architecture pad,
which argues for signals and single owners. The Opus review of every design decision (2026-09-12,
under Loops) answers this.

> why do I need to point to all the stupid shit that is obviously wrong myself? why don't you get
> someone to validate if what you propose to me makes fucking sense? if it's /cohesive ? if there's
> better appraoches or YAGNI shit? why do I need to catch ALL your MANY errors???

2026-09-14 16:25, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. The user had found
several errors in a proposal the agent presented.

> "my review" do you really expect me to review the fucking code? no, use an agent to review;
> ensure it doesn't bike-shed, ensure things follow the intended design, that it's pargmatic, that
> it doesn't add bullshit dogmatic complexity for no reason, things need to be simple and do the
> thing they are supposed to do and not break SRP or YAGNI rules.

2026-09-23 15:57, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent had left
finished changes waiting on the user's review.

### Loops and the loose-ends pad

> … Your methodology is to stay silent unless you observe that the agents working are going seriously
> in the wrong direction, forgetting something important, or creating a bad design/architecture.
>
> …
>
> Never act or recommend or redirect without first consulting deeply with a subagent (opus) to
> double-check your thinking.
>
> …
>
> Important to also not over-index on burocracy and dogma it's completely acceptable if master's CI
> is red/broken for a while -- there are no external consumers so it's ok to be pragmatic and take
> such a shortcut if it will lead to avoiding unnnecessary ceremony just to get to the same
> destination.

2026-08-13 22:08, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. A 30-minute loop for a
watcher agent.

> … you should probably do something like this every hour or so to ensure that things don't fall
> through the cracks -- the disk keeps ggetting full from so much garbage being left behind …

2026-08-25 19:45, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. About abandoned worktrees and
temporary directories. Then:

> also, you have a fuckload of idle agents -- maybe schedule a cleanup every hour or so? don't you
> notice you have a lot of idle agents? why are you not closing them?

2026-08-25 19:52, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Repeated 2026-08-28 ("you have a
ton of idle subagents -- do you still need them, if not -- clean them up") and 2026-09-01 ("clean
out your idle agents").

> … Remove them from the pad once merged into main; don't just leave them in the pad; one things in
> the pad have been addressed it should be empty.

2026-08-30 15:04, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> Ok do it. Because I don’t think you are getting notified on subagent completion?

2026-08-30 20:07, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. Via Telegram. The user had asked
"Do you have ability to create checks every 30mins to check on progress?" (16:50) and the agent had
offered a recurring 30-minute progress check. Two days earlier: "Just do a loop every 20 minutes to
check if things are moving forward" (2026-08-28).

> create a 30m loop to continue improving, refining, extending the pad, making architecture more
> concrete, API shapes more concrete, reviewing auxiliary material like the tmp/ transcripts and
> other things, to inform decisions, even writing shape proposal of e2e apps that showcase proposed
> API shapes and using deep reasoning agents to retrieve feedback on the DX that is resulting, the
> cleanliness of the proposed state machines. In essense, use this 30m loop to ensure that things
> continue moving along, advancing, and becoming more concrete and realistic to capture all the
> nuance and de-risk the proposed architecture.

2026-09-03 21:55, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. About the `fava2/architecture`
pad.

> We’ve discussed and opened a ton of things during this session and I fear we might be having
> things that are falling through the cracks. Start an artifact that is a very simple minimalistic
> markdown with all the topics, architecture, questions and everything that we started exploring
> during this session but that we haven’t settled yet. No jargon, as little flowery wording as
> possible (respect laconic mode) no narrative or over the top prose. Straight to the point. I
> basically want a list of all the things we started discussing but that we either moved on to talk
> about something else (either in this session or other recent claude or codex or ~/.pi/architect/
> sessions in the fava2 project. Put context in each bulletpoiint so i rememwber what it’s about,
> including quotes of things i wrote, pulled from analyzing the conversations with these different
> agents.
>
> Use mumtiple sonnet subagents to explore all these conversations from the past few days as well
> as from this current conversation with you.

2026-09-11 18:17, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> Add a loop of 3h to keep a pad updated with the loose ends documented.
>
> When something completes don’t just leave it there; remove it. The pad should reflect all the
> things we have in flight; when someone lands it’s no longer in flight or an open loop so we can
> remove it from the pad.
>
> Keep the pad accessible via ngrok and provide me the url. No auth needed.

2026-09-12 08:44, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. Then:

> Add a 1h loop to ensure that things don’t stall. There’s a lot of work to be done and you plus
> subagents should be able to make all the calls that are still needed if some are needed. I’ve
> already provided enough pointers on what’s the overall architecture I expect. Always optimizing
> for clean architecture, /cohesive /simplify SRP and very clear and clean ownership of
> responsibilities, signals, and stuff like that. Use your own judgement. Full on autonomy mode.
> Every architectural/design decision should be reviewed by an opus subagent that primes its
> context with the directives I’ve been consistently giving. No hacks, no backwards compatibility.
> SRP. Clean crates. No leaking of boundaries or unnecessary coupling of different concerns. Add a
> 2h loop as well wondering “what does fava2 need to support/do to enable normal client
> developments, perhaps keeping notes of stuff that applesauce, NDK, Welshman, quartz nostr
> libraries provides for a great nostr development experience. As well as similar 2h loop
> critiquing the DX from an e2e app building experience (ie read the e2e agent notes and directives
> I mentioned in codex/pi/claude conversations in fava and fava2 about the idea of using REAL e2e
> apps with a REPL interface that allows for automation so agents and users can test real e2e
> across different verticals. The agent that executes this loop should either build a new repl
> following the advice/directions in the pi/codex/claude sessions I’ve had in fava and fava2
> projects, or review existing e2e apps to review if fava2 is imposing a subpar API or forcing apps
> to care about things that a library should typically own.
>
> We want PROPER JUDGEMENT and a lot of extra atenttion to names (crates, structs, methods,
> functions) chosen and APIs that each crate exposes. Ensuring good names and clean
> responsibilities on those interfaces is the absolute key.

2026-09-12 09:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. This sets the standing
loops and the Opus review of every design decision.

> Don’t keep the artifact updated. Remove it. Only use the pad

2026-09-12 09:16, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The agent had also
published the loose ends as a web page.

> put the loose ends thing on a fava2/loose-ends pad and delete the the fava2-pad bullshit you made

2026-09-14 14:00, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The pad
`fava2/loose-ends` is the result.

### Landing work

> this will be a large refactor; I don't want to get in a bunch of back and forth to satisfy some
> fucking tests and some compilation while we make all the changes; all code that depends on any of
> hte stuff that is changing should be DELETED. Completely deleted. Once things work and we can prove
> they work we'll bring back the features and code and tests we deleted. Changes should be merged
> into master frequently and constantly.

2026-10-10, current conversation. For this architecture refactor, deletion is the first response
to dependent surface; logical progress lands on master frequently. Interim compilation and tests are
explicitly not goals (see [Verification](verification.md)). This does not authorize keeping a
replacement unproved once the refactor is finished.

> wait; are you saying that you were working on fixing a bunch of things and you did a bunch of
> disjointed things in a single git worktree to make a single huge PR? seriously?

2026-07-26 11:11, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`. Then, to another agent:

> just to be clear: the other agent got assessinated because it tried to do one huge PR with ALL
> unrelated fixes that had been identified; I obviously expect you to not make the same terrible
> mistake or you will meet the exact same fate

2026-07-26 11:24, Claude Code session `d3584dbb-1a14-480a-9d23-eb4ed1a7b459`.

> remember to clean git worktrees you no longer need constnatly

2026-07-27 00:37, Claude Code session `d3584dbb-1a14-480a-9d23-eb4ed1a7b459`.

> if there's stuff to fix, let's do it afterwards

2026-07-29 08:28, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. Just before: "I need
you to land this stuff asap". Repeated 2026-08-13 ("you can fix things later if its kinda ok").

> publish them as PRs and leave them unmerged but ready to go

2026-08-13 06:18, Codex session `019ff9c5-327d-7640-8c82-04576cd686a5`. For two pull requests.
Changed three hours later for the same pull requests:

> if they are ready fucking merge!

2026-08-13 09:46, Codex session `019ff9c5-327d-7640-8c82-04576cd686a5`. The agent had left them
unmerged because of the earlier instruction. Ready work is merged; the earlier message was not a
standing rule.

> very important that we don't end up with a massive refactor; we want to move things in the right
> direction, and at the right time / with the right sequence -- not create one massive refactor or
> a massive PR that attempts to completely changes the entire project and that becomes an
> impossible-to-land massive refactor -- small, contained PRs that do one thing right and move the
> codebase in the right direction for the win!

2026-08-13 20:34, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`.

> dont allow your PRs to continue to grow in responsibilities and scope; if things need fixing
> track the issue, land the PR and fix in a followup

2026-08-13 21:10, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. Then: "the more you delay
your PR, the more you allow it to grow, the less likely it is that you'll ever be able to land it".
Then:

> land IT EVEN if there's something to fIx!

2026-08-13 21:11, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`.

> are the agents being too conservative with small PRs? I asked for that, but are they overfitting
> on that command or are they scoping work appropriately?

2026-08-14 06:14, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. A minute later: "if
the judgement comes back that they overfitting and work chunks should be slightly more ambitious, do
say that on the channel". The user asks whether the small-pull-request rule is being overapplied.

> end state of this work is to finish with no other git worktrees; anything that should be salvaged
> because its important work we want to resume should be draft-PRed and worktree removed

2026-08-17 07:02, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. Then:

> actually do clean git branch for anything that is not unfinished -- i.e. we are CLEANING UP,
> local and origin -- if there's shit that's has accumulated that is already merged, [replaced],
> etc, etc, I want to actually cleanup everything without losing work that needs to be completed
> and revisited, etc

2026-08-17 07:13, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`.

> these cleanup: don't rewrite history, new commit

2026-08-17 09:12, Pi session `01a00ed0-cb21-7996-ac3f-289c9517d8bd`. The same session had rewritten
history once to purge large files; for the documentation trims then under way the user asked for a
new commit. It is said of those cleanups only.

> you are trying to do too many PRs -- start scoping PRs more broadly; particularly for deleting
> things

2026-08-19 07:44, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`. This changes the
2026-08-13 demand for small pull requests (20:34, above): scope them more broadly, especially
deletions.

> yes, I want the work you did to be useful, not to sit uncommitted in some other worktree

2026-08-24 09:03, Claude Code session `cce992c3-cea6-4ec2-8bd3-19499ef52426`. The agent had asked
whether to merge finished work from a worktree. Then: "if you're done, merge it, obviously".

> 1. commit all that works
> 2. so what, red is expected, this is a wip effort

2026-08-24 11:18, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. The agent had asked to commit
only its own slice on a dedicated branch, leave the other work in progress uncommitted, and note a
pre-existing red check as out of scope. Red builds during work in progress are tolerated again here
(first 2026-08-13 22:08, under Loops; in fava2 2026-09-14, below).

> use worktrees; NEVER switch this ot another branch!

2026-08-24 11:18, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. The agent had switched the
shared checkout to another branch.

> the more you allow a repo to accumulate unmerged work, the less likely it is to ever be able to
> be merged -- this is a very important you need to learn right now

2026-08-25 10:57, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> "Your “no commits without explicit authorization” rule prevented committing"
>
> WHAT?! I never said that!

2026-08-25 10:58, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Quoting the agent, which had
said the user's rule forbade commits. The agent then conceded the repository rule forbade pushing
without authorization, not committing. This changes any reading that commits wait for the user.

> you can always push -- remove that annoying restriction

2026-08-25 19:38, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. This changes the no-push rule
of the predecessor's repository rules.

> do you not understand that "just in case" is pollution? if there's no good reason to keep
> something then dont keep it, if there's good reason to keep it then it should be fixed and worked
> until its merged....

2026-08-26 12:46, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. About backup directories the
agent had created. Earlier: "heads up that agents tend to overly preserve/rescue/backup things"
(2026-08-17 07:25).

> anytihng you don't merge to main is not finished

2026-08-28 14:15, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> is branch main-keepers yours? why arent you working on a worktree and merging once done instead
> of fucking up the base dir?

2026-08-29 19:53, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. An agent had worked on
a branch in the shared checkout. Repeated 2026-08-30 ("Your work should be happening in a git
worktree. Move the base branch back to main asap and move your work to a worktree") and in fava2
("do it in a git worktree btw", 2026-09-14).

> … Keep the local path for now …

2026-09-05 12:18, Claude Code session `ad276c09-ef2e-4218-9d20-cfcba77faef2`. An answer to an
agent's multiple-choice question: Mosaico was to depend on one pinned fava2 revision, but fava2 has
no git remote. Of pushing fava2 to a git remote, vendoring it into Mosaico, keeping the local path,
or publishing its crates, the user chose to keep the local path for now.

> … wouldnit it OBVIOUSLY be better to just.... you know.... ask me and commit things???? instead of
> doing this retarded workarounds???!?!??!! …

2026-09-09 14:57, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The agent had recorded file
hashes to track uncommitted work instead of committing. Then:

> dude, you are in charge of things, so if fucking shit is not committed/merged its on fucking you
> to do it!

2026-09-09 14:59, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. After the agent asked
permission to commit. Then: "holly shit you hadn't been committing anything all this
time??!??!?!?!?! wow" (15:03).

> no need to manualy migrate shit that will get deleted once migrating it finishes just to satisfy
> merging something without breaking some fucking build, who cares.... be pragmatic

2026-09-14 20:14, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. Code about to be deleted is not
migrated only to keep a build green while a change lands.

> let's focus on minimal changes, don't change anything just because I use the wrong name like
> "Signer" or "Account" -- stay focused on the minimal possible change we can ship related to this
> scoped() thing -- I want to land things, not eternally expand the scope of things

2026-09-17 08:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> track all the tasks of this thing on the tracker and don't let stupid bullshit burocracy like
> this one from stoping work
>
> I DEMAND COMPLETE FUCKING EXECUTION, NOT FUCKING BULLSHIT STUPID EXCUSES

2026-09-19 09:13, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. The agent had paused a change
because a task depended on another change.

> nothing can continue just because of a single decision about a specific one little cache thing? seriously? NOTHING else can proceed????!

2026-10-14, current conversation. This corrects the earlier pause: an unresolved local cache-I/O
decision does not halt independent authorized work. It does not approve a cache-I/O policy.

### Architecture and implementation

> and even broader; let's send a bunch (5? 10? 20?) subagents to review all corners of nmp to
> ensure that we are sticking to proper engineering, proper SRP, DRY, that we understand properly
> and respect the responsibiltiies of the different modules and avoid leaking concerns and gluing
> together module that shouldn't be.
>
> (even if something was "accepted" because someone wrote a document saying that it was ok to make
> a hack; that's not "accepted")

2026-07-26 01:22, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`.

> include reviewing all gh issues, open PRs -- just because an app says that it wanted to use it or
> that its using it don't allow bending the soundeness of the architecture; there are ZERO
> backwards compat concerns.
>
> The only concern is utter architectural soundeness and cleanliness.

2026-07-26 01:23, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`. *Adjacent* (product): the
no-legacy rule is product-wide.

> … conventions should have a doc that expands on them AND a quick pointer in claude.md and
> agents.md; backwards compatibility should mention no external consumers and that clean
> architecture is the absolute priority.

2026-07-28 22:43, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`. About the
predecessor's repository conventions.

> what about feature flags? I hate when sometimes agents add something I request behind a feature
> flag (I don't mean rust  features concept, I literally mean stuff like "enable_bla_bla=1"

2026-08-13 09:23, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`. The agent agreed and offered
to write that into the predecessor's development skill (the user named it "mosaico-dev" and
corrected it to "nmp-dev" at 10:18); the user answered "ok, add it" (09:27).

> /goal ok, its completly hallucinated; also delete, delete the files, delete the script, delete
> the CI bullshit, delete the agents.md comment, delte, delete, delete -- we are REMOVING stupid
> things, we are REMOVING LOC, we are REMOVING surface, ok?

2026-08-13 19:32, Claude Code session `1555a6a2-5086-48e3-9e95-2478574b6efa`. A goal objective after
the user found an agent-invented API-surface generator, its script and its CI job.

> I want you to keep in mind $cohesive and $simplify guidelines; complexity and indirections should
> really earn its keep -- we should lean towards not violating YAGNI rather than too early
> acceptance of adapters and complex abstractions "just in case". While retaining a sound
> architecture.

2026-08-13 20:33, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`.

> "A one-file,
>   test-only correction now has its own issue (#1478)"
>
> this is way too much dogmatism; you don't need to create an issue for something so stupid, just
> put in a PR and merge it -- be a bit more pragmatic, you are following too much burecracy/dogma

2026-08-13 21:44, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`.

> … (guidelines such as "no huge PRs", "no dogmatism/unnecessary burecracy", work towards the right
> thing instead of trying to do some massive refactoring that will never be able to merge, etc)

2026-08-13 21:48, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`. The end of a long message
that pastes agent reviews for context.

> your Gist about the refactor is totally focused on LOC reduction; that's more like a vanity
> metric, LOC going down is a sign of progress, but it's not the real interesting part -- what we
> want is simplification of the codebase, improvement of architecture, SRP improvements, reduction
> of coupling and any of those proper architecture engineering stuff.
>
> not just LOC comparisons.
>
> keep the main thing the main thing!

2026-08-14 07:36, Claude Code session `40665f42-8c2b-490e-84f9-835e5efe2bbd`. The next day: "all
that matters in your work is how many moving pieces are still flying, not how many fucking PRs are
open or not" (2026-08-15).

> review what has been implemented and determine if there's unnecessary edge-cases that would never
> happen, like the "protect from a blocking callback" that was built -- use multiple subagents to
> review in parallel -- report bullet point form $high-level

2026-08-15 07:22, Codex session `019ffcc9-3998-74f0-871d-50085de385d7`.

> … this is the kind of bullshit you are supposed to be deciding by yourself: any governance fucking
> shit should be made a lot more pragmatic

2026-08-15 14:35, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. Quoting the agent's
report about a check that passed with a whole public API deleted.

> nothing is "sanctioned" -- every bullshit that is sanctioned is some hallucinating agent taking
> the easy way out

2026-08-18 18:24, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`. About an agent's list
of "sanctioned" exceptions.

> where are these conventions coming from?!??!?!? I want all that garbage stupid rules DELETED
> COMPLETELY

2026-08-19 09:17, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. About rules in the
predecessor's repository documents. A minute later: "even if committed by me, all that bullshit is
written by agents".

> 1. Don’t even ask; of course. Check. Remove anything that’s dead code. Always (remember this) …

2026-08-29 23:12, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. The agent had asked
whether to look at two new dead-code warnings.

> … * favour state machines or some thing that makes state transition very explicit
> * favour signals over cross-domain knowledge
>
> …
>
> * very pragmatic design -> prefer less surface over complete broad, all-corner-cases-coverage
> * any type of complexity must be clearly stated and guarded and extremely earned …

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Preferences for an
architect agent's prompt, written the day fava2 started. *Adjacent* (product): these are
architecture rules for every crate.

> that stuff seems mostly about coding/implementation? this should be about architectural design,
> so I would even say the "Don't redesign what you weren't asked about." is literally the opposite,
> if I say "we need X" and it makes the design for "Y" more awkward, it's much better to be aware
> of it, perhaps the fact that it makes Y more awkward or weird makes "we need X" not worth it.
>
> all considerations for the design should be considered in the whole; all designs additions to be
> considered hollistically, perhaps a design to add X, making Y awkward means there's a better way
> to do both X and Y that hadn't been considered.
>
> everything is flexible. cohesiveness in the architecture makes things better

2026-09-03 08:03, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. About guidance to
import into the architect agent.

> revise, revise, revise; just because something is *currently* designed as X doesn't mean is the
> right way. just because something is *implemented* as y, same thing.
>
> "current impleemtnation", "current tests", "current consumers" have literally ZERO bearing on
> what is true and what is right.
>
> There was consensus that the earth was flat for a long time, but that had literally no bearing at
> all on the shape of the earth.

2026-09-03 08:10, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Repeated in fava2:
"how subscriptions work today is completely irrelevant about how they SHOULD work" (2026-09-10).

> 'silence is not a requirement' is strictly wrong -- it's the opposite -- I shouldn't have to
> state everything, I won't be able to. I expect proactive exploration of the space, proactive
> research (i.e. what else does adjacent libraries x, y and z do? what do they support? how do they
> architect this requirement?)

2026-09-03 08:32, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. The agent had written
"silence is not a requirement" into the architect prompt. What the exploration finds is the
agent's design, not the user's words (see How the user's words are read).

> add that the agent should defend natural idioms; the user might explain something in typescript,
> the qgent should consider it from the perspective of the natural idioms.
>
> when working with a new framework or language or whatever it should go out and gather very high
> level guidance (like from an `npx skills` or something) to get general guidance on architecting,
> designing, for that technology/language, etc, and adapt the *IDEAS* from the user into what is
> idiomatic. If the way a user explains something in typescript or english or something doesn't
> translate into a proper design, API interface, etc, it should provide the re-architected
> approach.
>
> the agent should maintain cohesiveness on the design and should consider the right tool for the
> right job, jsut because the user uses an example to illustrate one part of the intended design in
> functional programming style, another with event based architecture, another as a monolith and
> some other stuff as imperative programming, the agent should defend a hollistic cohesiveness that
> is CORRECT.

2026-09-03 09:26, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> don't you need to find some rust high-level guidance?

2026-09-03 09:33, Pi session `01a0669c-4191-7715-86fe-994194572b56`. On fava2's first day, after
"we're going to be working with rust" (09:32).

> … investigate the NMP and Fava v1 codebases to determine the intention of how the thing was to be
> handled (understanding that both NMP and Fava are failed codebases so it should be taken with
> some skepticism), and concurrently research on codebases of other libraries like ndk, applesauce,
> welshman, amethysts' quartz, to compare how the thing being researched is
> handled/implemented/how-it-works in those libraries, as a way to compare, inform, etc. …

2026-09-03 21:08, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. For a research flow an agent was
to build. The predecessors show intent, read with skepticism; other Nostr libraries are compared.

> … "retain enough output to know what actually happened" >>> how about fucking improving the tooling
> instead of working around limitations???!?!?!??!?!?!?!?!?!!
>
> it sounds like all the bullshit reasons you've been reaching for fucking python is to get around,
> in fucking manual, one-at-a-time way, of stupid limitations that shouldn't exist.... how about
> keeping the big picture in mind and making hatever fixes are needed estructural instead of making
> bullshit to not have to improve thins properly

2026-09-09 14:57, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. The same message as under
Landing work. Earlier, about editing files: "why are you using python to write the file instead of
Write() tool?" (2026-08-17), "are you using python to edit files again?" (2026-08-19).

### How the user's words are read

> … the existing agents created a lot of bullshit requirements that were captured in the github
> issues that are completely beyond the requiments stated by the user -- with a lot of completely
> uncalled for complexity. …

2026-08-15 07:28, Pi session `01a00451-2510-7459-854f-50707bc870cc`.

> did you literally only publish the couple examples I asked for instead of extrapolating from them
> into "every high level feature nmp should support"? "offline first and publishing" were literally
> just two examples.... it's like saying "1... 2.... " I don't expect you to think that there are
> no longer integers in the universe...

2026-08-19 19:48, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`. The user had given two
examples of what an overview should cover. Repeated 2026-08-23 ("don't overfit on ShortfallReason --
that's an example!").

> No. You fucking retard. I don't want you to fucking do everything that I'm high level explaining
> grossly how it's supposed to work. This is a design that should be able to work. This is not for
> something to fucking... to heed without any thought. You fucking moron. This is so insanely easy,
> but it needs to be checked. It needs to be fucking contrusted with the code base. The code base
> needs to be simplified, you fucking moron.

2026-09-03 06:24, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. About a design sketch
the agent had adopted literally as the answer, without checking it against the code.

> and you are still not showing me what causes what, which crates are reponsible for what... no
> matter in which direction I ask you to go, you leave all prior instructions behind...

2026-09-09 20:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. A new direction from the user
does not cancel the user's earlier instructions.

> start moving planning and implementations in the right directions; use common sense, $cohesive
> and $simplify -- I've been clear enough of what I want and there's an insane corpus of knowledge
> on my conversations in codex/claude/pi on how all this shit should work from a 10000-foot level
> view; I expect you to do the right thing and apply the principles we've discussed in this
> conversation, and in
>
> …
>
> -- crates should present and receive demands, manage their own state, signal readiness, and
> remove all insane coupling and stupid yagni abstractions -- I'm pointing in a direction, not to
> be taken literal in what I'm saying -- use common sense. Don't code yourself, send subagents to
> code, review, ideate, sample, test, etc, etc

2026-09-09 21:48, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. A goal objective, repeated
through 2026-09-10. The elided name is an architecture document being retired.

> I never said anything about "shutdown" because I don't give a fuck about it -- so that "its your
> rule"... I dont know why you think that it's my rule /wtf

2026-09-24 09:15, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent had called a
design about shutdown "your rule".

### Names

> I want vocabulary entries to require an actual signature from my pubkey.
>
> make a simple webapp that loads vocabulary and uses nip07 to sign with my pubkey
> fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52, the events should be kind 9999
> with markdown content for the description of the thing and [ "name", \<name> ] for the name of the
> thing.
>
> That way your fucking agents can't fucking fake my approval

2026-08-23 19:37, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. In the predecessor Fava, where
names were recorded in a vocabulary file.

> … I never approved those names, so if they are in the registry as approved already then that’s not
> good.

2026-08-23 19:45, Claude Code session `d92aad15-509b-4f50-96d0-e6de357d7928`.

> actually it is approve all names, because agents make up complete bullshit and yagni shit and
> names is the best ROI in identifying when something smells bad -- I don't need to read an entire
> spec to realize when a name feels weird, broken, inventing fake concepts, duplicating shit or
> adding unnecessary complexoty

2026-08-25 16:33, Codex session `01a039bd-5819-76c3-80dc-0f577b0d9df0`. The agent had proposed
signing only concepts, not every name.

> signing ready package? what signing ready package? motherfucker stop bothering me with the symbol
> signing -- merge without the approval motherfucker!

2026-08-26 12:36, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. This changes the signing gate:
signatures no longer hold up a merge. Repeated 2026-09-02: "I don't care, no need for the symbols to
be signed yet, merge to main and clean upo".

> … No need to wait on symbol gate to merge. I’ll do that when I get to it. I’m explicitly saying you
> must merge them to main when done. …

2026-08-31 21:36, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`. Symbol Gate is the
external tool that took over name signing.

> install ../symbol-gate in this codebase -- no limits in terms of CI and stuff like that, I just
> want to have a list of public symbols and be able to sign acceptance of them.

2026-09-06 13:20, Codex session `01a076df-cd6d-7d31-af5c-bc8691f71a45`. A goal objective in fava2.
Signing names stays wanted; nothing in the build waits on it. Names themselves stay the key
deliverable ([Product](product.md)).

### Documentation and the record of the user's words

> do you have the capability of finding the exact quotes of the things I said throughout
> everything? I would like the gh issues to be stated in as close as my wording as possible instead
> of a reinterpretation. Typos and all.

2026-07-13 09:52, Codex session `019f57ed-0fbd-77b3-8c04-990a3e920b10`. About issues that were to
record what the user had taught agents in the predecessor.

> … the whole point of this exercise is to not miss ANYTHING I already taught

2026-07-13 10:56, Codex session `019f57ed-0fbd-77b3-8c04-990a3e920b10`.

> no exceptions -- I don't want to keep ANY DOC or script that points to the old NMP architecture

2026-07-25 13:45, Claude Code session `6040b4c5-2926-411d-8170-2696752fcb38`. About skills and
scripts describing the predecessor's old architecture.

> this is good, let's send a subagent to experiment with the write intent, while that subagent
> works and measures performance, write a new docs/internals/  document explaining in great level
> of detail the goal of this work, at a behavioral level, in GREAT level of detail, but in english,
> the why, the problem set, absolutely everything, for a general, technical audience that
> understands nostr DEEPLY but that doesn't know NMP's internal (so don't use internal NMP jargon)
> -- afterwards add a section detailing the high level architectural choices of how this all works.
> Iterate and review the specification you write to ensure it has captured absolutely every subtle
> behavioral/functional detail we've discussed. 90% of the value of that document will be the first
> half that describes the problem set, design and solution, the part that describes the high level
> architectural implementation is much more volatile and subject to rot and only useful within the
> context of NMP, so play close attention to the first part.

2026-08-13 07:43, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`. A goal objective for a
behavior document.

> too much text, for example "Requested behavior is active by default — no hidden runtime feature
> flags" file has a ton of really long parapgraphs for what could be summarized MUCH more
> succicntly. This is to be read by agents, so token usage matters far more than beatiful english
> prose.

2026-08-13 10:26, Codex session `019ff728-c799-71e3-89b8-ef6f008c98a5`. About rules written for
agents.

> very important: the handoff must include, and focus on, the general mental model, corrections,
> guidelines, it shouldn't be a list of "do this and then this and then that" it's more, all the
> things that I've told you during this session at a high level to avoid fucking things up

2026-08-17 06:36, Claude Code session `8a631b12-58c1-4579-a9c0-6852699940a3`. For a handoff document
before a session ended.

> … look, motherfucker you BETTER  be fucking writing all the sht I'm telling you in this session
> somewhere durable, because I am so sick of explaining the same shit over and over and over agaiN!
> send a fucking opus bunch of fucking subagents to ensure that all the fucking shit i already told
> you is DURABLY COMMITTEED TO THE FUCKING REPO! …

2026-08-17 21:27, Claude Code session `1a41c8d1-2303-4932-9eb3-76e98c9f111d`.

> treat the document as the spec of how these things need to work -- the tone and focus should be
> on what an agent would receive to build it -- this reads like a changelog "x thing lnaded in
> $date", "I fixed these three projects", "Blocked dissolved -- resolved" -- all that kind of stuff
> belongs in the notes section -- not in the main deliverable.
>
> …
>
> Anything that is "this is an unsettled question" or anything like that should be comments you add
> to the document so I see them. …

2026-08-18 11:57, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> … write it as a SPEC, not as a bunch of "this happened, and this other thing happened" -- a spec
> that describes what it is the target design, what gets deleted, etc, etc. A technical spec, with
> technical rigor, no hidding behind jargon and really long senteces. Each word MUST carry its own
> word. No narration. Straight to the point and dry.

2026-08-18 21:27, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> prose that records something that was measured in who-knows-what conditions and under
> who-knows-what bullshit premise is probably either completely useless or actively harmful...

2026-08-19 09:21, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> ok, I see what you did -- this is wrong -- the document itself must be the WIP SPEC. No
> commentary. no "meta" stuff about the process, the "phase 0" nothing like that -- anything you
> want to add on top can be annotations, comments, or notes, but the SPEC must be the best-known
> version of the current state of the final deliverable

2026-08-19 12:36, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. About a requirements document
kept in a pad.

> … the way you are collecting requirements is wrong you are retrieving implementation shape, but
> you're bringing in stuff like "query snapshot", and "rows", "watermark", …

2026-08-19 15:11, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> Just one piece of feedback: for sure, what we had before was better because before I immediately
> spotted a bunch of things that didn't make sense, and now with this layout that we have right
> now, I just don't see it. Like, I'm I'm I'm not nothing that is obviously wrong is jumping at me.
> So definitely, what we had before, when everything was just dumped on the readme, was better than
> what we have right now.

2026-08-24 10:15, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. About a crate README listing
every public item. Changed on 2026-08-30:

> Remove that; I don’t need it anymore. Nor the list of symbols it adds in the readme (remove it
> from all the readmes) and commit in main

2026-08-30 05:11, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`. About the tool that
generated those README lists. This changes the flat public-API list in READMEs: it was removed.

> super important: all the descriptions should be written in laconic mode
>
> …
>
> we want the descriptions to get to the point as fast as possible, without restating what is
> already explained in the immediate surrounding context (i.e. SimpleGroupAdmin's admins doesn't
> need to say "in the context of SimpleGroupAdmin the admins method provides a way to understand the
> blah blah"
>
> it should get to the point as soon as possible without losing nuance.

2026-08-24 10:59, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. About descriptions of public
symbols. The elided part is the pasted "Laconic mode" text.

> write it in laconic mode, and review agents.md itself ot ensure it's written properly rhoguhout
> in laconic mode …

2026-08-24 11:12, Pi session `01a03328-c6ea-7df1-8318-c9c91d0bc632`. The message continues with the
"Laconic mode" text.

> one important thing; we are using this crate's shape, api, scope, etc as a SAMPLE of the
> feedback; I don't want to ONLY fix this crate only to repeat the ideas in all other crates. For
> every piece of feedback I provide or shape we arrive at (i.e. not when something starts being
> poked at but rather, when we converge in a decision), I want you to:
> 1. take notes of the immediate literal feedback
> 2. send to a deep research agent to assess what is the more generalizable form of that
>   design/architectural direction/choice within the overall context of fava -- obviously we are
>   shaping architecture, so "prexisting" or "documented" things or previous decisions are not
>   immutable, quite the contrary, they are just one more piece of feedback to ponder.
> 3. one we have a deep research agent's idea we should add it to the pad's meta notes and send a
>   bunch of agent ("general") to identify what other parts of the system should be considered to
>   a) provide more nuance/examples of the design/architectural desicion being made and b) to
>   identify other sources of problems or parts of the system that also need applying similar
>   redesigns. ALL your delegations should follow delegate-minimal and always ensure that we
>   capture what comes back. We've already done quite a few points where we converged on certain
>   things. For example this proposal I'm working on with you right now, it's very much in the
>   right direction and I'm just poking at a few holes here and there, but this is very much the
>   right direction.

2026-08-24 13:12, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> [telegram] I have no idea how open spec works. but I have the intuition and I it’s 100% just an
> intuition, maybe I’m fully, fully wrong because I know like a single paragraph of what it is, but
> I’m wondering if it would make sense to install open spec in my computer and see if we can
> persist as a spec this error that the reviewer made of wrapping this error and violating this
> boundary
>
> openspec.dev
>
> I don’t want you to research this to do anything at all with this, literally just give us a
> prompt precisely what I just gave you to a deep researcher, subagent , a new subagent to
> investigate if this would make sense and if it would make sense to persist this and perhaps all
> the other stuff that we concluded with throughout the design sessions that we did today
>
> Again, I don’t want you to do any research whatsoever. Just copy this prompt to a deep researcher
> subagent. mention pad IDs that we worked on today so that it can make its own decision on what to
> do if something should be done

2026-08-24 19:03, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Via Telegram. The first mention
of OpenSpec; see 2026-09-04 below.

> isn't it your responsibility to capture stuff in the pads? you've mentioned multiple times how
> agents are not writing anything in the pads, why dont you write them if that's the case?
>
> if you need non-pi agents to write in the pads you should explicitly tell them (they need to use
> the `pad` cli)

2026-08-24 21:36, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

> remove " - Automatic signature staleness after drift." and "Exact one-term signing and package
> binding" -- those must be side-effects that are completley out of the agent's control.
>
> …
>
> these resources file is for "how do we build descriptions that are useful?" -- the
> non-deterministic part is explaining what the thing is, what code sample to show -- for that is
> for what we need rules, for the deterministic part the rules are encoded in the system itself.

2026-08-26 11:58, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Rules for agents cover
judgment; whatever can be enforced is enforced by the system.

> This is TESTING surface! Even if any of that garbage reasoning made sense, which they absolutely
> fucking don’t, ALL of these data will be testing including the fucking private keys!!!
>
> This must COMPLETELY BE REMOVED, and AGENTS.md MUST BE CAREFULLY INSTRUCTED TO NEVER ADD ANY
> BULLSHIT SECUIRTY GUARDRAILS AND FUCKING RETARDED SHIT LIKE THIS!!!

2026-08-29 06:05, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. Via Telegram, about secret
checks an agent had added to test apps; the full message is quoted in [E2E apps](e2e-apps.md).

> bootstrap it at a very high level part in
>
> …
>
> -- don't add too much, let's work iteratively on it

2026-09-03 07:32, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. The start of fava2's
first product specification, a single file. The document is elided here because it is retired.

> yes, send a workflow of opus agents, starting with an opus agent to decide what's the full list
> of logical concepts (i.e. signers, freshness, cache, indexing, auth, etc) that needs to be
> investigated. After one sonnet subagent per logical concept to retrieve all the pieces that are
> related or remotely adjacent (i.e. there SHOULD be overlap on what each sonnet subagent
> retrieves). Then opus subagents to review and create a complete picture; the more direct quotes
> they carry straight from things I said in the transcripts, the better. Typos included.

2026-09-03 08:09, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Mining the
predecessors' transcripts for that specification.

> "linking a capability crate" implies that "capability" crate is the right design. This is
> carrying WAY too much current-implementation-decisions.
>
> Review the rest for this kind of details-leakage.

2026-09-03 10:17, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. About that
specification. Then: "cool it with the flowery prose".

> let's keep a $pad for this stuff fava2/architecture with all the different documents as different
> paths in the pad

2026-09-03 20:42, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. fava2's architecture moved into
a pad with one path per document.

> use of openspec is approved and openspec is initialized

2026-09-04 21:52, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`. OpenSpec is adopted in fava2.

> properly document the architectural concept in a
>
> …
>
> document and commit directly to master

2026-09-09 12:45, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. A goal objective; the
directory it named is retired. The next objective asked for files documenting each ownership
violation.

> the pad shouldn't remain unchanged; you should update it with the things we've identified and
> converged on... the whole point is that you keep a list of things we know need to change and the
> rough design/architecture direction we are settlling on.... not updating the pad is fucking
> retarded

2026-09-09 21:12, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`.

> … these openspecs keep growing and growing in scope and no one wants to actually build fucking
> anything

2026-09-14 19:15, Codex session `01a0a13f-975b-75b0-a3da-b7832f5fe3be`. Then, in another session:

> and why on fucking earth is still not implemented? I want that fucking part that is PERFECTLY
> FUCKING KNOWN TO BE IMPLEMENTED RIGHT FUCKING AWA!!!! WE CAN KEEP ACCUMULATING "PROPOSED" FUCKING
> CHANGES! AT SOME POINT SOME REAL THING HAS TO BE FUCKING WRITTEN!

2026-09-14 19:17, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`.

> dude, who told you to change that openspec!!! motherfucker, the chjanges you do need to be in new
> independent fucking specs, jesus!

2026-09-17 14:43, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. An agent had edited an existing
change. Then:

> I'm not sure why you marked on the tracker most of the items as "done"; the done criteria and
> subitems for each one of the things should be:
>
> * reported on the pad clearly what the fucking thing is about
> * pablo decided what to do with the fucking thing
> * the openspec proposal has been written by a fucking subagents
> * the openspec shit has been validated as not expanding the scope beyond what pablo agreed with
> * implementation of the openspec proposal
> * ensuring by a new subagent that no fucking bullshit technical debt or "backwards compatibility"
>   or shit like that has been left behind
> * committing to master
> * cleanup (archival of the openspec shit, removal of any related git worktree / branch)

2026-09-17 15:10, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`. The done criteria for tracked
items.

> for each thing you are proposing, send an opus agent to create the openspec proposal; propsals
> should be as minimal as possible instead of ingesting increasing amounts of scope that makes them
> way harder to land -- use parallel subagent for each one of the things identified as
> still-needing-work delegate-minimal

2026-09-17 18:14, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

> review how specs are stored/produced in ~/Work/dig/docs/specs and modify fava2 to do exactly the
> same; including using digdig to produce the artifacts for research, refactor all specs -- each
> spec and their provenance should be rechecked for correctness by an individual subagent. Ensure
> you read the actual digdig conversations to ensure you don't lose any nuance/direcetions of how I
> said I want things to be produced/checked/generated/etc -- use subagents and ensure each spec is
> written by a dedicated agent -- include reading things from

2026-09-24 19:57, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. A goal objective (its
end is cut off in the transcript). This changes how fava2 records requirements and design: the
ledger and the per-area specs described in [Requirements](meta/requirements.md) and
[Documentation](meta/documentation.md). The user's words behind those two documents' rules were
typed in the DigDig repository and are quoted there. The 2026-10-14 selection below retires the
earlier separate workflow.

> about openspec: option A

2026-10-14, current Codex conversation; exact UTC time and session attribution unavailable. The
native + loose-ends workflow brief r29 presented options for recording material product changes.
Option A was direct review in the owning area spec before or with code, with the ledger retaining
the user's words. The user selected it.

> do send a subagent to work on the transport issue.
>
> for the othre three proposed ones give me a more in depth explanation, a few paragraphs and/or code samples would suffice, but a single one-liner is not enough to understand what youre proposing.

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
The user authorized delegated transport work and asked for explanations of the other three
proposals, rather than authorizing their implementation. [fava-relay and fava-relay-pools](relays.md) records the whole
message and its NOTICE requirement.

> I want fava2 to be possible to be used to also CREATE relays, similar to how khatru and other libraries -- perform some research and jot down notes into a $pad to we can $hash-out

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
Research and notes for discussion; [Product](product.md) records the product direction and the
subsequent public-facing requirements clarification.

> don't only research khatru, research other nostr libraries/frameworks that can be used to create relays

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
The requested research covers multiple relay-building libraries and frameworks.

> I wanted to create a readme on each one of the crates explaining In detail, but with no jargon,
> what it create owns in terms of state, what state internal state, it exposes and in what way And
> by expose, I mean that it exposes so that other crates can react to changes on the state that is
> managed by that individual crate. As well as the opposite What external state each observes from
> state that is managed by other crates. As well as public APIs and stuff like that. I want each
> one of these readmies to be creative by a sub agent and then I want each rhythm... All the rhythm
> is to be reviewed, to make sure that nothing nothing was hallucinated. The readme doesn't need to
> be about what currently is there, but rather what the goal of what We want to see in each one of
> these crates. If something has not been implemented yet, because it's pending or something like
> that, We can mention that on the read me but we want to make sure that the read me describes
> precisely what each re... Each crate will be once we're done. Just to make sure that we are on
> the same page, let's choose one of the and let's go over the creation of the README. So let's
> pick one of the crates create the rhythm.me, and let me know when it's done so I can provide
> feedback.

2026-10-15 13:23, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. Quoted verbatim, including the
message's own transcription errors ("rhythm" for "readme", "create" for "crate"). The crate chosen
for a first pilot, and the standard a crate README is held to, are an agent decision recorded below
in Assumptions and Design, not part of this quote.

> the wording is very annoying; it doesn't read like a normal README, it reads like literal replies
> to the things I said, to the point where it's organized in sections that not only are structured
> overfitting to the list of things I mentioned that the readme should include, it even basically
> copies the way I said it should include for the titles!
>
> also, there are notes that are like "A few things that could look like gaps are deliberate
> boundaries instead:
>   signature and id verification are the job of whoever hands..." ----- things like this are
> fucking stupid notes. Just add things that are not in scope, it doesn't need to repeat in super
> long sentences every single thing in this fucking narration form. That could just have been a
> bullet point item in the list of things the crate doesnt own like "* Event verification"
>
> The whole fucking readme reads more like a tolkien book than a fucking readme of a fucking crate!
>
> Even the API exposed is in narration form!!! Have you ever seen a fucking readme define its
> fucking public API as a fucking story?!

Current conversation; exact message time and session are not established. Rejects the first
`fava-events` README's prose entirely: it read as point-by-point replies to this same request,
reused this request's own wording for section headings, narrated non-scope items in full sentences
instead of listing them, and described the public API as prose instead of a reference.

> also, work in a similar manner to create documentation explaining the internals throughout
> different topical guides in docs/internals/<guide>.md that explaining from different level of
> high-level view and lower-level views how these stuff will work once everything lands; the idea
> for these guides is to cover different things on how things that are core to fava work
> cross-crate, i.e. when we want to explain how crates work together. To make sure we are on the
> same page, give me a list of proposed guides you would write to cover the stuff we are
> re-architecting in this session. Include the title and a very brief description. These guides
> should include everything useful to explain, without relaying on internal jargon, including code
> samples/examples/diagrams/flow-charts and any other useful artifact to illustrate how things
> work.

Current conversation; exact message time and session are not established.

> 1. no need for guides on stuff like json, sqlite and things like that that are exclusive
> concerns of a single crate; how cache works conceptually, how events that want to be published
> are stored, all that is fair game, but how any particular implementation like sqlite, json; not
> useful.
> 2. we must have a guide on "offline-first" and how that works; even if it's a more higher-level
> idea.
> 3. "Choosing relays" guide should be called "Routing"
>
> track this work and get the first one written+reviewed. It must be exhaustive, absolutely
> accurate (accurate = what will be, not necessarily what it is now), no hallucinations allowed.
> Work with agents to first write an outline where each section lists the core idea to cover in it
> and, when relevant, supporting artifacts/material that'd be used.

Current conversation; exact message time and session are not established. Answering the proposed
guide list above: a guide covers a cross-crate concept (how a cache behaves, how events meant for
publishing are stored), never one crate's own backend implementation (SQLite, JSON). An
"Offline-first" guide is added. "Choosing relays" is renamed "Routing". The first guide is tracked,
written first as a reviewed outline, then written in full and reviewed again before it lands.

> the fava-events readme still needs work; any and all public functions, methods, APIs, tokio
> channels, etc, should be explained, including code samples; right now it mentions a bunch of
> things but doesn't show how an external crate would use them and for what. Each crate's readme
> should give a very very very good level of understanding for an external crate to be able to
> understand what to do with that crate.
>
> correct fava-events and write/review the remaining crates' readmes

Current conversation; exact message time and session are not established. This is a coverage
demand, not an approval of the pilot's style (A9, A10 stand on their own, not because of this):
every public function, method, trait and type a consumer touches, including anything that might
look like a channel, gets its purpose, inputs, outputs, and a usable code example, not a signature
catalogue. Fixing `fava-events` against this is no longer a pilot needing separate sign-off before
the rest: the remaining crates' READMEs are authorized once it lands.

> so I did ask for an outline and what each section would cover and, if any, what
> artifacts/materail would be used to illustrate. But that's not what you gave me, is it?
>
> can you fucking just answer to what I say? why on earth are you starting a subagent to reply to
> that? you can't tell me hyourself directrly, without using any fucking tools a reply to my
> fucking question???
>
> and does this fucking guide even look like a technical document or is it also a tolkien-like
> bullshit like what you did with the fucking fava-events readme????
>
> and the guide fucking explicitly carries things that I corrected, instead of not having the
> wrong thing it explicitly says that the wrong thing is not done.... "• A separate  watch  call
> with its own code path." ---- isn't that just a fucking overfitted thing you are saying because,
> at one point, I said that if there were some fucking watch() function it shouldn't have its own
> code path... which is fucking obvious.... it pisses me off so much when you fucking act so
> retarded and add bullshit that I said it was wrong and you simply fucking add noise instead of
> removing wht was wrong!!!!
>
> and now you are just fucking parroting back to me what I say....
>
> are you going to do something or are you just amusing me?

Current conversation; exact message time and session are not established. Rejects the first
internals architecture guide (landed in commit `2101225`) for two separate failures: the outline
did not match what was asked (which sections, what each covers, what illustrates it) — what was
delivered instead read like a nearly-complete guide draft; and the guide itself kept a rejected
design ("a separate watch call with its own code path") stated as a non-feature instead of simply
not having it, with prose that was narrated and noisy rather than a normal technical document — the
same style failure as the first `fava-events` README (A10). Also objects to a direct question
being routed through a subagent instead of answered directly.

> I've only read the first paragraph of the first readme and I already seek responsibilities that
> are not owned by fava-events being mentioned in fava-events.
>
> "takes a record out of every view." => fava-events doesn't have views! or at least it shouldn't!
> it just says "this event is expired" or shit like that; the views are something that someone else
> compputes!
>
> "Relay and Publications feed it full records through the same injected callback" => fava-events
> shouldn't care if its fava-events or publications or whatever the fuck, *something* sends it
> something via the callback; that's it. You even said "neither is a privileged source, and
> neither becomes an  fava-events  dependency." except that you are even mentioning it on the
> fucking eadme?!??!?!?!??!
>
> I have literally not read beyond this single paragraph, but I would be shocked if this is not
> something that has been repeated all over the place....

2026-10-18 15:13 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`, message `94a170c4`.
Rejects the first paragraph of `fava-events` for attributing responsibilities it does not own and
naming the crates feeding it; expects the same faults elsewhere (A11).

> "There is no
>   optional or toggleable cache and no way to change it later:"
>
> FUCKING STOP SAYING WHAT THERE IS NOT AND WHAT IS FUCKING NOT! Why on fucking earth would you
> write that it's not optional and that there's no way to change it later???!?!?! ffs sake!!!!
> FUCK!!

2026-10-18 15:14 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. Rejects stating a
settled design as an absence instead of its positive contract (A11).

> "I'm removing that negative"... I seriously hope you fucking retard don't just remove THAT one
> negative instead of ensuring that you don't leave that kind of fucking bullshit behind in other
> places

2026-10-18 15:16 UTC, Pi session `01a11608-2203-76b7-adb6-4872f2b835b2`. Clarifies that the fault
named from one paragraph (above) is a demand to sweep the whole document, not a point patch on the
one sentence quoted (A11).

### Unsourced

These rules are written in the agent-maintained standing-rules pad as the user's, but no message
of the user's in the fava2, Fava or NMP sessions states them (searched for commit/push with
"without", "unless", "never"; for "another agent's worktree", "touch"; "stop and ask", "ask
rather than", "faithful"; and in fava2 for "idle"). They stand as agent practice until the user
confirms them.

- "Never commit or push without Pablo asking." The user's words contradict it: "I never said
  that!" (2026-08-25 10:58), "you can always push" (2026-08-25 19:38), and "if fucking shit is not
  committed/merged its on fucking you to do it!" (2026-09-09 14:59).
- "Never touch another agent's worktree." In the predecessors the user asked the opposite for
  unfinished work: "if something is unfinished, unmerged, review + take over" (2026-07-13), "a new
  PR was just added by another agent; merge it when the time is right" (2026-08-15), and "THIRD TIME
  I TELL you commit all of mosaico! Review all changes and create commits" (2026-08-30).
- "Report faithfully. Failures get shown with their output. A skipped step is named. Stop and ask
  rather than narrowing, deferring or silently deviating from a spec." The stop-and-ask part runs
  against the user's words: "don't let stupid bullshit burocracy like this one from stoping work"
  (2026-09-19) and "obviously continue, don't stop mid way" (2026-09-23), both above. A claimed
  deletion that was never merged (2026-08-13 19:29, above) is the nearest source for reporting
  faithfully.
- "Never idle waiting for a job. Check whether it is still running; report the moment it ends."
  The user asked to wait to be woken when an agent finishes, not poll (2026-09-19 10:26, above).
  The user also asked for periodic progress checks when completion notices did not arrive
  (2026-08-28, 2026-08-30 20:07, above), asked "is the subagent actually working or is it stuck?"
  (2026-09-15), and had idle agents closed (2026-08-25 19:52, above). Searched in the predecessors
  too: "idle" there means agents left unused.

### Actual crate names

> well fucking fix the naming FUCKING EVERYWHERE YOU FUCKING PIECE OF SHIT -- things should be referred to by their actual fucking name consistently!!!!

2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC message time
unavailable. Crates use their actual names in prose, headings, links, diagrams and agent work.
This applies throughout the repository and explanations, extending the earlier README-only
interpretation. Actual Rust identifiers and verbatim user quotations retain their spelling.

### Broad README explanations

> ok, update it; and do add the high level explanation of how the internal works to have a very broad understanding -- and update the skill to include this type of explanation

2026-10-20, Codex session `01a158ac-9f41-7da3-9148-3f5aa89e5406`; exact UTC message time
unavailable. The user authorized updating the fava-events README with a broad explanation of how it
works and updating the write-readme skill to include that kind of explanation. The explanation
connects the subject's inputs, processing, relevant state and outputs without requiring detailed
implementation knowledge.

## Assumptions

- A1. Predecessor messages about how agents work with the user hold for fava2 unless a later
  message changes them. Demands about predecessor code or other tools (Mosaico's own code, Pi agent
  profiles, the text-to-speech skill's internals, the vocabulary approval app's screens, runbooks,
  harness permissions) are not fava2 demands and are not quoted.
- A2. One-off requests ("merge it", "status?", "commit", run this) carry no lasting demand. They
  are accounted for in the corpus record, not listed.
- A3. Deciding and asking are reconciled this way: agents decide implementation, logistics, order
  of work, tooling, deletions the user already asked for, and merges; they bring to the user only
  subjective product or architecture choices that earlier decisions do not answer, the cost of a
  feature the user floated, and any new architectural boundary such as a new crate. Such a question
  goes on the pad as a decision request: it explains the problem and needed terms in plain language,
  gives concrete examples and a code sample where that clarifies the choice, lays out the
  alternatives and their trade-offs, and states the agent's recommendation. The user's words pull
  both ways ("stop asking mechanical stupid questions that YOU should decide"; "a new architectural
  boundary should require EXPLICIT checking with me"); this line is the agent's reading of them.
- A4. Agents commit and merge finished work to `master` themselves. The repository has no git
  remote configured, so nothing is pushed; the user allowed pushing (2026-08-25), and on 2026-09-05,
  asked how fava2 should be pinned as a dependency, chose "Keep the local path for now" over pushing
  fava2 to a git remote.
- A5. A red build is tolerated while work is in progress: on master for a while (2026-08-13), for
  work in progress (2026-08-24), and on a change branch whose callers are about to be deleted
  (2026-09-14, in fava2). That it does not extend to leaving gates red once work has landed is the
  agent's reading; the user has not said so.
- A6. Material product changes are reviewed directly in the owning area spec before or with code.
  The ledger retains the user's words. There is no separate proposal, delta, sync or archive
  workflow; the 2026-10-14 Option A selection in Requested settled this.
- A7. The Symbol Gate policy is kept although no build step runs it: the user wanted the list of
  public symbols and signing "no limits in terms of CI" (2026-09-06).
- A8. The loops' periods (hourly anti-stall, two-hourly client-capability and DX notes, three-hourly
  loose-ends refresh) come from the user's 2026-09-12 messages; loops end with the session that
  created them and are recreated when a session resumes the work.
- A9. The 2026-10-15 crate-README request is piloted on one crate, `fava-events`, chosen by the
  agent because it is a central owner whose changing state several other crates consume, before any
  other crate gets a README under this standard. No bulk rollout runs ahead of the user's feedback
  on the pilot.
- A10. The pilot's first draft read as a direct, section-by-section reply to the crate-README
  request rather than an ordinary crate README, and the user rejected that. A crate README's
  headings and structure are the agent's own, not a restatement of the request's wording or order,
  and its public API is a structured reference (types and signatures), not prose. Its guidance that
  what the crate does not do is a short bullet list is replaced by A11: a crate README does not
  list another crate's responsibilities at all, as a bullet or otherwise.
- A11. After the four-crate rollout (`fava-events`, `fava-observations`, `fava-publications`,
  `fava-subscriptions`) landed, the user rejected it on reading only the first paragraph of one
  README, and then clarified the same fault was expected throughout the whole document, not just
  the paragraph read: attributing another crate's owned state or behavior to the crate being
  documented, and naming the actual producers/consumers that wire a crate up, instead of describing
  each crate's own contract in crate-agnostic terms. Stating a settled design as what it lacks or
  cannot become, instead of what it does, is the same fault in another shape. A README names
  another crate only for a real public dependency type.

## Design

Agents working on fava2:

- ask the user only what A3 leaves to the user, in A3's decision-request form; decide everything
  else, including deleting what the user asked to
  delete and removing dead code;
- report in the user's laconic mode: result first, plain words, no internal names or change slugs
  without saying what they are, no apologies, no narration of their own process, code samples and
  examples where they explain faster; they announce by voice when work is done and ready to read.
  A status report is updated whenever something relevant happens and keeps a map of the crates
  touched since the user last reset it;
- check before claiming: read the code, not a possibly stale issue or document, and check that the
  thing already decided or built is not being proposed again;
- delegate: the session the user talks to orchestrates, tracks and merges; subagents research,
  write code and review. Briefs state the outcome, the question and the goal, not the method
  (delegate-minimal), carry the user's instructions for the delegate as the user said them, and are
  not written with the prompt-optimizer skill. Sonnet does mechanical work and coding, Opus does
  design and review. Agents wait to be woken when a subagent finishes, check progress when
  completion notices do not arrive, and close idle agents. Messages in a shared channel are terse and
  tag someone only when needed;
- have every design decision reviewed by an Opus subagent primed with the user's standing rules,
  looking for YAGNI, simpler shapes and misplaced responsibilities, before the user sees it;
- land work: each change in its own git worktree, merged to `master` as soon as it is coherent,
  with the worktree and branch removed afterwards (A4). The main checkout stays on `master`. A
  change does not grow once started; changes are scoped broadly enough not to multiply, deletions
  especially. Nothing is kept "just in case";
- treat the user's examples and sketches as directions, record only the user's own words as the
  user's, and never present an agent's rule as the user's.

Standing work runs in loops a session creates (A8): an hourly check that nothing has stalled;
two-hourly notes on what client libraries (Applesauce, NDK, Welshman, Quartz) give developers and on the developer experience of the e2e
apps; a three-hourly refresh of the `fava2/loose-ends` pad, which lists only what is still open
and deletes an item when it lands. The pad is shared with the user over ngrok, without
authentication.

The record of what the user asked for is the ledger `docs/EXPLICIT_REQUIREMENTS.md`; the design is
in `docs/specs/`. Both are kept as [Requirements](meta/requirements.md) and
[Documentation](meta/documentation.md) describe. Specs state the target design, not a changelog;
open questions are marked in them. Material product changes are reviewed in their owning area spec
before or with code (A6). This file holds the demands no area spec covers.

A crate's `README.md` is written in plain language, with no jargon, for the agreed target design of
that crate, not only its current source: what state the crate owns, what changing state it exposes
so other named crates can react, what external state it observes from other named crates, its
public API, and, named plainly, what of this is not built yet (A9). It reads as an ordinary crate
README: its own headings, not the request's wording or order; a structured API reference (types and
signatures), not prose; what the crate does not do as a short bullet list, not narrated exceptions
(A10). Every public function, method, trait and type an external crate touches gets a usable code
example showing what it is for, not just a signature; a reference without an example of use does
not satisfy this. It is written by a Sonnet subagent and checked by a separate Opus review for
target-design authority, completeness, plain language, and no invented behavior or API, before the
user sees it; it reads as state ownership and exposure, not a changelog.

Names are reviewed and signed by the user through Symbol Gate ([Product](product.md)). The policy
on `master` (`.symbol-gate/policy.toml`) covers the 18 product library roots under `crates/`
(verified against its `roots` list); README scope also includes three supporting libraries under
`examples/crates/`, a separate, independent count;
no build or test step runs it, and merges do not
wait on it (A7).
