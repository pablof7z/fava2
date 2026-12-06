# fava

The `fava` crate: how an app builds fava2 and the one entry point it then calls. What the shared
defaults and `FavaHandle` carry is in [fava-scope](scope.md); each owner behind the entry point has its
own spec: [fava-signer](signer.md), [fava-events](events.md), [fava-publications](publications.md),
[fava-subscriptions](subscriptions.md), [fava-routing](routing.md), [fava-relay and fava-relay-pools](relays.md) and
[Authentication](authentication.md). Rules that span every crate are in [Product](product.md).

## Requested

The first quotes were said of the engine of nmp and of the first fava, the codebases fava2
replaced; the `fava` crate is their successor as the app's entry point.

> … So, what is this "NMPEngine.groupMessageIntent" ? because that sounds a lot like nip29 wording/concerns are leaking out of the nip29 crate; which would be a travesty

2026-07-26 01:20, Codex session `019f9bfc-235d-7272-93d9-4fc4b020a4fe`. Protocol concerns stay in
their protocol crate and out of the entry point.

> … 4. I wish we wouldn't leak terms line nip65 into app-facing code, can't we call it like NMPConfig(routing = outbox(indexerRelays)) or something like that? …

2026-08-12 11:08, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, one of several questions on
an agent's app-integration guides. fava-routing is configured when the engine is built, in words an app
understands.

> oh, no, you'r saying that nmp would need to depend on ALL crates that provide this replaceable event functionality??? nah, that's not gonna fly -- obviosuly! that's the opposite of the design we want!

2026-08-13 06:24, Codex session `019ff043-f015-7fc3-a279-7a78f67a3c6e`, answering an agent that
offered a design in which the engine calls each capability crate's handler. The entry point does
not depend on the crates built on it.

> … 4. that's your job to propose to me; all I can tell you is that I hate the idea of the engine growing and growing in responsibilities and that every single time we moved responsibilities into separate modules or crates, bugs have become immediately obvious -- send an opus subagent to decide …

2026-08-17 16:38, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, item 4 of the user's answers
to an agent's list of open publishing decisions, which the user had asked for at 16:32. The agent's list
is not in the archive; the user's 15:37 and 17:12 messages in the session are about which crate
publishing lives in.

> let me be clear; I will push very hard against a "just fucking keep it in nmp-engine" -- if that's the call there better be a good defense on how it will have a very bounded way of not getting state and responsiobilities intermigneld all over

2026-08-17 17:12, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> … another heuristic to look out for is structs doing a bunch of things, I know I had talked about the engine struct or something and the idea of breaking apart that shit into more clearly defined crates to prevent god-objects/structs/crates …

2026-08-19 08:55, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`.

> … the design should seriously fight against accepting huge crates or modules that expand multiple responsibilities and instead, when necessary, favor thin composition of carefully design external interfaces with clear repsonsibilities boundaries and state ownership. …

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`. *Adjacent* (product): the
rule is quoted in full there; here it is why `fava` is thin composition.

> to be clear, even without fava-standard or anything like that, fava-simple-groups should be the only one in control of saying "10009 edits? I got them" …

2026-08-29 18:42, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`. An agent had described a
composition crate that knows and installs the shipped protocol crates.

> … well this is obviously stupid and makes fava aware of fucking simple groups... fava shouldn't know simple groups crate exists or shit like that

2026-08-29 19:06, Codex session `01a04e9c-f69c-7da0-b62c-259ffffc2e6c`, answering an agent's sketch
in which the `fava` crate lists the materializers of three protocol crates. The mechanism
(materializers) does not exist in fava2; the rule that `fava` does not know its protocol crates
does.

> … the execution of a policy at the query level is kinda weird; that means we'd have a separate policy for the publishing path -- I think the policy should be something at the fava engine level and the app decides when to say yes

2026-08-30 16:02, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. *Adjacent*
(authentication): the AUTH policy belongs to the whole engine, so it is given where the engine is
built.

> … * Fava::at(path) -- doesn't that imply a single type of cache/eventstorage/etc? …

2026-09-03 08:50, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, reviewing a
specification draft. Construction does not assume one kind of storage.

> … the rust code should be more rust pseudocode -- it's borrowing from current fava words and decisions way too closely
>
> 1. more like
>
> let fava = Fava::new()
>    .cache(FavaSomeCacheAdapter())
>    .someOtherStorageConcern(FavaSomeOtherStorageAdapter()) …

2026-09-03 09:13, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`. Pseudocode by the user's own
words: the storage is chosen by the app at construction, the syntax is an example (A1, A2).

> `fava` as a crate is an absolute terrible place to put all ownership; it will grow into owning everything, peaking into everything -- its going to grow into being a massive god thing that manages everything instead of the design being a spontaneous build up of locally consistent states and responsibilities.

2026-09-03 20:32, Pi session `01a066cf-9f98-747f-ae32-3cbf0abe7980`, answering an agent's
architecture outline with an ownership table. This is the first fava2 statement on the crate.

> the main thing I want to ensure with the overall architecture is that no single part of Fava can grow out of scope and derail things; all prior attempts at building this have resulted in massive complexity coupling everything together, and making state completely impossible to decouple, with leaks everywhere; that is the MAIN thing I want this architecture to protect
> …
> advice on this, again, just an example, this methodology needs to apply to the whole system

2026-09-04 11:32, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`, a goal objective (resent
at 11:38 in the same session). *Adjacent* (product): quoted in full there.

> … optimize for a great DX/DSL with minimal boilerplate (but without recurring to packages that just pack the boilerplate, for example in fava v1 the agents just build a fava-*-standards packages that just packages the boilerplate so that it wouldn't show up, but just because we put all the boilerplate in a single place that forces the dev's hand completely, that just moves the boilerplate from A to B. We still want developers in control.
> …
> When any app initializes it creates the Fava engine that will provide all the services the app needs for nostr:
>
> ```rustc
> let fava = Fava::new(......)
>  .routers([
>    Router::AppRelay.new({ relays: [ 'wss://relay1.com' ] })
>  ])
>  .storage({
>     event_cache: Storage::EventCache::Sqlite.new('./db.sqlite'),
>  })
>  .auth_policies([
>    AuthPolicy::AcceptUsersRelay.new(),
>    AuthPolicy::RejectUsersBlockedRelays.new(),
>    MyTUIApp::AuthPolicy.new()
>  ])
> ``` …

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, asking for an API
exploration document; the sketch is what the user imagined the document's first section to look like.
Routers, storage and AUTH policies are all given when the app builds `Fava` (A1–A4).

> 1. I don't like "publications store", it's not so precise; it's more like "unpublished queue store"
>
> 2. I think I prefer .routers([ router1, router2... ]).stores({ event_cache: ...., unpublished_queue: .... })
>
> 3. I don't know if it's idiomatic to organize crates this way, but wouldn't it be nicer to have crates/routers/outbox/ which defines Fava::Routers::Outbox.new(), for example? or crates/stores/event-cache-sqlite which defines Fava::Store::EventCacheSqlite.new()
>
> 4. authentication policy as a constructable thing would be useful so that fava can ship some normal policies like "auto accept user's relays, etc. etc") and they are executed one by one, if a decision is returned by a policy that's the result, if no decision is made it continues to the next one, if none match it could have an explicit Fava::RelayAuthPolicy::Fallback({ always: 'reject' })
> …
> IMPORTANT: these are just wild ideas, and perhaps completely NON rust idiomatic, so don't try to humor me at the expense of creating something that feels unnatural, or that will have bad architectural consequences down the line in anyway or bad performance implications or anythig like that. …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`, notes on the first version of
that document. Item 4 is *adjacent* (authentication), where the requested policy chain is recorded
as not built; `Fava` takes one policy (A4).

> 1. `outbox` doesn't work because it conflicts with the outbox router. Outbox is a well-known term in nostr. How about "PublishQueue"?
>
> 2/3. Perfect. We're in convergenace on that point. Mark this part as settled in a file of … so we track the things we've agreed on. …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. On the user's items 2 and 3 the agent
had said "yes to `.routers(...)` and `.stores(...)`. nested directories are fine", with Rust
modules instead of `Fava::Routers::…` and factory functions so different routers fit in one list;
it also proposed "outbox" as the store's name. The user settled items 2 and 3 (A2, A13) and rejected
that name. The name of the publication store is [fava-publications](publications.md)' concern.

> tell me more about all this, including all the outcome states "fava-relays" can report", what "the fava wiring translates that into Stopped"... whast does that mean? fava? which crate is that? fava itself? what other "translations" does it do? why is that crarte in the way at all? …

2026-09-10 07:57, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`. An agent had said the
`fava` crate turned a relay's result into a publication's delivery state.

> ALL of this could be MASSIVELY simplified; this is ALL still MASSIVELY glued together.
>
> * why is `fava` orchestrating work at all? why does fava need to pass around delivery messages, translate things at all???
>
> why can't fava.publish() simply call onto fava-publications crate
> …
> This is just a gross/coarse example, not to be taken literally.
> …
> A crate says "I need this" (e.g. a route to publish, a route to REQ) and things react and propagate!!!! …

2026-09-10 08:21, Codex session `01a084f9-a50f-7081-bf8f-e82609065468`, after the agent's answer
listed every adapter the `fava` crate held. `fava` passes a call to its owner and translates
nothing between owners (A4, A10).

> I wanted that installing routers should be done at fava construction, no "install_routers" thing just like Fava::new().routers([ router1, outbox, whatever ])
>
>
> is there a reason why it's proposing that approach where it creates some "subscriptions" thing and pases it to routers?

2026-09-10 10:49, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`.

> can't the routers just call fava.subscribe.... as normal? like I don't get why they can't access everything an app would be able to access

2026-09-10 11:22, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`, answering an agent that said
`fava` should construct the routers and supply their dependencies.

> … I want to understand the first cost more, because I absolutely dont want that bullshit lookup thing. but why is it needed? I still dont understand, why can't any router just do fava.subscribe() or call whatever fucking bullshit it wants

2026-09-10 11:57, Pi session `01a08ae6-9a2e-7672-bf25-4124eca0da8c`, on an agent's table whose
first row gave routers a one-method `Lookups` trait because routers are listed before `Fava`
exists.

> … I haven't read the items in the table, but the first one already has my hair on fire... "worth it"? are you insane??!?!?! adding some bullshit Lookup method and trait and fucking shit???? NO! that's absolutely insane! we CANNOT do that -- there must be a cleaner solution, but adding that or any kind of artifact code to make a router (or ANY fava crate) need to do ANYTHING special to call onto ANY part of fava is an absolute disaster and we need a better approach.

2026-09-10 11:59, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, on the same table.
*Adjacent* (routing, subscriptions).

> "Why fava.relay_document(relay) instead of relay.nip11(): fava-relays has no relay handle. Relays offers operations that take a URL argument: read(relay, filters), send(relay, event), document(relay) (crates/fava-relays/src/autonomous.rs:699, :746, :802). I searched fava-relays for a public Relay type and found none, and Fava just passes those calls through. nip29.md:25 even refers to "the Relay handle", which doesn't exist publicly."
>
>
> well that's fucking retarded! so we don't even have a relay thing? a relay struct or some shit like that? and you want to put it in the fava crate??!?!?!??!? WHY!??!?!?! YOU FUCKING LAZY PIECE OF FUCKING SHIT!

2026-09-10 20:08, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`. The first paragraph
is the agent's text, which the user pasted. A relay's operations belong on a relay, not on `Fava`.

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it …

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, rejecting an agent's
proposal to drop `count()` because no app used it. *Adjacent* (product, subscriptions, e2e-apps):
`Fava::count` was one of the entry point's public methods (A8); removed 2026-10-22.

Superseded on 2026-10-22, when the user said “complete delete the event counting `count` code from everywhere, like fava, fava-events, etc etc shouldn't support .count({ some filter ... }) -- I don't want to have support for that yet, so delete from docs, specs, readme, structs, code, etc etc etc”. `count` is no longer required.

> why would fava-router-* talk to fava-events instead of using fava.subscribe(.... like any other caller???

2026-09-14 16:26, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> like, fucking outbox and routers DO NOT FUCKING TALK TO THE FAVA-EVENTS DIRECTLY, THEY FUCKING USE FAVA.SUBSCRIBE .... CANT YOU USE AT LEAST FUCKING DO THAT??!??!!

2026-09-14 18:37, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

> why can't the routers get fava? just change how its fucking built if its necessary....

2026-09-14 18:50, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`, after an agent
reported router crates still calling `fava.events()`. How `Fava` is built bends so routers get
`Fava` (A3).

- An agent proposed a cloneable scoped handle next to `Fava`, called `View`, and said the name was
  open ("`View` is not essential—it could be `ScopedFava`, `Handle`, or another clearer name"). The
  user asked "and why "View"? it's such a generic name"; the agent recommended `FavaHandle`, and
  the user answered "FavaHnalde" (2026-09-14 20:06 and 20:10, Codex session
  `01a09f37-cf44-76f1-8504-9f8ecbf5a87b`). The user chose the name. The agent's proposal also made
  `Fava` the only owner of shutdown; the user had not answered that part when it was proposed, and
  closed it on 2026-09-24 by saying the user never asked for anything about shutdown (below).

> … 2.
>
> fava.watch being a different code path, and specifically having good justification for being a different code path is a bug; what fava.watch provides should be directly equivalent to fava.subscribe() when the scope says to not create any relay demands. The fact that it's different hides an underlying problem in subscribe()
>
> I', not opposed to having fava.watch() but it should literally just be syntactic sugar that just sets the scope to not demand anything from relays. …

2026-09-15 07:36, Pi session `01a09ed6-b4fd-75ed-9258-8a0c6138cfdd`. *Adjacent* (scope,
subscriptions): `Fava::watch` is one of the entry point's methods.

> no, nothing special should be in FavaHandle methods! it should all just fucking call fava.subscribe() -- ideally FavaHandle::subscribe doesn't even exist and fava.scoped({ use_relays: false }) produces some thingy that carries that whatever is called next (ie.. fava.scoped.....{subscribe,publish,sign,...} executes with whatever options were choosen in the scoped() call.
>
> but if that's not possible because rust doesn't support something like that then favaHandle::subscribe() would need to just be a wrapper that ALL it does is call fava.subscribe(...., self) so that fava.subscribe receives the fava handle choices.
>
> but there CANNOT be ANY logic in FavaHandle::{subscribe,publish} that is NOT in fava.subscribe. i.e. fava.subscribe or .sign or .publish, etc is what carries the logic …

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`. The operation's logic lives in
one place; a scoped call and an unscoped call take the same path. Changed by the next entry as to
which of the two carries it.

> ok, for now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc.... we might add the syntax sugar later
>
> Like the way I imagine this is that if I do fava.publish() (i.e. no .scoped()) then publish literally takes a FavaHandle with the default values, but .pbulish, sign, query, subscribe, etc, etc don't need to think about whether .scoped() or non-scoped() was used -- it's the same thing.

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. This changes the 2026-09-15
11:43 statement: `fava.publish()` is the handle's publish with default values, so the handle
carries the logic and `Fava`'s method uses it (A8). The one-path rule holds. The agent then
proposed that `Fava` hold a default-valued handle privately with no `default_handle()` API; the
user asked "what's default_handle() here? is it necessary?" (08:02) and went on to what the
default scope carries ([fava-scope](scope.md)).

Superseded for identity on 2026-11-02: "I am pushing back on the "only scoped()" for identity and
all that, so don't keep resurfacing it..." ([fava-scope](scope.md#who-acts-and-how-relays-are-used)).
Identity has its own door; the ruling still holds for relays.

> instead of calling fava.publish() or fava.query(), etc etc apps will always call
> fava.scoped(....).publish(). And we can have a fava.default() which returns the currently
> configured scope so apps can do fava.default().publish(...) -- this is just to simplify things
> for now; once things work ok we will add back some convenience methods.

2026-10-10, current conversation. This changes the earlier direct-default forwarding: operations
are scoped/default-handle-only, and `fava.default()` is the configured-default factory. Only
signatures beyond that direction and later conveniences remain open.

> can we have fava.subscribe() which equals fava.default().subscribe() and same for .publish() ?

2026-11-02, current conversation. This is the first of the "convenience methods" of the 2026-10-10
statement above, for `subscribe` and `publish` only. The handle carries the logic; `Fava`'s two
methods forward to `fava.default()` (A8).

> so fava-events grew an entire "Feed" concept and supporting machinery which only purpose is for
> the event cache store to read and see what it needs to store? that sounds pretty stupid

> ok, how do you propose this works then now? did ypu update the pad?

2026-10-10, current conversation; exact UTC time and session attribution unavailable.
Adjacent (fava-events, fava-event-store): the first question rejects treating a Feed built only for cache
writes as settled. The second asks for a replacement proposal and whether the Pad was updated;
neither approves a channel, API signature or replacement mechanism (A15).

> I don't know what's the right call this is an implementation detail and I dont know what any of this means -- what you do reocmmend?

2026-09-24 09:13, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. An agent had said
master did not follow "the design you settled on Sep 14": a non-`Clone` `Fava` owner that shuts
everything down when dropped plus a cloneable `View`. It offered building that split, keeping
master's cloneable `Fava` with explicit `shutdown`, or shutting down when the last clone drops.
It then recommended keeping master's shape and called the Sep 14 rule "your rule".

> I never said anything about "shutdown" because I don't give a fuck about it -- so that "its your rule"... I dont know why you think that it's my rule /wtf

2026-09-24 09:15, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The owner-and-view
split and drop-to-shutdown were an agent's design, not the user's: agents introduced it on 2026-09-13
around 22:02 in Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, with no message of the user's
asking for it.

- An agent found no words of the user's behind that rule, recommended keeping master's shape (`Fava`
  cloneable), dropping the shutdown follow-ups it had proposed, deleting the
  rule from the standing-rules pad and rewording an e2e plan to say `FavaHandle` instead of
  `View`; the user agreed ("ok", 2026-09-24 17:44, Claude Code session
  `79136afc-dd51-4119-a299-5ab0699429c6`).

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way, not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. An agent had dropped
the e2e REPL's `/account log-in` command, because it "would call the `Fava::log_in` passthrough, a
second door, or need a two-step command", and recommended keeping it dropped until the library
gets `FavaAccounts::log_in`. The other passthroughs went by the one-way rule. `FavaAccounts` has since
been removed (2026-10-28, below). *Adjacent* (e2e-apps, signer).

> let's start high level in terms of requirements of what fava should provide as public facing UX, the goal is not to create a completely separate product but rather for fava2 to align itself more with providing a robust set of primitives that are so composable that even a relay can be created without rearchitecting things explicitly to support that goal but rather to make fava less coupled with the intent of creating clients exclusively

2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`; exact message UTC time unavailable.
Adjacent (product, boundaries): discuss the public-facing requirements before selecting changes
to assembly. Resolved on 2026-12-03: `fava` remains the client-only facade (A14).

### Peeking at totals

> things I thing we should be able to peek
>
> * total events in event store
> * total connections and subscriptions
> * total known relays
>
> we don't need live values if it's hard or has perfromance implications

2026-11-02. Of an agent's proposal for the event store, in the same message: "fava-event-store
getting an "unflushed" assumes all event stores would have such a "flushing" concept; that's
specific to the sqlite one". On 2026-11-06 an agent asked "subscriptions: REQs on the wire,
app-opened, or both?" and "known relays: only relays fava created a connection for, or also those
in cached relay lists?". He answered:

> 1. both, depends on the context
> 2. 1

The second answer picks the first option. A50 shows how an app reads each total.

### Requested, not met by master

The user decided these; master does not do them.

- Crate directories grouped by purpose, like `crates/routers/outbox/` and
  `crates/stores/event-cache-sqlite` (2026-09-07 08:34, item 3), settled in the same "2/3.
  Perfect" (08:58) after the agent said "nested directories are fine". Firm; the user asked it as "I
  don't know if it's idiomatic". Master meets it for routers and event cache adapters (A13);
  the `stores/` grouping name was replaced by `event-store/`.

> this should be up to the adapter that's used to persist this kind of stuff. fava-publications shouldn't know/care about what's the algorithm/storage that keeps this information. We should, initially, have a simple fava-publications-store-json that saves a $app-provided-path/<publication-id>.json with the status -- when something is terminated we can either delete or do some type of period GC on those files or something -- KISS, we dont need something super complex, we just need to ensure that a storage concern/details doesn't muddy the waters of the fava-publications crate (or whatever that existing crate is called)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent (fava-publications): fava injects the domain store contract; the separate adapter owns
encoding, the app-provided path and file retention. `publication_store` names that boundary
without imposing an unfinished-queue retention policy.

> Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means "no routing". So on_relays means "do the thing on these relays + whatever the routers say" and exclusive_relays means "do the thing on these relays and don't even query the routers". Mixing both on_relays and exclusive_relays means, for reading "query in the exclusive_relays, but if something comes attributed to one of the relays in on_relays (whether from the cache or from some other subscription), accept it", for publishing on_relays is basically ignored if there's an exclusive_relays set

> Exclusive relays win; remove the rejection (Recommended)

2026-10-07, current Codex conversation; exact UTC time and session attribution unavailable.
Adjacent ([fava-scope](scope.md)): explicit relay work is additive unless an exclusive set is supplied;
exclusive work consults no routers. fava-scope owns selection and read admission projections.
The read mixing rule quoted above was dropped on 2026-10-28: an exclusive set clears on-relays and
is the whole read admission ([fava-scope](scope.md) A22).

### Event-flow decisions

> … Let's just keep it to sync version for now, if we want to explore mspc will do it later. …

2026-10-17 10:45 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Replaces
the assembly-owned forwarding queue with synchronous input, connected by fava.

> … fava -> assemble these crates …

2026-10-17 11:26 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The proposed
split makes fava assembly, fava-observations the view owner, fava-subscriptions the relay-demand owner
and fava-events the event-fact owner.

> Require backend + LRU (Recommended)

2026-10-17 12:48 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`, user answer
to the agent's explicit choice between a required cache with the configurable memory LRU adapter
and retaining optional storage.

> update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Authorizes documenting the target assembly; the worker mechanism is the agent
choice in [fava-events](events.md) A40, not a new fava-owned queue or public lifecycle API.

> stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

2026-10-20, current Codex conversation; exact UTC time and session identifier unavailable.
The assembly role called `fava-core` in this quote is implemented by fava. fava wires equivalent
source queries into fava-events without interpreting their records. The user authorized the
narrowed plan with “Implement the plan.”

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

### Incremental observation delivery

> "That copying follows from complete, immutable, flat snapshots after every change" => I never asked for this fucking requirement! Who the fuck said that I wanted that?? Why all this hard stuff? why don't we we just tell the consumer "yo, this new event arrived", "yo, this event id x is deleted, remove it", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things

2026-10-22, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. The user approved the resulting incremental delivery plan with “go ahead”; its
context is recorded in [fava-observations](observations.md#incremental-event-delivery).

### Live publication progress

The user approved a README/API proposal and implementation of live publication progress
through fava-publications, the scoped API and the existing demo, covering signing, relay
answers, completion and cancellation:

> go ahead

2026-10-24, current Codex conversation; exact UTC message time and session attribution
unavailable. Full approval context is in [fava-publications](publications.md#live-publication-progress).

### Whether a subscription caught up

> we are doing this exercise also to model what the fava crates dsl should look like; so whatever is unconfortable here is feedback to improve the fava crates

2026-10-28, via the coordinating session; exact session and UTC message time unavailable. Said
of reshaping the e2e REPL to expose fava's public methods one to one. Told that every app walked a
subscription's relay requests by hand to learn whether it had caught up, the user approved making
it a fava change (A23; [fava-subscriptions](subscriptions.md) A35).

> I'm more and more inclined to think that a single eose() is not justified, as it masks things that shouldn't be masked

2026-11-02, Claude Code session (exact id and UTC time unavailable). This changes the earlier
approval: `Subscription::eose()` is removed and the subscription's relays are heard through
callbacks (A23).

> .start() determines that whatever was provided via all the chained-methods should start taking effect; nothing happens until .start() is called!

2026-11-02, same session. `Scoped::subscribe` returns a builder (A23).

> don't call it on_frame -- call it on_event_seen() which provides the event id and the relay it was seen on

2026-11-02, same session. A23.

> fava-feed should proviade a "don't group me with other subsciptions" and that's it, something like subscribe(....).groupable(false) -- so fava-feed is never "late-joining"

2026-11-02, same session. A23.

> no more questions; any gaps solve them and implement, cleanly and completely and comprehensively ... don't let bikeshedding creep in, use common sense

2026-11-02, same session.

### Signers belong to scopes

> I would say most of those responsibilities are YAGNI; I'm not sure if there's a point of having a "fava-accounts" concept at all

> fava can be told "use this signer by default"

> scopes are told "use this signer", so there's no "lookup" and "waits if that signer is missing or unavailable" only makes sense for when a signer is a remote signer that can't sign, but the remote signer CAN receive a .sign() order, but it can't fulfill it until the remote signer comes online, but that's something the remote signer should own anyway

2026-10-28, current conversation; exact session and UTC time unavailable. The full set of words is in
[fava-signer](signer.md#signers-belong-to-scopes). They remove `Fava::accounts()`: the default
scope's signer is the default signer (A6), and restored publications get their signers from
`Fava::new` (A7).

### Ending a held subscription

> I think subscriptions need a close() to be explicit, so that a demand on a subscription can close at any point, even if the thing is still refed in memory

2026-10-28 12:58, Claude Code session `4ed5a496-1d85-48f1-9b3e-c63d68aac70a`. An agent then
asked what close ends: (a) only the relay REQs, the subscription still reporting matching events
that reach the event cache by other means, or (b) everything: REQs released, events stopped, no
requests left, EOSE reading closed.

> I think we should have a close() for option a and a stop() for option b

2026-10-28 13:00, same session. Answered by A24.

### Accepting a recent relay check

> … fava.subscribe({ kinds:[0], authors:[alice,bob,carol] }, { accepted_staleness: 3600 })
> …
> I dont think this should go on a scope tbh

2026-10-28 13:38, Claude Code session `e04fdd86-f6a6-4458-91a2-52ebb55e603a`. *Adjacent*
([fava-subscriptions](subscriptions.md#reusing-recent-relay-checks), where the whole exchange is
quoted). Answered by A25.

### Closing at a relay's EOSE

> we need to be able to set fava.subscrbe(...).close_on_eose() which should close the subscription when a relay responds with EOSE (instad of keeping the subscription open). Ideally at the relay level so if the subscription is sent to 3 different relays, if relay1 EOSEs immediately and relay 3 takes more time, relay1 closes it without relay3 making relay1 wait.
>
> nested subscriptions could also hva their own .close_on_eose() if the app chooses that right?

2026-11-07; session id and exact message time unavailable. The first message is quoted whole in
[fava-subscriptions](subscriptions.md#closing-at-a-relays-eose), where the agent's explanation
and the user's "ok, fine" are too. Answered by A54.

### Who acts, and how relays are used

> I have the feeling we've mixed on scope two separate things "who are we acting as (alice or bob)" and "how to interact with relays/cache" -- is that right?

2026-11-02, Claude Code session; exact id and UTC time unavailable, followed by "give me a proposed
DSL". *Adjacent* ([fava-scope](scope.md), where both are quoted). Proposed answer: fava-scope A28,
which changes how `Fava` keeps its defaults and how a handle resolves its account.

### A live current account

> follows = follows(&scope, scope.current_account) // scope.current_account is a live query such that if I change the currently logged-in account it would use that account

2026-11-02, Claude Code session; exact id and UTC time unavailable, after "that's a lot of
boilerplate... I wish it were something more like". The full message is quoted in
[Protocols](protocols.md#composing-protocol-values). Proposed answer: A28.

### A filter the app changes later

> let feed = Feed:new([fava.subscribe(filter)])
>
> and later do
>
> filter.kinds([1, 30023])

2026-11-02, Claude Code session; exact id and UTC time unavailable; the whole question is quoted in
[fava-observations](observations.md#a-filter-the-app-changes-later). *Adjacent*: `subscribe`,
`with_filters` and `query` take a `Filter` handle or `&filter` ([fava-observations](observations.md)
A17, A18; A30).

### A kind is a plain number

> a filter's kinds().... can't it just be a number or array of numbers? insstead of having to do kinds(Kind::from(<actual-number>)) -- is there any benefit from having that `Kind` type at all?
>
> no, I don't like it; is_*() functions should just be helpers or something; I dont want to fucking have to wrap simple numbers for no reason. and TEXT_NOTE and shit like that could just be constants like const KIND_TEXT_NOTE = 1....

2026-11-04, Claude Code session; exact id and UTC time unavailable; recorded in
[fava-primitives](primitives.md#requested) and decided in its A21. This changes the earlier
`filter.kinds([1, 30023])` text above and every `kinds(Kind::..)` sample in this file: the filter's
`kinds` takes plain `u16` numbers, with no `Kind` wrapper.

### Filter types apps see

> why do we need this FilterSnapshot thing at all? and FilterInput::live? why are tehre so many *Filter* symbols???

2026-11-03 12:18, Claude Code session `8979242c-16f9-46aa-adb1-f6c34aadbb7b`. An agent answered
that apps should see only `Filter` and that `FilterInput` and `FilterInput::live` should leave
what `fava` exposes; the user answered "go" (12:21). Later the same session he asked whether a
page whose relay gets nothing would "just close the subscription to relay A?" (12:56), and accepted
that a subscription's number of filters is fixed (13:06). The whole exchange is in
[fava-observations](observations.md#filter-types-apps-see). *Adjacent*: what `fava`'s subscribe
takes and re-exports. A30.

> do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes so basically I would log in, a subscription starts and remains open pulling the kind:3 of that pubkey and mapping it to the p tags basically so sub2 is a kinds:[1] and authors has all the pubkeys tagged in the kind:3 retrieved

> this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!

2026-11-03, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is unavailable. The first message asks for a
subscription whose filter field is another subscription's mapped, live result; the second puts the
mechanism at the primitive level, with `fava-follows` as a DSL over it. Built as `LiveQuery` ([fava](fava.md) A31).

> I do want .without()

> 1. yes, let's go with intersect() then

> let sub1 = fava.subscribe({ kinds: [3], authors: [fava.current_pubkey(), pablo-pubkey] })

> calculating the mutes' authors filter would know "current_pubkey() changed right now", which would trigger a recompute of the filter, but it could know that myFollows is a reactive subscription and that it's in state "recompiling" too (I'm making up that "recompiling" name, don't feel forced to use it) so instead of starting the mutes subscription with authors either [bob, alice_followers] or [bob, <empty-list>] we could allow for the event cache to provide values of what it has, which would give us the best chance of providing the best experience without degrading when we don't have network access or when relays are slow or whatever.
>
> when we don't have bob's kind:3 in the event store it would run mutes' subscription with authors [bob] and, once we receive bob's kind:3 it would add to it the subscription to retrieve bob's follows' mute lists

> mixed lists: whatever

Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`, times UTC. "I do want .without()" is
2026-11-03 22:24:54Z, an answer to an agent's proposal to delete `LiveQuery::combine`.
"1. yes, let's go with intersect() then" is 22:41:32Z, the answer to "Remove `combine`, keep it, or
replace it with `.without()` plus `.intersect()`?": he asked for `intersect` ([fava](fava.md) A40).
The `let sub1` line is 22:20:39Z, his example of a field that mixes a live value and a pubkey
written out (an example, not settled syntax). The mutes passage is the second bullet and the last
paragraph of the 22:41:32Z message, whole: what the mutes subscription does on a switch from
Alice to Bob; the answer to A43. "mixed lists: whatever" is 2026-11-04
00:15:36Z, his answer to whether a mixed list in Rust is a tuple or a `values!` macro: the tuple
stands (A40).

### A nicer surface for composed subscriptions

> we need somethinger nicer than this imo

2026-11-04, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is
unavailable. Said of a subscription of the reposts of the people he follows, mapped by a closure
over `repost.tags.event_ids()` to the event ids their `e` tags name, and fed to the `ids` field of a
second filter.

> the immediate thing would be to have wrappers on common patterns like "extract all 'e' tags, uniq() them".

Same session and day: an idea for what the nicer surface starts with. A value set already holds each
value once (A31).

> the thing `reposted` has, what type is that; would that type have any way of telling us stuff like "event id x was tagged x times in the events I've seen", or "ids were tagged in this order" -- this would allow someone to decide how to sort the `feed` event, such that we could sort the resulting events by "most tagged" or "most recently tagged", etc etc

Same session and day: a question about what the mapped result is and whether it can say how often
and in what order values were named. It leads to A47.

> 1. I need more explanation about what you are proposing for the "tally" 2. an agent is removing `Kind` type; I want just .kinds(6) or kinds(KIND_TEXT_NOTE) 3. I think we should keep the dsl like fava.subscribe(...).flat_map(event_ids) or .flat_map(authors) 4. perhaps a way to do the "tally" thing would be to have other functions besides flat_map like .sorted_flat_map(tagged_events, "chronollogical") or .sorted_flat_map(hashtags, "count")

Same session and day, his answer to an agent's proposal of a tally of the events' tags, extractor
methods on the events and kind constants. Point 2 repeats "A kind is a plain number" above. Point 4
is an idea ("perhaps"), not settled syntax.

> these proposal lgtm

Same session and day, his answer to an agent's proposal of named mapping functions passed to
`flat_map`, plain numeric kinds, and `.flat_map(f).sorted(By::Count|Newest|Oldest)` with a typed
`By` enum in place of a string order (A47). Also in [fava-primitives](primitives.md#requested)
(A22) and [fava-observations](observations.md#requested) (A22).

### Decrypting once, and the encryption store

> once a payload has been decrypted, have the possibility of decrypting it once, store the decrypted payload

> I'm inclined to think this deserves its own encryption-store with its own backing; some apps might choose to use device biometrics to open the decrypted stores

> perhaps fava.encrypt() and fava.decrypt() could check if a encryption-store has been provided

> fava.publish wouldn't know about encryption itself, right? it would just try to finalize the event and event builder would bitch about it?

> add support for the encryption store with a simple fs adapter that simply stores in [store-path]/[encrypted-hash].raw the decrypted payloads -- KISS

> we'll have other adapters, so let's put the fava-encryption-store-fs in crates/encryption-store/ directory

2026-11-06, Claude Code session `9417d933-227f-4a70-a9e7-fac540112da7`; exact UTC times
unavailable. The first is the DMs need. The orchestrating session's outline: `fava.decrypt(&event)
-> Decrypted { event, plaintext }` with the event untouched, `fava.encrypt(peer, plaintext)`, both
delegating to `fava-signer` plus the store check; the store optional, none by default, with
`Fava::new` unchanged; a crate `fava-encryption-store` with the trait and the fs adapter; the hash
covering the reader's key, the peer's key and the ciphertext, so a second account on the device
cannot read the first one's plaintext by decrypting the same public event. He answered "ok, go
ahead". A50, A51.

> group.publish(&fava, event_builder).start() -> instead of an .simple_group(...) in the event builder. It sets the h tag (if it wasnt set), and calls with the appropriate relays function so it publishes to the correct relays
>
> no need to change fava.* with simple groups functions

2026-11-09, Claude Code session `2d8c4ab5-3119-4060-b120-6b5022b24451`, transcript location
517; exact UTC message time unavailable. The group-owned helper returns an ordinary
`PublishBuilder`; the protocol-specific surface stays in `fava-simple-groups`
([Protocols](protocols.md) A3, A13–A17).

### Optimistic reads restricted to relays

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
unavailable. Approves the shared cache's temporary intended-relay association; the full request
is in [fava-event-store](event-store.md#optimistic-reads-restricted-to-relays). Assembly connects
its ordered updates and initializes unfinished loaded publications before routers and delivery
start. Apps keep the ordinary query, subscription and publication APIs.

### Reactive related-group composition

> … the DSL to make this happen should be relatively good, so let's make sure we have a proper good primitives to express this composition in a nice way

> implement it all

2026-11-09, current Codex conversation; exact session identifier and UTC message times
unavailable. The complete request for follows → related groups → list/feed is quoted in
[Protocols](protocols.md#reactive-related-group-list-and-feed). It requires generic composition
primitives, rather than a protocol-owned query runtime.

> to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those

2026-11-09 15:39 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`.
The generic union operation supplies this selection.

### Router access to underlying machinery without routing

> yeah, I think routers shouldnt need to ever use other routes; what I wanted was for routers to not need to reimplement access to cache, live subscriptions, talking to relays; all the underlying machinery that comes from fava-events,observations,subscriptions,cache etc etc

2026-12-03 09:50, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`. *Adjacent*
([fava-routing](routing.md)): clarifies that routers never invoke other routes and reuse the
existing lower-layer machinery (`fava-events`, `fava-observations`, `fava-subscriptions`,
`fava-relay-pools`, cache). At 10:06 UTC in the same session, answering an agent's options to break
the `Fava`–router ownership cycle, the user selected Option B: keep `RouterContext` and
`PreparedRouter` in `fava` (zero new crates) with a strict bottom-up runtime DAG instead of
`WeakFava`. Answered by A58.

### App-triggered connectivity checks

> I think for timing the recommendation is good
> and for scope it would be worth having this dial timeout
>
> some platforms are able to know "I just woke up" so perhaps we can allow apps to call some kind of forced ping or something like that to check if the connections are working or to attempt right now to reconnect? I dont know, but I imagine if I close my laptop for the night and the next morning I open my laptop, an app could have access to see "the computer just woke up" or "the phone just connected to wifi" and the app could tell fava, "bro! I think we're online but we werent a second ago, check your sockets!"

2026-12-03, current session (exact UTC message time unavailable). *Adjacent*
([fava-relay and fava-relay-pools](relays.md)): in the same session, the user confirmed including
the app-triggered wake/online check and exposing `Fava::check_connections(&self)` on `Fava`
(Option A, alongside UniFFI `Fava.checkConnections()`). Answered by A59.

### Event builder extension trait

> "fava-event-builder::Draft" ??? what's that?

> whats the idiomatic rust way of naming something like this? BuildEvent or EventBuild sounds really confusing when something called EventBuilder exists imho

> ok, lets go with that cleanest rust fit

2026-12-04, current session (exact UTC message time unavailable). *Adjacent*
([fava-event-builder](event-builder.md)): the user agreed to rename `Draft` (and `fava::Draft`) to
`EventBuilderExt` and add inherent forwarding methods on `EventBuilder` so plain `EventBuilder`
callers need no extra trait import. Updates A28 and A50.

### Client-only facade boundary and fallible one-shot queries (2026-12-03)

- On 2026-12-03 (current session; exact UTC time unavailable), selecting Option B for relay
  building (`fava-relay-server` directly over `fava-primitives`, `fava-event-model`, and
  `fava-event-store`; [Product](product.md) A12), the user confirmed that relay builders compose
  the shared primitives directly without client-only services (`fava`, `fava-publications`,
  `fava-routing`, `fava-relay-pools`), leaving `fava` as the client-only assembly facade (A14).

> yeah, a reading error can return a result; sounds better for clients too, right?

2026-12-03, current session (exact UTC time unavailable). *Adjacent*
([fava-event-store](event-store.md)): answering whether storage reads and one-shot `query().get()`
should return `Result` while live `observe`/`subscribe` stay infallible. Answered by A14.

## Assumptions

- A59. **App-triggered connection checks on `Fava` (2026-12-03; built; Option A confirmed).**
  Following the user's 2026-12-03 request for an app-triggered wake/online socket check and
  confirmation of Option A ([fava-relay and fava-relay-pools](relays.md) A68):
  - `Fava::check_connections(&self)` delegates directly to `self.inner.relays.check_connections()`
    (probing `Connected` sockets immediately, cancelling backoff and resetting failures on
    `Retrying` / post-drop waiting relays, leaving in-flight dials running, and doing nothing on
    `Disconnected` relays without creating demand).
  - Under `--features uniffi`, `Fava.checkConnections()` projects the exact same top-level call to
    Swift/macOS/iOS apps for `NSWorkspace.didWakeNotification` / `NWPathMonitor` hooks.

- A58. **Strict bottom-up runtime DAG with `RouterContext` and `AuthContext` (2026-12-03; built;
  amends A4, A49, A56).** Following the user's 2026-12-03 09:50 UTC clarification
  and 10:06 UTC selection of Option B ([fava-routing](routing.md) A39):
  - `RouterContext` (`#[derive(Clone)]`) and `PreparedRouter` stay in `fava` (zero new crates).
    `PreparedRouter::new<R: Router>(build: impl Fn(&RouterContext) -> R + Send + Sync + 'static)`
    passes `&RouterContext` instead of `&Fava`. `RouterContext` exposes `events() -> FavaEvents`,
    `observations() -> FavaObservations`, `pool() -> FavaRelayPools`,
    `session() -> Live<Option<Session>>` (read-only), and
    `subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder`.
  - `SubscribeBuilder` splits `SubscribeOps` (`subscriptions`, `observations`,
    `routing: Option<FavaRouting>`, `session: Live<Option<Session>>`) from `PublishBuilder`'s
    `PublishOps` (`publications`, `session: Live<Option<Session>>`). `Fava::subscribe` passes
    `routing: Some(routing)` (calling `FavaSubscriptions::subscribe(input, routing)`);
    `RouterContext::subscribe` passes `routing: None` (calling
    `FavaSubscriptions::subscribe_unrouted(input)`, [fava-subscriptions](subscriptions.md) A51).
    Routers reuse `fava`'s exact `SubscribeBuilder` (`.use_relays(false)`, `.only_on_relays(...)`,
    callbacks, nested `LiveQuery`) without being able to invoke routing or retain `FavaRouting`.
  - `AuthContext` (`#[derive(Clone)]`, exposing `events() -> FavaEvents`,
    `observations() -> FavaObservations`, `session() -> Live<Option<Session>>`) sits below
    `FavaRelayPools`. `PreparedAuthPolicy::new<P: AuthenticationPolicy>(build: impl Fn(&AuthContext) -> P + Send + Sync + 'static)`
    evaluates policies before `FavaRelayPools` is built. `AcceptUserRelays` stores `observations`
    and `session` directly with no `Weak<Inner>`. `FavaRelayPoolsBuilder::auth_policies(...)`
    receives the evaluated chain at build time, removing `FavaRelayPools::install_auth_policies`
    ([fava-relay and fava-relay-pools](relays.md) A66).
  - Strict bottom-up build order in `FavaBuilder::build`:
    1. Open `FavaPublications::open(publication_store)?`; create `FavaEvents`, `FavaObservations`,
       `session: Value<Option<Session>>`, and `current_pubkey: Value<Option<PublicKey>>`; wire
       publication event/stop/intention callbacks, call `publications.restore_events()`, and wait
       for `input.settled`.
    2. Build `AuthContext` and evaluate `auth_policies` into `Arc<[Arc<dyn AuthenticationPolicy>]>`.
    3. Build `FavaRelayPools` with those auth policies via `self.pool.auth_policies(policies).build(input)`.
    4. Build `FavaSubscriptions` via `FavaSubscriptions::builder(relay_for, settled)` (with
       optional `recent_check_capacity`, no `FavaRouting`).
    5. Build `RouterContext` and fold `routers` into `Routers` in list order.
    6. Create `FavaRouting` and call `routing.install(routers)`.
    7. Start `publications.start_delivery(routing.clone(), relay_for)`.
    8. Construct `Fava { inner: Arc<Inner> }`.
  - Because every ownership edge points strictly downward in the DAG, there is no `WeakFava` and no
    strong reference cycle: dropping all `Fava` handles immediately drops `fava::Inner`,
    `FavaPublications`, and `FavaRouting`, releasing installed routers and their tasks cleanly.

- A55. **Lazy value composition and correlated children (2026-11-09, implementation design).**
  `LiveQuery` gains same-value union, value-to-values projection, keyed semijoin and ordered-child
  left enrichment. A lazy native subscription description connects live keys to fixed native
  builders for consumption by `fava-feed`. `fava` owns query identity, lexical ancestor reuse,
  current gating, child lifecycle and live request enumeration. Distinct selected event witnesses
  supplied by `fava-observations` preserve exact `Seen` through overlapping paths; no protocol
  interpretation enters `fava`. The implementation contract and acceptance checklist are in
  [Reactive simple-group composition](../notes/simple-group-composition.md). These additions use
  the existing native query/result types and fixed operation settings.

  Each operation namespace owns one cached request graph. Repeated `ValueSubscription::requests()`
  calls clone that graph instead of constructing new live derivations. The cached graph reads
  plain version inputs and accesses its namespace weakly; internal child request graphs add no
  namespace retention. Ownership is added only to the externally returned live view, so a
  requests-only holder keeps its operation alive without a namespace/cache self-cycle. A
  values-only holder likewise keeps the native namespace and its cached request facts alive
  after the original `ValueSubscription` wrapper is dropped. Dynamic request membership and
  close/stop continue through that same native graph.

- A54. **`SubscribeBuilder::close_on_eose()` (2026-11-07, agent design; the user's words are in
  Requested above).** A per-subscription option, default off, that `start()` forwards as
  `SubscribeInput::close_on_eose` ([fava-subscriptions](subscriptions.md) A49 owns what it does).
  It takes no argument, since the user wrote `.close_on_eose()`, and no way to turn it off again:
  the default is off. `Fava::subscribe` and `Fava::builder()` are unchanged; Swift exposes it as
  `closeOnEose()` and the REPL as `.close_on_eose()` on the same builder, with no REPL-specific
  behavior. A nested query (A31) is started from a clone of its own builder, so an option chained
  before `flat_map` is that query's own; the outer subscription's option does not reach it, and
  a nested query that does not set it keeps its requests open. `skip_cache()` leaves the option
  alone. `fava-feed` keeps its page semantics and does not use it.
- A53. **A nested set that shrinks moves the REQ with it; the shrinking `#t` seen on damus was a
  replaced list, not a stale read (2026-11-06, agent finding; the user's words are in
  [verification](verification.md#a-controllable-mock-transport)).** The feed of
  `feed-hashtags.fava` wrote kind 1 REQs whose `#t` count went down while the hashtags seemed to
  grow. Run against the same relays (app router on primal, damus and nos.lol, outbox router on
  purplepag.es; pablof7z's follows in three runs, fiatjaf's in one; `Feed` and a plain
  `subscribe` alike), every decrease came right after the observation removed a kind 10015 list:
  nos.lol and primal hold `0d092bca` by `c230edd3…` (`created_at` 1793987195, six `t` rows); the
  author's own relay sends `08c8b7a0` (1793987690, no `t` rows, empty content), which replaces it,
  so `poetry`, `metaphysics`, `hiking`, `anthropology`, `archaeology` and `geology` leave the set
  and the next REQ (for example 26 → 25, 17 → 12). That is replacement as designed: the set is
  the public `t` rows of each author's newest list. No decrease without a removed list was seen.
  A one-off `fava-feed` test on `fava-transport-mock` (verification A30), 40 follows whose lists
  arrive in batches, gave REQs of 25, 49, 73, 97 and 121 hashtags, each a superset of the last; it
  was not kept, because a growing nested set is `fava`'s behavior and `tests/list_change_cost.rs`
  covers it. Each change writes a new
  REQ and closes the old one because the filter has `limit: 50`, and a filter with `limit` is
  covered only by an equal one ([fava-relay](relays.md) A8). Nothing changed in code.

- A52. **The pool accessor is `Fava::pool()` (2026-11-06; the user's words are in the
  [ledger](../EXPLICIT_REQUIREMENTS.md)).** `fava.relays().relays()` read badly. `Fava` holds one
  shared pool, so the accessor is singular: `fava.pool().relay(url)` and `fava.pool().relays()`.
  `FavaRelayPools` keeps its own `relays()` and `relay(url)`; `Fava::relays()` is removed with no
  alias. Supersedes the accessor name in A9, A17 and the relay-pool slice of
  [fava-relay](relays.md); those now say `pool()`.
- A50. **`fava.decrypt` and `fava.encrypt` delegate (2026-11-06, the user's outline).**
  `fava.decrypt(&event)` returns `Decrypted { event, plaintext }` (`fava_primitives::Decrypted`,
  re-exported; both `fava` and `fava-nip51` name it), the event a clone left as it is. Empty
  content is empty plaintext and asks nothing, so an empty list reads without a signer. Otherwise
  the reader is the logged-in session's key, the peer is `fava_signer::peer(&event, reader)`, the
  encryption store answers first, and on a miss the session's signer decrypts
  (`Signer::decrypt`, NIP-04 or NIP-44 by the text) and the store records the result. A store hit
  needs no signer, so a read-only session reads what was decrypted before. Nobody logged in, or a
  read-only session on a miss, is `EncryptionError::NoSigner`. `fava.encrypt(peer, plaintext)`
  returns the NIP-44 ciphertext from the logged-in signer and records it. `impl Encryptor for
  Fava` is the same operation with `None` for its own key, so `draft.encrypt(&fava)` records too
  ([fava-event-builder](event-builder.md) A26). The session is read when the call is made, as for
  `fava.sign`. `Encrypted` is re-exported with `EventBuilderExt`. `fava.publish` knows nothing of encryption:
  a pending draft fails its finalization with `PublishError::Build(BuildError::Unencrypted)`.
  Agent design, reviewed by Opus.
- A51. **The encryption store (2026-11-06; builder wiring updated 2026-12-02, A56).** `fava-encryption-store` holds only
  `trait EncryptionStore: Send + Sync + 'static` with `plaintext(reader, peer, ciphertext) ->
  Option<String>` and `record(reader, peer, ciphertext, plaintext)`, both synchronous and without
  errors: a store that cannot keep a payload drops it and the next decryption asks the signer
  again. How a store is opened (a directory, a keychain, biometrics) is the adapter's.
  `FavaBuilder::encryption_store(store) -> Self` configures one before routers are built (replacing
  the earlier post-construction `Fava::with_encryption_store`); there is none by default, and
  `Inner` holds it immutably so every `Fava` clone and router shares it. Adapters sit under
  `crates/encryption-store/<adapter>` (the user's words), the trait crate beside them at
  `crates/fava-encryption-store`, as `fava-routing` sits beside `crates/routers/`.
  `fava-encryption-store-fs` (`crates/encryption-store/fs`) is `FsEncryptionStore::new(directory)`:
  each payload is `<directory>/<hash>.raw` holding the plaintext, the hash the lowercase hex
  SHA-256 of the reader's key bytes, the peer's key bytes and the ciphertext's bytes (one hash, the
  user's `[encrypted-hash].raw`, keyed per account as the outline asked). The directory is created
  on the first record; a record writes a temporary file and renames it into place, so a read never
  sees half a payload. An Opus review proposed hashing the ciphertext alone, so a hit needs no key;
  the outline's per-account key was kept.

- A47. **`.flat_map(f).sorted(by)` gives a query whose started result is a list in an order, each
  entry with numbers (2026-11-04, the user's words above).** `LiveQuery::sorted(by: By) ->
  SortedQuery<V>`; `SortedQuery::start() -> ValueSubscription<V, Vec<(V, Seen)>>`. `By` is
  `Count` (most selected events naming a value first, "most tagged"), `Newest` (the value named most
  recently first, "most recently tagged") or `Oldest` (the value named first first, "ids were
  tagged in this order"). `Seen` is `{ events, newest, oldest }`: how many selected events name the
  value, and the `created_at` of the newest and the oldest of them
  ([fava-observations](observations.md) A22). That the entries carry the numbers (count, oldest,
  newest) is his decision: asked, he answered "yes, keeing the tag count would be useful for the
  tagged x times thing" (ledger, same entry), after his question's words "event id x was tagged x
  times in the events I've seen". The oldest and newest times are the agent's reading of "ids were
  tagged in this order", which he did not confirm separately. Times are the naming events'
  `created_at`, never arrival times, which would differ between runs and devices (his 2026-07-01
  rule that a reposted event sorts by the repost's `created_at`, in the repo's notes on wanted
  capabilities); `By::Count` counts events, and an event that names a value twice counts once;
  ties go to the value's own order. Removing a naming event changes the numbers and so the order.
  `ValueSubscription<V, T = BTreeSet<V>>` has a second type parameter, the type `live()` gives, so
  `LiveQuery::start()` and its callers read as before. A started sorted query also has `set()`, its
  `Live<BTreeSet<V>>`, which changes only when the set does: the one to put in a filter field.
  `Values` is not implemented for `SortedQuery`, because a field reads a set. The list in a field
  would wake the field on every naming event, and the set does not. Settings are chained on the
  builder or the `LiveQuery` before `sorted`. A sorted `without` or `intersect` orders by the first
  part's facts for the values that remain, held and released with the set under A43. The list
  and `set()` run under the query's own settings, not the feed's (A34).

- A48. **Mapping functions are plain functions (2026-11-04; [fava-primitives](primitives.md)
  A22).** `flat_map` is the one way to map events to values and takes any `Fn(&Event) -> I`;
  `fava-primitives` names the common mappings as functions (`ids`, `authors`, `event_ids`,
  `public_keys`, `coordinates`, `hashtags`, `identifier`), so `.flat_map(event_ids)` replaces a
  closure over the tags. They are the only readers of those tags: `Tags` has no `event_ids`,
  `coordinates` or `identifier`. A value set holds each value once, so no mapping de-duplicates.
  That a sorted entry carries the numbers is his decision (A47).

- A50. **Totals an app can peek at (2026-11-06, agent decision; the user's words are in
  [Peeking at totals](#peeking-at-totals)).** Every total is a plain read taken when the app asks
  (the user allowed that); none is live. Only one adds a method here.
  ```rust,ignore
  let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(SqliteStoreBackend::open(path)?));
  let fava = Fava::builder(publication_store, Arc::clone(&cache), pool)
      .routers(routers)
      .build()?;

  // Total events in the event store: the cache the app passed to Fava::builder.
  let events = cache.count();                       // Some(48_213); None if the backend failed

  // Total subscriptions the app opened.
  let opened = fava.subscriptions_open();           // 12

  // The relay totals come from the pool's Relays.
  let relays = fava.pool().relays().snapshot();
  let known = relays.len();                         // total known relays
  let connections = relays
      .values()
      .filter(|relay| *relay.connection().snapshot() == Connection::Connected)
      .count();                                     // total connections
  let reqs: usize = relays
      .values()
      .map(|relay| relay.subscriptions().snapshot().len())
      .sum();                                       // subscriptions as REQs on the wire
  ```
  - **Total events:** `EventCache::count` ([fava-event-store](event-store.md) A52), read on the
    handle the app holds. `Fava` forwards nothing: a second door to the same fact.
  - **Total subscriptions:** the user wants both counts, "depends on the context". The app reads
    the one its context needs. `Fava::subscriptions_open()` forwards
    `FavaObservations::open` ([fava-observations](observations.md) A23): each `subscribe(..)`
    started and not yet stopped or dropped, nested queries' subscriptions included. A subscription
    whose relay demand was closed (`close()`) still watches the cache, so it counts here and has no
    REQ. REQs on the wire are read from the relays ([fava-relay](relays.md) A64): ten subscriptions
    with one filter can share one REQ, and one subscription to three relays makes three.
  - **Total connections and known relays:** read from `fava.pool()` ([fava-relay](relays.md)
    A64); known relays are the relays the pool created a `Relay` for, not relays named in cached
    relay lists (the user's "2").
  - The REPL's bindings for these are left for later.

- A56. **Uniform `Type::builder(...).option(...).build()` construction (2026-12-02; user quotes
  in [the ledger](../EXPLICIT_REQUIREMENTS.md), fava, "Builder consistency"). Replaces A49's
  positional `Fava::new` and the post-construction `with_encryption_store` /
  `with_recent_check_capacity` mutators.**
  ```rust,ignore
  let fava = Fava::builder(
      store,
      cache,
      FavaRelayPools::builder(transport).req_debounce(Duration::from_secs(60)),
  )
  .routers([
      AppRouter::build([app_relay]),
      OutboxRouter::builder([indexer]).author_max_write_relays(Some(3)).build(),
      FallbackRouter::build([fallback_relay]),
  ])
  .auth_policies([AcceptUserRelays::prepare(), Decline.into()])
  .encryption_store(encryption_store)
  .recent_check_capacity(NonZeroUsize::new(100_000).unwrap())
  .build()?;
  ```
  - `Fava::builder(publication_store, event_cache, pool) -> FavaBuilder` (`#[derive(Clone)]`,
    `#[must_use]`) takes the three required inputs, chains optional `.routers(...)`,
    `.auth_policies(...)` (A4, A49), `.encryption_store(...)`, and `.recent_check_capacity(...)`,
    and finishes in `.build() -> Result<Fava, StoreFailure>`.
  - `Fava` stores `subscriptions`, `publications`, and immutable
    `encryption_store: Option<Arc<dyn EncryptionStore>>` inside `Arc<Inner>` (reducing `Fava` to
    `{ inner: Arc<Inner> }`), so every `Fava` clone and every router built inside
    `FavaBuilder::build` sees the exact same `encryption_store`, `recent_check_capacity`, and
    installed `auth_policies` with zero runtime locks or clone divergence.
  - `Fava::new`, `Fava::with_encryption_store`, and `Fava::with_recent_check_capacity` are deleted
    so there is one construction door.
  - Peer crates adopt the same convention: `fava-subscriptions` uses
    `FavaSubscriptions::builder(relay_for, settled).recent_check_capacity(...).build()` (amended
    by A58 / [fava-subscriptions](subscriptions.md) A51 to drop `routing`), `fava-relay` uses
    `Relay::builder(url, transport, input).req_debounce(...).auth_policies(...).build()` (relays
    A65), `fava-relay-pools` uses
    `FavaRelayPools::builder(transport).req_debounce(...).auth_policies(...).build(input)` (relays
    A66), `fava-router-outbox` uses
    `OutboxRouter::builder(indexers).author_max_write_relays(...).build()`, and
    `fava-router-fallback` takes initial relays directly in `FallbackRouter::build(relays)`
    matching `AppRouter::build(relays)`.

- A57. **Lazy single-entity reads (`LatestQuery` / `LatestSubscription`), `SortedQuery` chaining,
  `#[must_use]` on lazy types, and `fava-blossom` `.with_session` alignment (2026-12-02, feature
  `015-builder-and-lazy-api-consistency` Slice B).**
  - `SubscribeBuilder::latest<T: Send + Sync + 'static>(self, mapper: impl Fn(&Event) -> Option<T> + Send + Sync + 'static) -> LatestQuery<T>`
    provides one shared lazy single-entity read primitive in `fava` with no `Ord` bound on `T`.
    `LatestQuery<T>` (`#[must_use]`) forwards `.on_relays`, `.only_on_relays`, `.use_relays`,
    `.with_session`, `.skip_cache`, `.close_on_eose`, `.accepted_staleness`,
    `.without_accepted_staleness`, and `.groupable` to its inner `SubscribeBuilder`; nothing starts
    until `.start()`.
  - `LatestQuery::start(self) -> LatestSubscription<T>` tracks admitted events where `mapper`
    returns `Some(_)` ordered by maximum `(event.created_at, event.id)` and falls back to the
    next-newest remaining matched event (or `None` if empty) when the current winner appears in
    `change.removed`. `LatestSubscription<T>` exposes `live() -> Live<Option<T>>` (retaining
    `Arc<Subscription>` via `Live::keep_alive`, so dropping the handle keeps the read running while
    any clone or derived view is held), `requests()`, `backfill()`, `close()`, and `stop()` (which
    releases relay demand, observation, and the live value immediately even while `Live` clones
    remain).
  - `LiveQuery`, `SortedQuery`, `SubscriptionSet`, and `LatestQuery` all carry `#[must_use]`.
  - `SortedQuery<V>` forwards `.on_relays`, `.only_on_relays`, `.use_relays`, `.with_session`, and
    `.skip_cache` to its inner `LiveQuery<V>` before `.start()`.
  - The three formerly eager protocol reads (`fava-profile` `FavaProfile::profile`, `fava-blossom`
    `FavaBlossom::blossom_servers`, and `fava-simple-groups` `SimpleGroup::metadata`) now return
    `LatestQuery<T>`, deleting duplicate reducers (`read_profile`, `subscribe_server_list`) while
    UniFFI wrappers call `.start().live()` so Swift `@Live` entry points remain unchanged.
  - `fava-blossom` request builders (`UploadBuilder`, `DownloadBuilder`, `ListBuilder`,
    `DeleteBuilder`) replace `.with_signer(Arc<dyn Signer>)` with `.with_session(impl Into<Session>)`
    for consistency with `SubscribeBuilder`, `PublishBuilder`, and `LiveQuery`.

- A49. **Superseded by A56 (2026-12-02) as to `Fava::new` vs `Fava::builder`, and amended by A58
  (2026-12-03) as to strict bottom-up startup order, `&RouterContext`, `&AuthContext`, and acyclic
  ownership.** (2026-11-04; the
  user's words are in [the ledger](../EXPLICIT_REQUIREMENTS.md), fava, "Construction does all the
  setup"). Replaces A46's `Fava::builder`, and A3's separate install step.
  ```rust,ignore
  let fava = Fava::new(
      store,
      cache,
      FavaRelayPools::builder(transport).req_debounce(Duration::from_secs(60)),
      [AppRouter::build([app_relay]), OutboxRouter::build([indexer])],
  )?;
  ```
  - The pool is a `fava_relay_pools::FavaRelayPoolsBuilder` (transport and `req_debounce`, default
    5 ms; relays A62), completed with the event input of the `Fava` being assembled. `fava` does
    not re-export it: the app imports it from `fava-relay-pools`.
  - The router list is a required argument; `[]` is valid and routes nothing, so explicit-relay
    and cache-only use is unchanged. Each element is a `PreparedRouter`, one concrete type, so
    routers of different types make one list. `PreparedRouter::new(|fava: &Fava| router)` is the
    only constructor: a router crate's `build` calls it, and an app's own router uses it. The
    closure runs in list order, with the `Fava` the router will run on; `fava` names no router
    crate. **Changed 2026-11-06 ([Swift bindings](swift-bindings.md) A13):** the closure is a
    `Fn` and the value is `Clone`, a recipe that builds one router for each `Fava` it is listed
    for, because a Swift object cannot be given up to `Fava::new`; it ran once and was not
    `Clone` before.
  - Order: open the publication store; create `fava-events` and `fava-observations`; connect event,
    current-intention and stop inputs; initialize unfinished loaded events and intentions and
    wait for that input to settle; complete `fava-relay-pools`; create `fava-routing`,
    `fava-subscriptions`, and `Fava`; evaluate `auth_policies` with `&fava` and install them into
    `fava-relay-pools` (`relays.install_auth_policies`) **before** routers and delivery; build each
    router and install them; start delivery of the restored and new publications
    (`publications.start_delivery`); return. Installing `auth_policies` before routers and delivery
    guarantees that router subscriptions and restored publications already see the app's NIP-42
    policy chain on their first relay connection.
  - `FavaRouting` still starts uninstalled and retains the routes opened before `install`: the
    owner has to exist before `Fava`, and `Fava` before any router is built, and a build closure
    may subscribe. Such a route starts when the routers are installed. `Fava::routing()` and the
    public install step are gone; `Fava::router::<R>()` returns `Option<R>`, `None` inside a build
    closure because nothing is installed yet.
  - A router that took a `Fava` clone while `new` built it keeps the recent-check memory that
    clone had, so `with_recent_check_capacity` (A25) does not reach it.
  - A router that holds `Fava` (the outbox router) and `Fava` holding the routers are a strong
    reference cycle, as before this change; construction neither adds nor removes it.
  - No fallible router setup: a `PreparedRouter` closure returns the router.
- A46. **Superseded by A49 (2026-11-04): `Fava::builder` and `FavaBuilder` no longer exist.** The
  relay REQ debounce is set at setup on the pool builder handed to `Fava::new` (relays A62); the
  value is read before any owner starts, so nothing changes it later. The REPL binds it as
  `FavaRelayPools::builder(transport).req_debounce(seconds)`, `seconds` being a number that may be
  fractional (`0.005` is 5 ms).
- A45. **A route that lacks a key costs a CLOSE and a REQ; cause found and fixed in
  `fava-router-outbox` (2026-11-04).** A37 saw, in some runs, two relays close a one-key REQ when
  a key was added and write it again when a key was removed. That happens when a route lacks a key
  it had: `fava-relay` closes the REQ nothing references and opens it again when the key returns.
  So "covering makes re-routing free" (relays A54) holds only while a route never loses a key.
  Cause: `fava-subscriptions` opens the new route for a changed filter before it drops the old
  one, and `OutboxRouter` evicted its least recently read relay list at 1000 entries whatever
  still named it. With 1001 followed keys the new route's lookup evicted a key's list, the new
  route found no relays for that key, and the key left the demand. It cost wire bytes only when
  that key had a REQ of its own (a piece written when relays were re-picked during the first
  list), which is why 3 of 11 runs showed it. The router now evicts only entries no open route
  names (`fava-router-outbox` and routing A14), so a route naming more keys than the capacity
  keeps all of them. Proof: `a_route_naming_more_keys_than_the_capacity_keeps_every_key_for_the_next_route`
  (capacity 2, three keys, no network) fails without the change (the new route covers 2 of 3
  keys) and passes with it. `fava-routing` and `fava-subscriptions` are unchanged: a router that
  keeps its own state is what makes a fresh route complete; no key is dropped for a missing list
  by anything else, because a key never resolved has had no relays to lose.
- A44. **Where the build departs from the design the assumptions below came from (2026-11-03).**
  The code's truth wins.
  - One private `Config` type (settings plus `skip_cache`) is both what an operation passes down and
    what is chained on a `LiveQuery`; the design had two types of the same shape.
  - `Filter::under` returns one filter's snapshot with whether it is whole and how many of its
    inputs can change; a private `fold` joins several into the `Live<Vec<FilterSnapshot>>`
    `observe` takes, and holds at a meeting point (A43).
  - `FieldValue`, the return type of `Values::into_field`, is `pub` and `#[doc(hidden)]` inside a
    private module, with a crate-private list of parts, so no app can name it or build one. A
    caller that converts dynamic values, such as the REPL, builds a `Values` from the tuple
    `(Live<BTreeSet<T>>, Vec<Live<BTreeSet<T>>>, Vec<LiveQuery<T>>)`: its fixed values, its live
    sets and its queries.
  - `NestedQueries` keeps a weak reference to each query's node. A query a rebound field no longer
    holds is stopped, with the key space of a `without` or `intersect` of its own, as soon as the
    filter's field list is read again; a lookup counts as a hit only while the node is alive, so a dropped
    query's address, if reused, never reads the old query.
  - `Fava::query(..).get()` with a `LiveQuery` field starts the nested queries with relay work off
    for every one of them, even one that chains `use_relays(true)` (a private `local_only` flag on
    `Config`, inherited by every key space below). It needs a Tokio runtime: a nested query's
    observation spawns its refilter task. A live filter read by `get()` alone needs none; the
    runtime need is new with `LiveQuery`.
  - `ValueSubscription::requests()` lists the subscriptions the set's own queries opened, not those
    their filters' nested fields opened.
  - Showing a filter in the REPL (`fava::snapshot`) reads a query field as the empty set (A36).

- A43. **Closed 2026-11-04: where two or more inputs that can change meet, a read uses only
  current parts (built).** The question asked of the user was "Accept the brief mix, or build the
  hold?". His answer on the account switch is in the ledger (under `fava`): the mutes subscription
  asks for `[bob]` while Bob's kind 3 is not in the cache, adds Bob's follows' mute lists once it
  arrives, and takes what the cache holds when it is there, never `[bob, alice_followers]`. The
  rule below gives exactly that, and needs no coordinator that holds every write.

  A started query is **current** when its observation has delivered the changes for exactly the
  filters its inputs give now (`Observation::delivered`, [fava-observations](observations.md) A20),
  and every query under it is current. A current query's set reflects every input it reads at this
  instant, so two current parts read together agree on every input they share: the logged-in key, a
  filter setter call, a nested list. A **meeting point** is a read of two or more inputs that can
  change: the fields and the filters of one operation (each query part counts as one, and so does
  each live value that is not closed), and the parts of a `without` or `intersect`. It reads fresh
  values only when every query part is current, and otherwise keeps its last whole value, so the
  observation, the relay demand and the app's events stay on the old instant until the new one is
  whole. A read of one input that can change reads it directly and moves on every refilter, because
  nothing meets there. Currency is computed at every level either way, so a meeting point higher up
  still knows when the parts below it are whole.

  ```rust
  // Notes by the people I follow that mention me. Switch from Alice to Bob:
  Filter::new().kinds(KIND_TEXT_NOTE).authors(follows(&fava, me)).pubkeys(fava.current_pubkey());
  // without the rule: for a moment, notes by Alice's follows that mention Bob (in neither result)
  // with it:          Alice's result until Bob's follows are in, then Bob's

  follows(&fava, me).without(mutes(&fava, me));
  // without the rule: for a moment, Bob's follows minus Alice's mutes (Bob's muted people shown)
  // with it:          Alice's set until both of Bob's lists are read, then Bob's
  ```

  `fava` keeps each query's set and its currency apart (`Piece { values, current }`), and one
  helper (`meet::gated`) serves the operation's fold and every `without` and `intersect`. A
  subscription is current when `whole && delivered == used`, with `used` the filters its observation
  reads. A query is current at `start`, because `observe` refilters before it returns. A cycle (A39,
  not guarded) is never current, so it holds. An observation's `delivered` is written around the
  delivery, so a set written inside the delivery (`mapped`, synchronously) is never read with the
  marker of other filters; that dependency is recorded in observations A20.

  What it costs: a meeting point holds while an input keeps changing. Under an input that never
  pauses (a relay flood growing a list that two parts read), it moves when the input pauses. No
  scheme without a coordinator avoids that, and a level with one changing input does not hold.

  What it does not cover: parts in separate subscriptions (`fava-feed` opens one subscription per
  head, and an app can zip two `ValueSubscription::live()` values itself), which a union only turns
  into members of the old result or the new one; and data that has not arrived, which is the first
  instant of a key with its lists missing, as at first login. Two filters of one subscription, each
  with a query field, are one meeting point.

- A42. **A query's identity is its node; an operation starts it once.** Every clone of a
  `LiveQuery` shares one node, and an operation starts a query once under one set of settings,
  however many fields, filters, lists and `without` or `intersect` parts hold it. A `without` or
  `intersect` with its own settings gets a key space of its own (`NestedQueries::child`), closed and
  stopped with its parent. Separate operations each start their own: `fava-feed` opens one head
  subscription per filter, so three filters sharing one follow set start three kind-3 queries per source. Equal REQs
  share one relay `REQ`; the cost is one more observation and fold each.

- A41. **REPL mappings are Rust functions named, not closures (built; [e2e-apps](e2e-apps.md)
  A103).** `$fava.subscribe($filter).flat_map(public_keys)` passes the function by its path.
  Closures are not built: they would need a synchronous evaluator, because REPL evaluation is async
  and non-`Send` while the mapping runs synchronously on the event worker. The named functions are
  `ids`, `authors`, `event_ids`, `public_keys`, `identifier` and `followed_keys`;
  `coordinates` and `hashtags` wait for a REPL `Coordinate` and a borrowed-text field.

- A40. **A field takes a list of parts, and its set is their union; `LiveQuery::without` and
  `LiveQuery::intersect` are difference and intersection (2026-11-04, the user's words in the
  ledger under `fava`).** A part is anything a field takes: a value, an `Option`, a `Live`, a
  `BTreeSet`, a `LiveQuery`, or a list of parts. Parts of one type go in an array or a `Vec`
  (`authors([alice, bob])`); parts of different types go in a tuple of up to eight
  (`authors((fava.current_pubkey(), pablo))`). His `authors: [fava.current_pubkey(), pablo_pubkey]`
  cannot compile in Rust, because an array's elements share one type, so Rust writes it as the
  tuple, and the REPL takes it as he wrote it (a list of any parts). The agent asked whether Rust
  writes the mixed list as a tuple or with a `values!` macro; he answered "mixed lists: whatever"
  (2026-11-04), so the tuple stands. That split is Rust's, not a second door: `[a, b]` and `(a, b)`
  are the one list. The one-element case (`authors(q)`) is a
  list of one. An empty set is `BTreeSet::new()`; `[]` has no element type to infer.

  ```rust
  Filter::new().authors((fava.current_pubkey(), follows(&fava, fava.current_pubkey())));  // me and my follows
  Filter::new().authors(follows(&fava, me).without(mutes(&fava, me)));
  Filter::new().authors(follows(&fava, me).intersect([alice, bob]));
  ```

  `a.without(b)` and `a.intersect(b)` take `b` as anything a field takes. The receiver is a
  `LiveQuery`, the only type in `fava` that has methods. Neither takes a closure, so the REPL can
  write them (`$follows.without($mutes)`). Both parts run under the same inherited settings; a
  `without` or `intersect` with its own settings starts its parts in a key space of its own
  (A42), and settings chained on it apply to every part that sets none. Intersection was approved
  inside NMP's `setOp(.union/.intersect/.diff)` ("ok, this all looks good", 2026-08-13) and the user
  asked for it by name on 2026-11-04. `LiveQuery::combine`, which took a closure and gave the union,
  the difference and the intersection through it, is deleted. `Values` is generic over parts:
  `impl<T: Values<V>> Values<V> for [T; N]`, for `Vec<T>` and for tuples, and the `[V; N]`,
  `Vec<V>`, `[&str; N]` and `Vec<&str>` impls are gone, because a value and `&str` are parts. They
  do not overlap with the impls for `Live`, `Option`, `BTreeSet` and `LiveQuery`. Fixed parts cost
  what a fixed set costs, because each is a closed `Live`.

- A39. **A filter whose field reads its own subscription (a cycle) is not guarded.** A guard is
  safety machinery to ask the user about first.

- A38. **Every setting in the user's 2026-09-10 scope reaches the nested queries:** session,
  `skip_cache` (his `use_cache`, now `skip_cache()`, [fava-scope](scope.md) A28), `use_relays` and
  the relay sets, `only_on_relays` included. That is his "this scope applies to the two fava.queries
  inside the subscribe", with `relays: [relay1, relay2]` in that scope. His 2026-09-07 per-level
  overrides are the inner query's own settings, which win. Inherited `only_on_relays` brings its
  read admission with it. `groupable` and `accepted_staleness` were not in his scope and do not
  propagate. The session is the one resolved when the outer started, fixed for the operation.

  Order, nearest first: the query's own settings, then those of each enclosing `without` or
  `intersect`, then the outer operation's. A query's own settings are one setting each, wherever they were chained:
  `flat_map` copies the builder's settings into the query, and a `LiveQuery` setter replaces them,
  so the later call wins, as on the builder. In
  `a.only_on_relays(x).without(b).only_on_relays(y)` inside an outer pinned to `z`, `a` asks `x`
  and `b` asks `y`; `z` reaches neither.

  An inherited setting can be overridden only in the direction a setter exists. An inner level can
  replace the session, set `use_relays` either way, and replace `only_on_relays` with its own set.
  It cannot turn off an inherited `skip_cache` (a flag with no "use the cache" setter), cannot drop
  an inherited `on_relays` (the set has no unset state), and cannot leave an inherited
  `only_on_relays` for routing (no setter means "use routers here"). A nested query that chains
  `on_relays` under an inherited `only_on_relays` still asks only the inherited set, because an
  exclusive set wins over `on_relays` whatever the order ([fava-scope](scope.md) A22). Setters for
  the reverse would be new surface nobody asked for.

- A37. **A 1000-key list that gains a key costs, per relay that gains it, a one-key REQ, a new
  REQ for the whole list with `limit: 1`, and two CLOSEs; one that loses a key costs nothing
  (measured 2026-11-04, after `fava-relay` implemented relays A6 to A9 and the fold of A57).**
  `Req::set_filters` plans the demand again: the open REQ still covers the keys that
  stay, so only the new key is written; once that REQ has its `EOSE` the relay opens a new REQ
  for the union (relays A57), and when that has its `EOSE` closes the two older ones, which is
  the second to fourth message. A key that leaves is no longer
  asked for by the demand but its REQ stays open until its last holder lets go (relays A53). Before
  the fold, a key added cost only the one-key REQ (327 bytes on 3 pinned relays, 218 on outbox) and
  left one more REQ open per added key; the table below is after the fold. Before covering, a change
  moved the demand to a new subscription (`CLOSE <old id>`, `REQ <new id>` with the whole new
  filter): a pinned relay got 201,381 bytes for one added key and 201,180 for one removed, and
  outbox routing re-sent all 20 relays (162,285 bytes for an added key, 27,153 for a removed
  one). Measured with a recording transport that accepts every connection, a note subscription
  with `authors: follows(..)` shaped as `subscribe(kind 3 by me).flat_map(keys)`, messages counted
  from the moment the kind-3 event reaches the app until the relay traffic is quiet for a second:

  | Case, event | Relays with a new note REQ | Note REQs | CLOSEs | Bytes written | To the last note REQ (debug / release) |
  |---|---|---|---|---|---|
  | Pinned, 3 relays: first list, 1000 keys | 3 | 3 (1000 keys each) | 0 | 201,126 | 17 ms / 7 ms |
  | Pinned: one added | 3 | 6 (3 of 1 key, 3 of 1001 keys with `limit: 1`) | 6 | 201,792 | 25 to 36 ms / not measured |
  | Pinned: one removed | 0 | 0 | 0 | 0 | none written |
  | Outbox, 20 write relays, 2 per key: first list | 20 | 50 to 60 (three runs; each relay: two pieces of the 100 keys, then the whole 100 with `limit: 1`, where both pieces were written) | 30 to 40 | 237,290 to 271,440 | 15 s to 17 s under load / not measured |
  | Outbox: one added | 2 (its two write relays) | 4 (1 key, then 101 keys with `limit: 1`, per relay) | 4 | 13,928 | 1.3 s to 2.1 s under load / not measured |
  | Outbox: one removed | 0 | 0 | 0 | 0 | none written |

  The note relays in the measurement answer every `REQ` with `EOSE`, which the fold needs: without
  it the rows are the earlier ones (3 REQs, 327 bytes for a pinned add). The fold costs the whole
  list per relay for an added key (201,792 bytes against 327; 2 CLOSEs per relay instead of the
  1 that rewriting one REQ under its own id needed), the price of one REQ per relay that A57
  records; the outbox first list is written more than without the fold (237,290 to 271,440
  bytes against about 135,000) because each relay's pieces fold into a new REQ. Since relays
  A61 a fold combines only REQs the folding `Req` holds alone and writes the whole filter that
  `Req` asks for now. The routed `Req` on each relay carries one filter per routing pass (7 or 8
  on the first list, each a subset of the next); the fold joins them into one filter (relays
  A57). Before it did, a `Req` with more than one filter never folded: the first list left two
  REQs on most relays, and the added key folded them on every relay whose route had shrunk back
  to one filter (8 to 22 REQs, 40,946 to 135,978 bytes, run to run). The debug
  timings were taken with the host at a load average of about 350, so they compare with neither
  the earlier column nor each other (the earlier 740 to 810 ms became 18 s with the fold turned
  off, on the same host, in an earlier run). Release was not re-measured.

  The bytes are the encoded `REQ` and `CLOSE` frames written to the note relays (the 1000-key
  lookup REQ to the indexer is left out), about 67 bytes per key. The outbox first-list row
  varies per run: relays are re-picked as relay lists resolve, so a relay can receive several
  REQs (a few keys, then the rest) before the set settles. Every key lands on exactly its two
  write relays (2000 keys in all), against 0.91 to 1.30 MB and 2 to 17 CLOSEs before. Before
  2026-11-04, in 2 of 3 release runs and 1 of 8 debug runs (3 of 11 in all), two relays instead
  closed a one-key piece when the key was added and wrote it again when a key was removed (2 CLOSEs
  and 254 bytes, then 2 REQs and 218 bytes). Cause, found 2026-11-04: `OutboxRouter` evicted a
  relay list at 1000 entries although the replaced route still named it, and the test follows
  1001 keys; the new route lacked that key's relays (A45). `OutboxRouter` now evicts only lists no
  open route names, and the test asserts exact counts: on the added step 4 note REQs and 4 CLOSEs
  (the fold of A57, on the two write relays only), and nothing written on the removed step. Rerun with
  `tools/bazelw test //crates/fava:list-change-cost --nocache_test_results --test_output=streamed
  --test_arg=--nocapture` (add `-c opt` for the release
  column); it asserts the REQ counts of the pinned rows and the outbox rows. The
  outbox rows use `fava_router_outbox::OutboxRouter`, an indexer relay that answers kind-10002
  lookups and 20 write relays (key `i` writes to `w(i % 20)` and `w((i*7+3) % 20)`). The old
  outbox asymmetry (every relay re-sent on an add) came from `fava-routing` and
  `fava-subscriptions` re-routing on every change; covering makes that cost no bytes while the
  route keeps every key (relays A54, A45 below).

- A36. **A query field read through a plain snapshot (`fava::snapshot`) is the empty set.** The REPL
  shows filters through that function, so `$filter = { kinds: 1, authors: follows(..) }` displays
  `authors: []`, while a subscription on it reads the follows. Showing the nested query instead
  needs a `fava` function that describes a filter's `LiveQuery` fields: a REPL follow-up.

- A35. **A mapped set is written only when it differs from the last one written,** so a replacement
  with the same keys, or a republished list, wakes nobody (`fava_observations::mapped`).

- A34. **A started set's `live()` in a field keeps the scope it was started with,** like any `Live`.
  Inheriting is only for descriptions; this cannot be prevented without removing `Values for Live`.

- A33. `LiveQuery` (the user's word, 2026-08-12), `FieldValue`, `Part`, `Piece`, `Started`,
  `current`, `meet`, meeting point, `NestedQueries`, `Node`, `Filter::under`, `ValueSubscription`,
  `mapped` and `flat_map` are agent names. `without` and `intersect` are the user's (2026-11-04).

- A32. **The app's live `Filter` and `Values` belong to `fava`; `fava-observations` takes
  one-instant filters (2026-11-03).** A `Filter` field can now hold a query, and only `fava` can
  start one: it holds the settings, the session and `subscribe`. With `Filter` in
  `fava-observations`, that crate would have had to carry the operation's nested queries for `fava`
  (an opaque context, a downcast, a nested field kind, started-query handles and their close and
  stop lifecycle): assembly, `fava`'s job, not membership. `fava-observations` only used `Filter` to
  fold it to one-instant filters; `observe` takes a `Live<Vec<FilterSnapshot>>` and `query` takes
  `&[FilterSnapshot]`. No crate but `fava` and the REPL's three `snapshot` calls used `Filter` from
  there (`git grep -n "fava_observations::" -- crates examples ':!crates/fava-observations'`); every
  app, `fava-feed` and `fava-follows` already import `fava::Filter`. Its placement in
  `fava-observations` was an agent's, not the user's. The move removes coupling and adds no boundary.
  `snapshot(&Filter)` is `fava::snapshot`. `Values::into_live` became `Values::into_field`, which
  returns what a field holds: a list of parts, each a live set or a `LiveQuery` (A40).

  **The handle's specification (moved here from [fava-observations](observations.md) A17,
  2026-11-03; proposed 2026-11-02, built 2026-11-02 as [fava-scope](scope.md) build step 5).**
  The user asked for a marker in the filter, not a new door: "the goal was to have some
  kind of marker like authors: [$PEOPLE_I_FOLLOW] -- and $PEOPLE_I_FOLLOW would be a reactive value
  that recompiles the filter on changes" (2026-06-25, quoted in [Boundaries](boundaries.md));
  again `authors:[current-users-follows]` (2026-05-19), `fava.subscribe({ authors: [
  fava.session().currentPubkey() ] })` (2026-09-15), and on 2026-11-02 `{ kinds:[1], authors:
  follows }`, "why isn't the whole filter live?", "why not always a live value only?" and "later
  do filter.kinds([1, 30023]) and feed automatically becomes correct?".

  **`Filter` is a shared handle.** Each field holds a `Live` of its value. A setter takes `&self` and returns a clone of the handle, so
  building and a later change are the same call:

  ```rust
  let me = fava.default();
  let followed = follows(&me, me.account());            // Live<BTreeSet<PublicKey>>
  let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(followed);
  let feed = Feed::new([fava.subscribe(&filter)]);

  filter.kinds([1, 30023]);                             // the feed now holds both kinds
  filter.authors(follows(&me, [alice, bob]));           // rebinds: Alice's and Bob's follows
  filter.authors([carol]);                              // a plain value replaces the binding
  ```

  The user's `filter.kinds([1, 30023])` compiles as written: a kind is a `u16`
  ([fava-primitives](primitives.md) A21). The user's `fava.subscribe(filter)` takes `&filter`: by
  value it moves the handle, and the later `filter.kinds(..)` does not compile.

  A setter replaces its field: a plain value becomes a `Live` that never changes, a `Live` binds
  the field to it, and either replaces what the field held, an earlier binding included. There is
  one setter per field: `ids`, `authors`, `kinds`, `events` (`#e`), `pubkeys` (`#p`), `hashtags`
  (`#t`), `identifier` (`#d`), `coordinates` (`#a`), `custom_tags(letter, ..)`, `since`, `until`,
  `limit`. `events` and `custom_tags(e, ..)` write the same field. The singular setters (`kind`,
  `author`, `id`, `event`, `pubkey`, `hashtag`, `coordinate`, `custom_tag`) are not on the
  handle: `kinds(KIND_TEXT_NOTE)` already takes one value, so a singular would be a second way to
  set the same field.

  Set fields take one input trait, `Values<V>` (owned by `fava`), which
  `fava-follows`' `follows` takes too ([Protocols](protocols.md) A28). A plain
  `impl Into<Live<A>>` does not work: for a `Live<BTreeSet<PublicKey>>` argument both
  `From<T> for T` and `fava-live`'s `From<T> for Live<T>` apply, and rustc stops with E0283
  (reproduced by an earlier review, with `Live<Option<PublicKey>>` failing the same way; `[alice]`,
  `vec![..]` and concrete types such as `u16` compile). The trait is implemented for `Live<A>`
  where `&A` iterates the field's values, and for `V`, `Option<V>`, `[V; N]`, `Vec<V>` and
  `BTreeSet<V>` by concrete impls. A blanket impl over `IntoIterator` would overlap with the impl
  for `Live`, a foreign type, and be refused (E0119). String fields also take `&str`;
  `coordinates` takes owned `Coordinate`s, because a `Live` cannot hold a borrow. `since`, `until`
  and `limit` take `impl Into<Live<T>>`, where `T` is concrete and so not ambiguous. These must
  compile, kept as a compile test: `.authors([alice])`, `.authors(keys_vec)`,
  `.authors(followed)`, `.authors(scope.account())` (a `Live<Option<PublicKey>>`),
  `.kinds(1)`, `.kinds([1, 30023])`, `.kinds(vec![1])`, `.kinds((1, live_kinds))` (A40),
  `.kinds(chosen_kind)`, `.since(Timestamp::now())`, `.limit(50)`, `.hashtags("nostr")`, and a
  setter call as a statement on a kept `filter`. An empty set needs no rule here: it matches
  nothing ([fava-primitives](primitives.md) A19). No `search` setter: there is no `search` field
  ([fava-primitives](primitives.md) A12) because the user had NIP-50 search removed on 2026-09-15
  ("it's too early to support that").

  The handle keeps its fields as a `Value<Vec<Live<Field>>>`, one entry per field set, behind a
  lock that serializes setters. Its current filter is that list read with `fava-live`'s `all()`
  (which follows the entries the list holds now, so replacing an entry rebinds with no new
  mechanism) and folded into a `FilterSnapshot` ([fava-primitives](primitives.md) A20) by the
  snapshot's own setters, so a field means what it means there and no filter logic is written
  twice. Clones share: `filter.clone()` and `&filter` are the same filter, as with `fava-live`'s
  `Value`. Not built, because nobody asked: a copy that changes on its own, and a setter that
  removes a field's constraint.

  **One input.** `subscribe`, `SubscribeBuilder::with_filters` and `query` (which reads the
  current value once) take `impl Into<Vec<Filter>>`: a `Filter`, a `&Filter`, `[Filter; N]` or a
  `Vec<Filter>` (A18). An observation folds them into one `Live<Vec<FilterSnapshot>>` that keeps
  the view, not the handle: when the app drops every clone of a filter, its field list closes,
  and a filter whose fields are all plain values reads as closed.

  *As built.* `Values<V>` is implemented for the single value of `PublicKey`, `EventId`, `u16`,
  `Coordinate` and `String` by a macro (a blanket `impl<V> Values<V> for V` is the E0119 overlap
  described above), and generically for `Option<V>` and `BTreeSet<V>`, and for `[T; N]`, `Vec<T>` and
  tuples of any `T: Values<V>` (A40).
  `identifier` writes the `d` tag through `FilterSnapshot::custom_tags`, because the snapshot's
  `identifier` takes one value and the setter takes a set. (Before A18 was built, `fava-feed`'s
  heads and pages read live lists of `FilterSnapshot`s through `FilterInput::live`; now a head
  rides the caller's `Filter` and a page is a fixed list of `Filter`s, fava-feed A21.)

- A31. **A filter field takes a `LiveQuery`: another subscription's result, mapped to values,
  run by the subscription that holds the field (2026-11-03, the user's two messages above).**
  `SubscribeBuilder::flat_map(f)` gives a `LiveQuery<V>`: an unstarted subscription plus a mapping
  from an event to values, `f` running once per selected event, a value staying while one selected
  event gives it. `LiveQuery::without(other)` and `LiveQuery::intersect(other)` give a `LiveQuery`
  of two (A40).
  A `LiveQuery` goes into any filter field through `Values`, alone or in a list of parts (A40);
  `LiveQuery::start()` gives a `ValueSubscription` to read the set itself, with `live()`,
  `requests()`, `close()` and `stop()`. Reading of the user's two messages (an agent's, moved here
  from the ledger): a subscription's filter field takes another subscription's result, mapped to
  values and kept live (here the `p` tags of the logged-in key's kind 3); the mechanism belongs to
  the primitive level, and `fava-follows` is only a nicer DSL over it. The user's idea of a query
  feeding another was open on 2026-08-12 and is settled in direction by the 2026-11-03 messages.
  The user's example:

  ```rust
  let notes = fava
      .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(
          fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(fava.current_pubkey()))
              .flat_map(public_keys),
      ))
      .start();
  ```

  With the DSL: `.authors(follows(&fava, fava.current_pubkey()))`. Nothing is special to kind 3
  ("obviously there's nothing SPECIAL about the kind:3, all this functionality must be provided by
  the underlying primitives", 2026-08-12), so the tests of nesting, inheritance, combination and
  teardown run over a kind-10000 list in `fava`, and `fava-follows` tests only that `follows` reads
  kind 3 through `followed_keys`. The mapping is a Rust closure: fava2 has no FFI.

  The subscription that holds the field starts the query when it starts, under its own settings
  (A38), once per operation (A42). The one `NestedQueries` of an operation is shared by every
  `Subscription` handle of it, the ones `on_eose`, `on_closed` and `on_skipped` receive included:
  `close()` releases the relay demand of every nested query, and of one a rebound field starts later
  (it starts closed); `stop()` stops every nested query. `Fava::query(..).get()` reads nested fields
  once, with its `only_on_relays`, `use_relays(false)` and no relay work, then stops them.
  Changing the logged-in account refilters the inner query, which moves the set, which refilters
  the outer and recomputes its demand; each level lags the one before it, which the user accepted
  ("downstream can briefly lag"). Where two inputs meet, the read waits for both to be current (A43).

- A30. **`fava`'s reads take only `Filter`s (decided 2026-11-03 on the user's words above; built
  2026-11-03).** The signatures:

  ```rust
  impl Fava {
      pub fn subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder;
      pub fn query(&self, filters: impl Into<Vec<Filter>>) -> QueryBuilder;
  }
  impl SubscribeBuilder {
      pub fn with_filters(self, filters: impl Into<Vec<Filter>>) -> Self;
      pub fn filters(&self) -> &[Filter];
  }
  ```

  An app passes a `Filter`, a `&Filter`, an array or a `Vec` of them. The builder keeps the
  handles; `filters()` replaces `filter_input()` and gives them back, as given. `FilterInput` is
  deleted ([fava-observations](observations.md) A18), so `fava` exports `Filter` and `Values`
  and no other filter type. `FilterSnapshot` stays unexported; `RelayRequest`, which `fava`
  re-exports, still carries the one-instant filters a relay was sent.

- A29. **Replaced by [fava-scope](scope.md) A28's `Fava::current_pubkey()`, with no handles
  left (2026-11-02, proposed; `current_pubkey()` built 2026-11-02 as fava-scope build step 8).**
  It is a `Value<Option<PublicKey>>` beside the logged-in `Value<Option<Session>>`, both set under
  `apply_lock` by `log_in`/`log_out`; the key is set only when it changes, so a repeated log-in of
  the same key wakes nothing. The text below is the previous revision.
  **The live current account is the handle's (proposed 2026-11-02, awaiting the user;
  revised by [fava-scope](scope.md) A28).** `Scoped::account()` returns
  `Live<Option<PublicKey>>`. A handle that names no account follows the logged-in one
  (`log_in`/`log_out`); one made with `with_account` returns that account fixed. This is the user's own `follows(&scope, scope.current_account)`, so there is no
  separate `Fava::current_account()`, and a protocol crate still has no current-account input of
  its own (Protocols A2). An earlier draft put the live account on `Fava` and rejected it on
  `Scoped`, because a `Scoped` was a snapshot; fava-scope A28 replaces that snapshot rule.
  How it behaves, read from the code:
  - `defaults` is one `Value<ResolvedScope>` per `Fava` (lib.rs:30). Only `apply` writes it, under
    `apply_lock` (lib.rs:102–114).
  - `apply` merges: each `Scope` setting is `Inherit`, `Set` or `Clear` (fava-scope
    lib.rs:241–256), so `apply(Scope::new())` changes nothing.
  - The account is one slot, `Setting<Account>`, where `Account` is a signer or a bare key
    ([fava-scope](scope.md)). `with_signer` and `with_account` both write it, so the last call
    wins and a scope never holds both. `ResolvedScope::account()` is the signer's public key or the
    bare key (fava-scope lib.rs:271).
  - On master, sign-out is `fava.apply(Scope::new().clear_account())` (under fava-scope A28 it
    becomes `fava.log_out()`). `Scope::root()` also works and resets
    relays too. A following handle's `account()` then reads `None`, `follows` gets no authors and
    opens no REQ.
  - It wakes on every `apply`, relay-only ones included: `Value::set` does not compare values, and
    a derived view wakes whenever its input does (fava-live README). The cost stops at
    `fava-observations`: a refilter with equal, delivered filters returns at once, with no cache
    read and no wake ([fava-observations](observations.md) A20), so `fava-subscriptions` sends
    nothing. Under the identity
    split of fava-scope A28 the logged-in account is its own value, and relay-only changes no
    longer wake it.
  - Each `Fava` has its own defaults, and so its own current account.
  A subscription keeps the scope it started with; on a switch, only its live filter moves. That
  is all the user asked: "queries get automatically recompiled when the account switches if it's
  using a $currentPubkey reactive in the filter". No read uses the scope's account today:
  fava-subscriptions never reads it (searched `.account()` and `.signer()` in its `src`: no hit),
  and fava-relay does not answer `AUTH` (wire.rs decodes it to `None`).

- A28. **`fava` re-exports `EventBuilderExt` (2026-11-02; renamed 2026-12-04).** Plain
  `EventBuilder` calls work without any trait import; `pub use fava_event_builder::EventBuilderExt`
  lets apps write `use fava::EventBuilderExt;` when calling event-builder methods on wrapper types
  ([fava-event-builder](event-builder.md) A22, A24).
- A27. **The subscribe builder is clonable, readable and accumulates hooks (2026-11-02, the
  user's "couldn't it just take subscriptions? like Feed::new([ fava.subscribe(<filter>),
  fava.scoped(....).subscribe(<filter>) ])"; implemented).** [fava-feed](feed.md) takes unstarted
  builders and starts subscriptions of its own from them (feed.md A1, A15, A16).
  - `SubscribeBuilder` is `Clone`.
  - It exposes what a reader of builders needs and no more: `filters()` reads the filters (A30);
    `with_filters(filters)` returns the same description reading other filters, and
    `scoped(scope)` the same description with `scope` layered over its handle's scope (as
    `Scoped::scoped` layers one, A26), callbacks and settings kept; `without_accepted_staleness()`
    clears the staleness a caller set. `groupable` is already settable. Reading the handle itself
    or swapping in an unrelated one is not offered: the feed only narrows a builder's relays.
  - A callback set again does not replace the earlier one: `.on_change(a).on_change(b)` runs both,
    in the order set, for every subscriber of `on_change`, `on_event_seen`, `on_eose`, `on_closed`
    and `on_skipped`.
  - A reader that clones a builder to start several subscriptions from it runs the builder's
    hooks for each: they receive the subscription that made the call as their `&Subscription`.

  ```rust
  let sub = scoped.subscribe(filter)
      .on_event_seen(|event, relay| { })   // runs first
      .on_event_seen(|event, relay| { })   // and this one
      .start();
  ```

- A26. **A handle layers a scope over itself (2026-10-30 agent API choice).**
  `Scoped::scoped(scope)` returns a handle whose operations use `scope` applied over the handle's own
  scope, as `Fava::scoped` applies one over the defaults. [fava-feed](feed.md) needs it to pin a
  page to one relay while keeping the source's signer and account. It adds no operation: the new
  handle runs the same `query` and `subscribe`.

- A25. **Accepted staleness (2026-10-29, user's "second method"; form changed by A23, builder wiring
  changed by A56).**
  `SubscribeBuilder::accepted_staleness(d)` sets what `SubscribeInput::accepted_staleness` carries.
  `FavaBuilder::recent_check_capacity(n)` sets the recent-check LRU size (default 100,000) before
  routers are built, so every `Fava` clone and router shares it (A56). What
  staleness does is `fava-subscriptions`' ([fava-subscriptions](subscriptions.md) A38–A43, A41).

- A24. **Closing and stopping a held subscription (2026-10-28; implemented).**
  `Subscription::close(&self)` forwards `RelayRequests::close()` ([fava-subscriptions](subscriptions.md)
  A36): the REQs are released, hooks still queued are not called, `requests()` reads empty and
  closed, and the observation keeps delivering matching events that reach the event cache by other means (a
  publish, another subscription). `Subscription::stop(&self)` closes the relay demand the same
  way and the fava-observations `Observation` (`Observation::close()`), so its callback is
  given no further change. Both are idempotent: `stop()` after `close()` ends the observation,
  `close()` after `stop()` does nothing.

  ```rust
  let sub = fava.default().subscribe(filter).on_change(on_change).start();
  let requests = sub.requests();  // a widget keeps this
  sub.close();                    // REQs released now, events from the cache still arrive
  sub.stop();                     // events stop too
  ```

  `requests()` keeps the subscription owner on a derived value, so whoever holds it keeps the
  observation alive until dropping it, after `close()` as before it. Dropping the last holder
  still ends everything (A20). Each owner keeps its own part: demand in
  fava-subscriptions, the observation in fava-observations; fava only calls both.

- A23. **The subscribe builder (2026-11-02, the user's ".start() determines …"; implemented).**
  `Scoped::subscribe(filters)` returns a `#[must_use]` `SubscribeBuilder`; nothing takes
  effect until `.start()`, which returns the `Subscription`. `fava` owns the builder, and
  `FavaSubscriptions::subscribe` takes one plain `SubscribeInput` ([fava-subscriptions](subscriptions.md)
  A41). It replaces `subscribe(filter, on_change)`, both `subscribe_with_options` and
  `SubscribeOptions`, and removes `Subscription::eose()` and `Eose`.

  ```rust
  let sub = scoped.subscribe(filter)
      .on_change(|change| { })               // optional
      .on_event_seen(|event: &Arc<Event>, relay| { }) // each verified, kept event on its requests (relays A50)
      .on_eose(|sub, relay| { })
      .on_closed(|sub, relay, message| { })
      .on_skipped(|sub, relay| { })          // not asked: a recent check covers it; may repeat
      .accepted_staleness(hour)
      .groupable(true)                       // false: requests of their own, joined by none
      .close_on_eose()                       // each relay's request ends at its EOSE (A54)
      .start();                              // Subscription: requests(), close(), stop()
  ```

  The hooks, their order and their lifetime are fava-subscriptions' (A45, A46 there). The worker
  that runs them is a plain thread, so `start()` captures the current Tokio runtime handle, if
  any, and enters it around every callback, `on_change` included: a callback can call
  `Scoped::subscribe`, which spawns tasks. `start()` builds the `Subscription` before any request
  opens, and the hooks receive a handle of it. `groupable(false)` is for a reader that needs its
  own answer per request, such as [fava-feed](feed.md) (A3 there).

- A22 note (2026-11-02, proposed): under [fava-scope](scope.md) A28 a handle that names no account
  reads it when each operation starts, so `account()` and a later `sign` can name different
  accounts across a switch. Nothing signs as the wrong one: `sign` replaces the draft's author
  with the signer's (lib.rs:194–203), and an unsigned publish whose author is the old account fails
  with `SignerMismatch` (fava-publications lib.rs:482–490).
- A22. **A handle reads its own account (2026-10-27 agent API choice).** `Scoped::account()`
  returns `Option<PublicKey>`, forwarding `ResolvedScope::account()` ([fava-scope](scope.md)) for
  the snapshot that handle signs and publishes with. An app that finalizes a draft for the
  default scope's account reads it from the same handle it then signs with
  ([e2e-apps](e2e-apps.md) A73), so the two cannot disagree if the defaults change in between.
  Rejected: an app-side copy of the default account (a second owner). It reads the scope's
  signer. This entry first also rejected `Scoped::sign(EventBuilder)` (it makes
  `fava-event-builder` a normal dependency of `fava` and cannot return the finalized event for
  storing before the await); changed 2026-10-28 by the user's wish that the signer accept an event
  builder and the permission "that's fine signer.sign(event) can wipe those fields"
  ([fava-signer](signer.md) A10): `Scoped::sign(draft)` takes an `EventBuilder`, `Event` or
  `&Event`, and `fava` depends on `fava-event-builder`. Changed 2026-11-02 by the user: asked
  to add `Scoped::signer()` (`Option<&Arc<dyn Signer>>`, forwarding `ResolvedScope::signer()`) so
  crates such as `fava-follows` reach the signer's `nip04()` and `nip44()` parts
  ([fava-signer](signer.md) A11 to A14), the user said "sure, and Scoped::account() should
  probably go away?". Then a read-only scope gained an account without a signer
  ([fava-scope](scope.md) A27), so `Scoped::account()` is no longer the signer's public key; the
  user answered "sure" to keeping it. `signer()` was added and `account()` stays.

- A21. **Publication progress forwarding (2026-10-24 agent API choice; implemented 2026-10-25).**
  `Scoped::publication(id)` forwards `Option<Live<PublicationState>>` from fava-publications
  unchanged, replacing the copied record getter. `Scoped::stop_publication(id)` directly
  forwards `FavaPublications::stop(id)`. Progress fields, runtime signing errors and durable
  terminality remain owned by fava-publications (A39 there); the facade maintains no progress
  copy or interpretation.

- A20. **Subscription callback (2026-10-22 agent API decision).**
  `Scoped::subscribe(filters).on_change(f).start()` (A23) forwards the
  creation-time observation callback unchanged. The returned `Subscription` retains the observation and network demand. Event
  collections, ordering and current-list snapshots belong to consumers that need them, not to
  this facade. Query remains a one-shot event list. Subscription request/progress handles remain
  independent of event delivery.

- A19. **Scoped query wiring (2026-10-20), updated 2026-10-21.** fava installs the supplied cache
  once in `FavaEvents::new`, then creates `FavaObservations::new(events)`, which
  reads `FavaEvents::query(filters)` itself (2026-10-22; [Observations](observations.md) A5).
  fava-events returns the cache's coherent timestamp-free events ([fava-events](events.md) A48);
  fava-observations retains scoped admission and membership. fava owns only this wiring.

- A18. **Event-flow assembly (2026-10-17).** fava requires the supplied event cache, assembles
  fava-events, fava-observations, fava-subscriptions, fava-publications and fava-routing, and injects their
  callbacks without a forwarding queue. Scoped reads delegate to fava-observations, publishing to
  fava-publications and signing to the scope's signer. Reverse callbacks do not create owning cycles. This
  replaces A10/A16's drain, optional cache and read delegation to fava-events. A1/A2 remain historical
  descriptions of replaced constructor proposals; the current constructor keeps direct inputs.
  fava-events owns the quick handoff and targeted metadata (fava-events A40/A44); fava owns
  no forwarding queue and no Nostr interpretation.

- A1. **Replaced assembly assumption (2026-10-14).** This previously prescribed one
  `Stores { event_cache, publication_store }` value. The user's 2026-09-07 `.stores(...)` sketch
  remains in Requested with its explicit "just wild ideas" qualification; `Stores { .. }` was an
  agent spelling, not a settled public type. Current assembly is
  `Fava::new(publication_store, event_cache, transport, signers)`, where `event_cache` is
  `Option<Arc<dyn EventCache>>` (A16). fava builds fava-events, fava-routing, fava-publications,
  relay runtimes and fava-subscriptions from those direct inputs.
- A2. **Replaced assembly assumption (2026-10-14).** This previously prescribed
  `Fava::builder(stores)` and follow-up configuration methods. The direct constructor in A1 and
  A16 replaces that builder; there is no `Stores` wrapper or compatibility constructor. The
  user's policy-chain sketch remains historical Requested context, not a current builder API.
- A3. **Superseded by A49 (2026-11-04).** It had an app install routers once after `Fava::new(..)`
  through `fava.routing().install(..)`. `Fava::new` now takes the prepared routers and installs
  them; a router is still built with the ordinary `Fava` an app uses.
- A4. `FavaBuilder::auth_policies(...)` accepts an ordered list of `PreparedAuthPolicy` values
  (default empty `[]`, which declines every NIP-42 challenge). Under A58, `PreparedAuthPolicy::new`
  receives `&AuthContext` (`events()`, `observations()`, `session()` as read-only
  `Live<Option<Session>>`), and `FavaBuilder::build()` evaluates the policies and passes them into
  `FavaRelayPoolsBuilder::auth_policies(...)` at pool build time — before `FavaSubscriptions`,
  routers, `FavaRouting`, and `publications.start_delivery()` are created (removing
  `FavaRelayPools::install_auth_policies` and `AcceptUserRelays`'s `Weak<Inner>`, A58, relays
  A66). `fava` ships `AuthContext`, `PreparedAuthPolicy`, and `AcceptUserRelays` (auto-authenticating
  to relays listed in the logged-in account's NIP-65 kind `10002` list queried via `FavaObservations`,
  resolving the signer solely from `AuthContext::session()` and holding `observations` and `session`
  directly with no reference cycle) and re-exports `Decline`
  and `fava-relay`'s authentication types (`AuthenticationPolicy`, `AuthenticationChallenge`,
  `AuthenticationDecision`, `AuthenticationDecisionFuture`, `RelayAuthState`). There
  is no `AuthenticationSigner` adapter in `fava`: `fava-relay` signs kind `22242` `AUTH` events
  directly through `fava-signer` ([Authentication](authentication.md) A19).
- A5. `Fava` is `Clone`; every clone shares the same owners and the same defaults. `Fava` has no
  drop behaviour of its own.
- A6. `Fava` holds no registry of signers. Changed and built 2026-11-02
  ([fava-scope](scope.md) build step 8): the logged-in session is the default, and
  `fava.log_in(signer)` is the one way to tell fava which signer to use by default; switching it is
  the same call. `fava.log_in(bob_public_key)` makes the whole app read as Bob with no signer, and
  `fava.log_out()` clears it. `apply(scope)` ignores a session in its scope. `Fava::current_pubkey()`
  returns `Live<Option<PublicKey>>`, so values that follow the logged-in key (an author set mapped
  from it) see a switch; `Fava::defaults()` keeps the relay settings, its session always none. Which
  sessions the app knows and offers, and how it persists them, is app state
  ([fava-signer](signer.md) A4).
- A7. `Fava::new` takes no `signers` (changed and built 2026-11-02, fava-scope build step 8).
  `log_in(Session::Signer(s))` binds `s` to the unsigned, unfinished publications restored from the
  publication store whose author is `s.public_key()`, and resumes them
  ([fava-publications](publications.md) A40). A restored publication with no signer bound sits with
  `SignError::SignerUnavailable(pubkey)`. The app restores its signers, an offline remote signer
  included, and logs one in.
- A8. `Fava::subscribe(filters)` and `Fava::publish(event)` are `self.default().subscribe(..)`
  and `self.default().publish(..)` and only forward; the logic lives on the handle (2026-11-02).
  `Fava` exposes no direct `sign`, `query` or `watch`: an app performs those through a handle made
  from an explicit scope or `fava.default()`, which returns the currently configured scope's
  handle. Further convenience methods remain out until the user asks.
- A9. `Scoped::publication(id)` returns the live state of a retained publication (A21).
  `Fava::pool()` returns the shared `FavaRelayPools`
  owner; its `relay(url)` returns the managed `Relay` for that URL. A locally constructed
  event reaches the normal event flow through its producing handle, not a direct fava admission
  method.
- A10. `Fava::new` builds fava-publications and fava-subscriptions with fava-routing and closures that retrieve
  the existing managed `Relay` for a URL. There is no relay pool
  or `build()`/install step. `fava` assembles the ordinary full-record drain into fava-events without
  domain interpretation.
- A11. `fava` re-exports the owner types an app names in ordinary calls, so an app can import
  them from `fava`.
- A12. `Fava` and `FavaHandle` are not generic. fava-publications holds its store as a trait object,
  as fava-events does.
- A13. Router crates sit under `crates/routers/<router>` (`crates/routers/outbox`); event cache
  adapters sit under `crates/event-store/<backend>` (`crates/event-store/sqlite`, package
  `fava-event-store-sqlite`), with the trait crate `crates/fava-event-store` top-level, on "event
  cache adapters should follow the same layout" (2026-11-06,
  [EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)). The publication store adapter sits at
  `crates/publications-store/json` (package `fava-publications-store-json`) and
  `crates/publications-store/memory` (package `fava-publications-store-memory`,
  [publications](publications.md) A44), with the trait crate
  `crates/fava-publications` top-level, on "yes, fucking move it" (2026-11-06,
  [EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)). Routers: [routing](routing.md) A32.
- A14. **Resolved (2026-12-03).** `fava` remains the client-only entry point and assembly facade
  with zero server dependencies or server boilerplate. Relay builders compose `fava-relay-server`
  directly over `fava-primitives`, `fava-event-model`, and `fava-event-store` without `fava`
  ([Product](product.md) A12, [Boundaries](boundaries.md) A12). Following the same 2026-12-03
  storage-read ruling, `fava` re-exports `CacheError` and `QueryBuilder::get` returns `Result` so
  one-shot local queries surface read errors instead of silent empty results, while live
  `subscribe` / `observe` remains infallible (degrading gracefully to empty backfill on cache read
  error).
- A15. **Proposed direction, not an approved API (Pad r33, reconsidered 2026-10-12).** fava-events may
  know about and coordinate with an optional cache, and may centrally decide whether an incoming
  event is useful without making source handling product-visible. This does not approve r33's two
  independent semantic reducers, a Feed framework, a delivery channel, or an API signature.
- A16. **Optional cache assembly decision (2026-10-14).** `Fava::new(publication_store,
  event_cache, transport, signers)` receives `Option<Arc<dyn EventCache>>` and passes it unchanged to
  `FavaEvents::new`. `FavaEvents` alone selects that cache for reads and submits its already-selected
  updates for asynchronous persistence. `Fava` neither
  selects cache data nor supplies a separate read-only assembly: all reads use the ordinary
  `Scoped` handle. A scope with cache off excludes only cache reads; it does not suppress the
  cache's automatic writes. The cache boundary is the existing `fava_event_store::EventCache`,
  which `EventStore<B>` implements; no wrapper or parallel store trait exists.
  `Fava` explicitly starts fava-events, fava-routing, fava-publications and the internal full-record
  drain. It gives fava-publications the app's signers, fava-routing, relay constructor and that drain's
  ordinary `EventWithRelays` sender. Apps take operation handles only through `fava.scoped(scope)` or
  `fava.default()`; each handle carries a resolved scope to its owner: signing to the scope's signer,
  publishing to fava-publications, and reads/subscriptions to fava-events. The read handles pass that
  scope's cache choice and admitted-relay projection directly to fava-events; fava adds no selection or
  admission rule. Scoped subscription demand and fava-publications delivery acquire a relay with the
  retained scope account. `Fava::pool()` exposes the same fava-relay-pools owner, which keys
  relay identity by URL and that account.
- A17. **Direct publication access (2026-10-14, live forwarding in A21).**
  `Scoped::publication(id)` directly exposes fava-publications-owned state. The facade does not
  retain or reconstruct a second publication view.

## Design

Generic lazy composition and its ownership are specified in A55 and
[Reactive simple-group composition](../notes/simple-group-composition.md). Each fixed-relay child
is a separate native operation; adding/removing children changes graph membership without
changing a handle's explicit relay settings. Captured upstream queries retain the parent discovery
context, including when referenced by a later child with exclusive relays.
Independent roots and explicit-setting sibling namespaces remain isolated; query identity is
shared within its lexical operation context, never through a global first-started-scope table.

`fava` gives the app one entry point to every owner. It builds the owners it needs, connects
them once, and then passes each call to the owner that answers it. It holds no domain state: its
only state of its own is the logged-in session and optional encryption store. It depends on no
router crate and no protocol crate; `fava-router-outbox`, `fava-router-hints`, `fava-follows`, and
`fava-simple-groups` depend on `fava`. Routers receive `&RouterContext` (not `&Fava`), reusing
`fava-events`, `fava-observations`, `fava-relay-pools`, the live session, and `fava`'s unrouted
`SubscribeBuilder` without being able to invoke routing or form an ownership cycle (A58,
[fava-routing](routing.md) A39).

### Building

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::Arc;

    use fava::Fava;
    use fava_event_store::{EventCache, EventStore};
    use fava_event_store_sqlite::SqliteStoreBackend;
    use fava_publications_store_json::JsonPublicationStore;
    use fava_transport_websocket::WebSocketTransport;

    let event_cache: Arc<dyn EventCache> = Arc::new(EventStore::new(
        SqliteStoreBackend::open("events.sqlite")?,
    ));
    let _fava = Fava::builder(
        JsonPublicationStore::new("publications"),
        event_cache,
        FavaRelayPools::builder(Arc::new(WebSocketTransport::new())),
    )
    .build()?;
    Ok(())
}
```

The app supplies its required cache and publication store at assembly (A18, A56). `FavaBuilder::build`
builds `fava-events`, `fava-observations`, `fava-routing`, `fava-publications` and `fava-subscriptions`. It connects `fava-relay`
and `fava-publications` to `fava-events`' nonblocking handoff; its callback invocation is synchronous, but
`fava-events` processes the record on its own worker before sending resolved changes to `fava-observations`.
Observation
queries pass through `fava-events` to its fixed shared cache.
Construction assembles owners strictly bottom-up in an acyclic DAG (A58, A56, A4,
[fava-publications](publications.md) A44): it opens `fava-publications` silently, creates
`fava-events`, `fava-observations`, and the session values, attaches publication event/stop/intention
callbacks, restores unfinished publication events and waits for `input.settled`, builds
`AuthContext` and evaluates `FavaBuilder::auth_policies(...)` (`PreparedAuthPolicy`, including
shipped `AcceptUserRelays` and `Decline`), completes `fava-relay-pools` with those auth policies
via `FavaRelayPoolsBuilder::auth_policies(...)`, builds `fava-subscriptions` with any configured
`recent_check_capacity` (and no `FavaRouting`), builds `RouterContext` and evaluates
`FavaBuilder::routers(...)` in list order, creates and installs `fava-routing`, starts publication
delivery (`publications.start_delivery`), and wraps the owners and immutable `encryption_store` in
`Fava`. `fava` applies no event interpretation. `fava-relay-pools` pools single-socket `Relay`
instances per canonical URL through `fava.pool().relay(url, account)`; each `Relay` owns its own
socket, connection work, and NIP-42 `AUTH` execution, staying unattributed until authenticated in
place ([Authentication](authentication.md) A11–A19). What a policy decides is in
[Authentication](authentication.md).

`fava-events` owns its processing worker and targeted cache metadata. The facade installs owner
dependencies and forwards the observation callback (A20).

The app lists its routers in `FavaBuilder::routers` (A56, A58). Each `PreparedRouter` receives
`&RouterContext`, exposing `events()`, `observations()`, `pool()`, `session()`, and unrouted
`subscribe(...)` reusing `fava`'s `SubscribeBuilder` with `routing: None`
([fava-routing](routing.md) A39).

### Using

`Fava` is cloneable; clones share everything (A5).

- Operations (as built by [fava-scope](scope.md) A28, step 10; the assumptions below that speak of
  `Scoped`, `scoped`, `default`, `apply` and `defaults` are history): `sign`, `publish`, `query` and
  `subscribe` are on `Fava` itself. `subscribe`, `publish` and `query` return builders whose relay
  settings are chained on them (`on_relays`, `only_on_relays`, `use_relays`, `with_session`;
  `query` has only `only_on_relays`) and resolve when they start. `publish` takes an event
  builder, which its `start` finalizes as the resolved session, or an event, published as it is
  ([fava-publications](publications.md) A43). `Fava::sign(draft)` runs
  `Signer::sign` on the logged-in session's signer; nobody logged in, or a read-only session,
  fails with `NoSigner` ([fava-signer](signer.md)).
- Session: `log_in`, `log_out` and `current_pubkey()` (fava-scope A28).
- Publication progress: `publication(id)` reads the live state and `stop_publication(id)` cancels
  delivery ([fava-publications](publications.md), A21).
- Context: there are no app-wide relay settings and no handle; relays an app always wants are an
  `AppRouter` router listed in `FavaBuilder::routers`; `router::<R>()` returns that installed router as an
  `Option` handle (routing A31, A34), so the app keeps none. Other convenience methods remain out until the user
  asks.
- Relays: `pool()` returns the shared `fava-relay-pools` owner. Its `relay(url, account)` returns a
  managed single-socket `Relay` for that URL; its own operations (REQ, send, NIP-11, authentication
  state, `check_connection`) stay on that `Relay` ([fava-relay and fava-relay-pools](relays.md)).
  `check_connections()` (and UniFFI `checkConnections()`) delegates to `pool().check_connections()`
  for app wake/connectivity hooks (A59).

`fava` re-exports the scope types (`Scope`, `ResolvedScope`), the router and NIP-42 authentication
assembly types (`RouterContext`, `PreparedRouter`, `AuthContext`, `PreparedAuthPolicy`,
`AcceptUserRelays`, `Decline`, `AuthenticationPolicy`, `AuthenticationChallenge`,
`AuthenticationDecision`, `AuthenticationDecisionFuture`, `RelayAuthState`), and the
subscription types (`Subscription`, `SubscribeBuilder`, `Filter` and `Values`, which `fava`
defines (A32; the handle's behaviour is in A32; no other
filter type, A30), `LiveQuery`, `ValueSubscription`, `RelayRequest`, and
`ReqState`, the state a `RelayRequest::progress` reports) used by normal scoped operations (A11,
A25), so a reader of a subscription's requests, such as `fava-feed`, needs no `fava-relay`
dependency. A `RelayRequest::relay` is the `Relay` connection holding that REQ
([fava-subscriptions](subscriptions.md) A37).

### Nested queries

A filter field takes a `LiveQuery` (A31): `fava.subscribe(..).flat_map(f)` is a subscription whose
events are mapped to values, a field takes a list of them (A40), `LiveQuery::without` and
`LiveQuery::intersect` combine two, and `follows` of
[fava-follows](protocols.md) is `fava.subscribe(kind 3 by authors).flat_map(followed_keys)`.

```rust
let notes = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(follows(&fava, fava.current_pubkey())))
    .only_on_relays([relay])   // the follow lists are asked on `relay` too (A38)
    .start();

let visible = follows(&fava, me).without(mutes(&fava, me));   // A40, A43
let me_and_friends = Filter::new().authors((fava.current_pubkey(), follows(&fava, me)));   // A40
let following = follows(&fava, me).start();   // `following.live()` is the set, for a screen

let reposted = fava
    .subscribe(Filter::new().kinds(6).authors(follows(&fava, me)))
    .flat_map(event_ids)            // a mapping function of fava-primitives (A48)
    .sorted(By::Count)              // A47
    .start();
for (id, seen) in reposted.live().snapshot().iter() { /* seen.events, seen.newest, seen.oldest */ }
let feed = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).ids(reposted.set())).start();
```

`fava` owns it: `Filter`, `Values`, `LiveQuery`, `ValueSubscription` and the per-operation
`NestedQueries` (A32). `fava-observations` owns the fold, `mapped`, and takes one-instant filters
([fava-observations](observations.md) A19).
