# Swift bindings

How a Swift app uses fava2: each app-facing crate projects its own public API through UniFFI, a
Rust command packages an app's chosen crates as one Swift package, and an iOS app in `examples/`
proves it with real relays and real signed events. The pipeline exists, and `fava`, the backends it
is built from, the local signer, `fava-primitives`, `fava-nip19`, `fava-feed` (with `FeedRows`),
`fava-profile` and `fava-follows`, and the `@Held` and `@Live` wrappers, are projected (build steps
2 to 4); the app runs in the simulator with its behavior test (steps 5 and 6, A25); the scroll
gate and the follow button are not built (Build order, [Product](product.md) A1).

## Requested

### The request

> make the swift bindings using ffi or uniffi or whatever is called, use digdig to read my preferences in terms of behavior of how I expected nmp / fava to behave in terms of makign iOS apps that are powered by it. Design, architect, no hacks, no bullshit, and make an ios app that showcases that things work

> ensure we don't end up repeating mistakes done in previous attempts of building this stuff -- ensure we don't end up with a ton of duplicated code that was supposed to be in rust to be duplicated in swift, and that performance is correct, etc, etc

2026-11-06, Claude Code session (exact id and UTC times unavailable). This greenlights native
code, which the 2026-08-19 15:05 message below held back ("Until I greenlight this"). The quotes
that follow were found with digdig in the NMP and fava v1 sessions, as the request asks; they are
about predecessor code, and each says how it carries.

> build and run and debug an iphone app that proves this works, run it in the simulator, test it, interact with it via nak. Provision a test relay in like my kind2 server for example. No excuses. $impeccable
>
> I want a full report of everthing that was tested, results of the test, etc.

2026-11-24, current Codex conversation (session identifier unavailable). This follows the
discussion of a SwiftUI app using `fava-simple-groups` to read and publish in a single NIP-29 group.

### Before fava2: what the user said about NMP's Swift side

**Binding technology.** Later statements hold.

> is using JSON as the communication from rust to frontend the right transport? doesn't the encoding/decoding hurt? why not binary?

2026-05-26 07:55, Codex session `019e6347-438f-7fa0-b12f-c21e4592f261`, NMP. Followed by "how
about UniFFI?" (08:03) and "and flatbuffers? It can also do wasm iirc" (08:10).

> I'm not convinced -- if you would use (I'm not going to use it) a tool to debug the payloads, you might as well use a flatbuffer tool instead -- don't go there -- replace it with flatbuffers … work in a new git worktree that replaces it entirely, including docs/product spec and update all apps

2026-05-26 08:22, same session. One wire format, no JSON debug lane.

> send a sonnet agent … completely remove the FlatBuffers Verifier -- makes zero sense? why verify what we just created? that sounds stupid.

2026-06-13 19:56, Claude Code session `78c8ec3a-f558-4738-98af-1f3af4978ec4`, NMP.

> the a for x and b for y has beaten us in the past many times -- why isn't it UniFFI for everything? shouldn't iit be?

2026-06-29 06:55, Claude Code session `3c942260-311d-4e00-8bcc-204045ea87b3`, NMP.

> we already decided on going with the uniffi universal approach - if that's the "go/no-go" decision/benchmark that you are talking about

2026-06-29 07:42, same session. UniFFI is the one binding layer; the performance question was to
be researched, not a gate.

> … we're abandoning the C-ABI on podcast and hl in favour of uniffi-support -- do this in incremental PRs

2026-07-02 21:22, Claude Code session `3cf1e2f9-f461-44f0-89fe-d857f937ae70`, NMP. No hand-written C
ABI beside UniFFI.

> why is there json being decoded? we are supposed to use flatbuffers for passing things through the ffi

2026-07-10 18:15, Claude Code session `b27e1870-72fa-4315-b66c-dd5a2e61a6fe`, NMP. After the UniFFI
ruling the user still expected FlatBuffers payloads; no message found says whether UniFFI replaces
them. A3 decides it from measurements.

**Push, never poll.**

> swift polls for data in the app? why? I dont want polling! is that in how this thing is designed to work? I HATE polling

2026-05-17 21:36, Codex session `019e370d-f271-7020-959c-0d584afa8a17`, NMP.

> you do realize polling specifically from the swift code is completely cheating right? … a) polling sucks; nostr is event driven -- things should just appear, no need to poll -- any polling is always horrible and terrible b) that would be business logic that all other apps need to replicate … that approach won't fly as production code

2026-05-19 19:04, Claude Code session `fe79b2c4-3f04-4fc9-8dde-08f19a3190b4`, NMP.

> why does this need to happen in ticks? why can't this architecture be event-driven?

2026-05-17 21:42, Codex session `019e37dc-31b6-7da0-a70a-82940004dc32`, NMP, after "thats insane, why
doesn't the app consume all data that is available in one go?!". No tick loop on either side; a
wake drains what is there.

**Reactivity belongs to the components; the UI states the demand.**

> … the reactivity needs to be driven by the UI, i.e. its the UI the one that its saying "I want to render a pubkey's kind:0 data" not something that is driven by the kernel …

2026-05-28 08:12, Claude Code session `d98be997-81df-4738-8846-8323d40ab9ff`, NMP. The same message:
"the placeholder should be the user's shortened npub".

> the fundamnetal aspect is that the components handle reactivity themselves and the app doesn't need to worry about it -- the app just says to the component "render avatar of pubkey xxx" and the component handles reactivity in whatever fashion makes sense for that specific platform.

2026-05-28 10:33, Codex session `019e6e20-7b14-7d23-a2d6-b0c711d8e19f`, NMP.

> but why does the app need to bridge this? can't the nmp ui components talk directly to the kernel?

2026-06-27 20:38, Codex session `019f07f2-e06d-7bc3-b23e-1c9d25234ffc`, NMP. No per-app bridge.

> whenever ANYTHING renders on the screen something that would be a pubkey, there should be an attempt to load the kind:0 from the indexer relays and (when known) from the relays the pubkey publishes to …

2026-05-25 10:21, Claude Code session `86221d39-67d3-484d-8979-b91cf75a5a72`, NMP. And 10:32 the same
session: "the presentation later (swift, android, tui, etc) should say "hey, I want to render the
name of the user, give me the name) which should trigger the whole flow".

> … there should NEVER be any spinner -- things should be rendered on a best-effort possible, if we don't have the data (yet?) we show something else, for example for a display name we might show the pubkey until the kind:0 arrives -- the app shouldn't show "loading" it should just react …

2026-05-25 17:08, Claude Code session `53838558-81bd-433d-a46d-d117ecebb361`, NMP.

> is that noraml swift to get reactive state and update, for example, a list of people the user follows?

2026-08-13 09:39, Codex session `019ffa33-a831-78c3-8d4f-f49ae73ddbfd`, NMP, after an agent showed an
`@MainActor @Observable` model fed by an `AsyncSequence`. A question, not a ruling; the bar is
what iOS developers are used to.

**No Swift cache.** On 2026-05-17 19:21 (Codex session `019e370d-f271-7020-959c-0d584afa8a17`) the
user floated keeping "two datasets … one on the rust side and one on the frontend side after the
FFI bridge", a TTL cache the avatar and name components render from. On 2026-05-28 10:09:

> no fallbacks, no hacks, no workarounds, no warming up of cache, no cheating!

Claude Code session `8bd548b9-af6d-4108-bc64-16ebf8dfa4f7`, NMP. The later message holds in
spirit with the one-owner rule ([Boundaries](boundaries.md)): Swift keeps no copy of Rust's data.

**Logic lives in Rust; Swift draws.**

> why is this state being kept on the swift side? shouldn't all that logic be rust-owned exclusively? the swift side is supposed to be in charge of buttons... the button was clicked... the "publish key package" or whatever operation it is should be fully on the rust side, right?

2026-05-19 09:58, Claude Code session `3ed0a030-6daf-4680-9172-992f98deb328`, NMP.

> chirp is supposed to have no fucking logic, the whole fucking point is to prove that this shit is reusable from any fucking app …

2026-05-19 12:37, Claude Code session `fe79b2c4-3f04-4fc9-8dde-08f19a3190b4`, NMP.

> option A... NMP shouldn't decide how things are rendered, it should provide the event id or pubkey or whatever and apps determine how they are rendered -- if an app decides to use shortNpub or Last4CharsOfNpub or whatever, that's the apps' call to make.

2026-05-25 10:54, Claude Code session `86221d39-67d3-484d-8979-b91cf75a5a72`, NMP. Formatting is the
app's; data and protocol work are Rust's.

> is this for some specific app? TimelineItem+RenderIdentity.swift or do all nmp apps that upgrade to this version of nmp will benefit?

2026-05-31 05:45, Claude Code session `c9ae5a7c-0f5e-44ec-94d6-d9b5e31d8991`, NMP. A fix in one app's
Swift is in the wrong place.

> there should be a simple "follow" action from nmp itself; the button mustn't own the logic

2026-07-13 05:11, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`, NMP.

> … podcast-player is *barely* a nostr app … an app shouldn't need to buy a whole way of architecting itself just to talk to nostr via NMP …

2026-07-10 20:08, Claude Code session `fc712473-8d8b-4d5f-86cd-61b78dbc8b41`, NMP. A Swift app calls
the library directly; it writes no kernel of its own.

> the fact that canary is 13k lines of code kinda of points at the problem, doesn't it? … we should focus on the rust part, ignore the ffi, swift, kotlin stuff until we are able … Until I greenlight this we should even consider completely deleting all ffi/swift/kotlin code in a way that we can bring it back in pieces when/i the moment comes

2026-08-19 15:05, Claude Code session `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`, fava v1. Changed by the
2026-11-06 greenlight above. Bringing it back "in pieces" carries as the build order below.

The past attempts' Swift duplication the user called out, each a rejection criterion here
(predecessor sessions found with digdig, summarized): a Swift timer polling
Rust every 100 ms (2026-05-17); Swift holding write-relay state that disagreed with Rust's
(2026-05-19 09:58); a Swift tokenizer for `nostr:` links, Swift-fabricated timeline rows and
relative times, a 1,528-line `KernelBridge.swift` (2026-05-21, Codex session
`019e4bf6-c04e-7d93-a0bb-4da694c4330f`); about 1,200 lines of hand-written Swift mirroring the
snapshot schema, "maintenance liability that compounds" (2026-05-23 08:40, Claude Code session
`1670fcb8-f275-498c-975b-8bd912331ded`); app code handling kernel snapshots, "'snapshot'?! what the
fuck is that?!" (2026-05-26 10:43); a gallery app wiring reactivity and pre-warming profiles
(2026-05-28); follow logic in a Swift button (2026-07-13); a string-named bridge router for about
100 app verbs beside a C ABI (2026-07-02); a parity crate keeping Swift, Kotlin and Rust paths in
step, "I'm pretty sure this `parity` crate is stupid and should just be deleted" (2026-08-18 14:24,
Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`).

**Performance.**

> the performance of the device is absolutely shit … scrolling is insanely slow

2026-05-20 19:15, Codex session `019e46b3-47a6-7a83-96aa-531545bcb8fb`, NMP. The causes found then:
each snapshot replaced whole arrays, list rows were keyed by offset so a top insert re-diffed every
row, and Rust rebuilt and serialized whole views per relay event.

> … O(changed-projections) is, at the very least, the minimum acceptable improvement (I would think delta-based even per-project might still be desirable

2026-06-13 20:15, Claude Code session `78c8ec3a-f558-4738-98af-1f3af4978ec4`, NMP, after "WHY????" at
a 4 Hz full-state FlatBuffers snapshot that Swift decoded and verified every tick.

> and why aren't deltas being passed through; why is it decoding the full library on every tick? that makes no sense, on the main thread or on any fucking thread

> … "oh my god! I know, this is because this app is decoding 1 million things on the main thread, let me move decoding the same 1 million things to another thread, that's such a good idea!" …

2026-07-10 18:16 and 18:18, Claude Code session `b27e1870-72fa-4315-b66c-dd5a2e61a6fe`, NMP. Moving
work off the main thread is not a fix; send less.

> but what I want to know is, if an app is built with this architecture that goes through thousands of events swiping up and down, is the app performant?

2026-05-17 17:50, Codex session `019e36ef-3ed6-7aa0-9faf-26c68cb99652`, NMP.

> Before starting work with the podcast app you should ENSURE that the rust<>ffi<>iphone stuff is working really really really well and very performant, you MUST stress test it in as many ways as you can think as possible, actually running ios apps on the ios simulator … that performance is demonstratibly good and has been measured -- your work should be extremely empirical based and you should have proof …

2026-05-17 22:17, Claude Code session `8bf75c78-7949-4fc2-a5af-85d70cfd568f`, NMP.

> The main performance measure im interested in is the multiplexing of incoming events from different su subscriptions to different observers

2026-09-14 06:09, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`, fava2. *Adjacent*: a
crossing costs in proportion to what changed for what is observed.

**Features, packaging and the build.**

> this makes no sense, obviously swift/kotlin apps also need this -- but furthermore, do swift/kotlin apps don't get to dictate what features of nmp they want to use?

2026-08-11 10:51, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, NMP.

> wrt point 3 -- I gave you nip29 just as a fucking example -- are you telling me we need to do all this shit on a case by case basis? and what? build 50^50 combinations of different modules? what you are saying makes zero fucking sense

2026-08-11 11:33, same session. An agent then proposed: the app declares its features, one generic
build produces one native library and its matching UniFFI Swift surface; the user kept that
("nah, your first idea was right", 11:45).

> 1. ok, let's not require python 2. let's make the first-class nmp cli (in rust) 3. make the cli add it as .nmp.toml maybe? …

2026-08-12 11:37, same session, answering "why do we require such a specific set of versions of
tools? … why is python required at all?" and "is it a good idea to request the users to commit some
nmp.toml into their repo? that sounds weird".

> ah ok, yes, that's correct then

2026-08-14 07:17, Codex session `019ffd16-bba9-78e0-a3b3-3cca78affd60`, NMP, accepting that a
third-party capability ships by rebuilding the app's native library, with no runtime native
plugins and no Swift callbacks carrying protocol logic.

**Swift API shape.**

> 6. can't NMPRelayScope get its own engine somehow? instead of having to pass `engine = nmp` around all the time couldn't we do something like NMPRelayScope(nmp).on(....)

2026-08-12 11:0x, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`, NMP. Also, same review:
"we want to avoid having to pass around engine = ... in a million places", and, about a wrapper
type for a list of relays, "this is wrong; al that sounds just like an array with extra steps"
(15:00, quoted in [Product](product.md)).

> what's "FollowingSnapshot"? … what's public let evidence: [AcquisitionEvidence] ?

2026-08-13 ~09:45, Codex session `019ffa33-a831-78c3-8d4f-f49ae73ddbfd`, NMP. No internal jargon in
the Swift surface.

**Signer and keys.**

> what I don't want is to have to fucking login every time I open an NMP app (even when I sign in with nsec I have to login the next time)

2026-05-20 07:40, Codex session `019e444c-a882-7863-b56c-936bde64af9f`, NMP.

> podcast keys are to be stored just in that file... that's it. no keychain shit.

2026-06-03 11:37, Claude Code session `55bedfc3-dd9e-4b1c-b7d7-cea0c699d4d1`, NMP. Also "chirp tui nor
desktop should store the key on the keychain -- just a simple file" (2026-05-29 20:06). On
2026-08-12 the user said the library "shouldn't overstep" on key storage, and on 2026-09-06 that
apps provide whatever save and load they want ([fava-signer](signer.md)). Storage is the app's.

**Look and feel.**

> settings hsould be a normal iOS settings screens … the whole app looks weird instead of looking like a normal iOS app -- I don't want any but the typical native controls with semantics names, no hardcoded colors or styles, none of that shit

2026-05-19 07:47, Claude Code session `5d893073-9635-450b-b8e9-50648bc1a4e7`, NMP.

**What the showcase proves.**

> did you take any other shortcuts? the whole fucking point of this app is to prove the architecture! if you are deviating from the intended design we are not fucking proving anything useful for fuck's sake!

2026-05-17 21:38, Codex session `019e370d-f271-7020-959c-0d584afa8a17`, NMP.

> there should be NO synthetic data! ALL that is acceptable is for an ACTUAL nostr event to be ACTUALLY signed (without publishing it necessarily) to RENDER that event …

2026-05-28 10:09, Claude Code session `8bd548b9-af6d-4108-bc64-16ebf8dfa4f7`, NMP.

> … a Gallery app that shows all the REAL components, showing real data, with real relay connectivity, using only two indexer relays purplepag.es and relay.primal.net proving that content fetching from all parsing is coming from real NMP internal work … a bunch of real, hardcoded bech32 entities …

2026-07-12 19:28, Codex session `019f5703-cb80-7b81-9d6e-95a7d708057a`, NMP.

> WHY ON FUCKING EARTH ARE YOU STILL DEPENDING ON ME TO DEBUG YOUR UTTERLY BROKEN SHIT?! I TOLD YOU TO FUCKING SEED THE FUCKING APP … AND YOU ITERATE ON A FUCKING SIMULATOR!!!!!

2026-07-10 14:03, Claude Code session `b27e1870-72fa-4315-b66c-dd5a2e61a6fe`, NMP. Also "why are you
not using xcode mcp to drive interaction with the simulator?" (2026-05-25 21:38). The agent drives
and verifies the app itself.

**Where an app lives.** On 2026-05-29 11:20 the user proposed
"apps/app-name/{ios,android,desktop,tui,web} and the core and other assisting crates should be in
apps/app-name/crates"; on 2026-06-28 the app left the library repo; in fava2 the example apps live
in `examples/` ([Boundaries](boundaries.md), changes of direction). A10 combines them.

### Answers to the design's questions

2026-11-06, relayed by the coordinating session (exact session and UTC times unavailable). An
agent asked three questions with options and a recommendation each:

- FlatBuffers payloads or UniFFI handles read field by field (recommended: handles). The user
  chose "Handles" (A3).
- Where each crate's projection lives: always compiled in the crate (recommended), behind a Cargo
  feature per crate, or one crate projecting all. The user chose "Cargo feature per crate" (A1).
- Feed lists as snapshots measured first (recommended) or deltas. The user chose "Deltas now" (A5).

> give me the proposal to clean this up properly
>
> go for it

2026-11-06 09:41 (proposal request) and 10:12 (approval), Codex session
`01a1b02a-dfa0-71b1-b649-32cb138fd5f7`, goal message
`go for it`. An agent proposed one Bazel workflow for repository builds, runs and checks;
the user approved. Repository invocation of `fava-cli` follows that workflow. The native-library
compiler used inside Swift packaging remains described in A14.

> Keep consumer-app packaging; clean repository workflow

2026-11-06 10:23, Codex session `01a1b02a-dfa0-71b1-b649-32cb138fd5f7`. An agent asked whether
the cleanup should require a consumer app to supply a Bazel project/target instead of its existing
Cargo native package, or preserve the consumer packaging behavior while cleaning the repository
workflow; the user chose preservation. `fava-cli swift` keeps its Cargo-package input and Cargo
compilation. Repository builds, checks and invocation of `fava-cli` use Bazel.

> decisions 1: yes, make all three per-relay (no group-wide metadata)
> 2. yes, keep event id
> 3. yes, one event per relay/group
> 4. include

2026-12-06, current conversation; exact session identifier and UTC message time unavailable. Question
4 asked whether to include Swift/UniFFI bindings for `fava-simple-groups`'s per-relay state reads
(`metadata`, `admins`, `members`) and reactive subscription lifecycle/progress visibility so Apple
apps can distinguish populated, present empty, confirmed absent, refused (`CLOSED`), and
disconnected/reconnecting state with zero polling. The user agreed ("4. include"; A34).

## Assumptions

- A1. **One projection per crate, behind its `uniffi` feature** (the user's choice, 2026-11-06).
  Each app-facing crate exports its own public API through UniFFI, in the crate, compiled only
  with the crate's `uniffi` Cargo feature: `uniffi` is an optional dependency, the feature also
  turns on the feature of every projected crate it depends on, and the projection is one
  `#[cfg(feature = "uniffi")] mod uniffi;` that holds the exported functions and methods, the
  custom types and `::uniffi::setup_scaffolding!()` at the crate root. A crate's types carry
  their UniFFI derive where they are defined, as
  `#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]` (`Enum`, `Record` or `Error` for
  the other shapes): the derive is the one declaration of the type's shape, and a type declared
  twice (a `#[uniffi::remote]` copy of the definition) drifts. UniFFI's `#[uniffi::remote]` form
  is for a type whose definition cannot carry the derive, and it fits an object only in the
  crate that writes it (another projected crate, `fava-nip19` taking an `Event`, could not use an
  object declared remote in `uniffi`). A field UniFFI cannot carry (`Nip19::Nsec([u8; 32])`) is
  carried by a custom type that `fava-uniffi` declares once (`PrivateKeyBytes`, A9) and the
  crate takes in with `uniffi::use_remote_type!`. No separate binding crate per crate and no
  central crate projecting the others. A crate's
  change and its projection's change land together, and a third-party crate projects itself the
  same way. A Rust app that does not turn the feature on compiles and sees none of it. The app's
  native crate turns it on for each crate it lists (A10). Cargo's feature unification means a
  workspace-wide `cargo build` with that native crate selected compiles the projections too; a
  per-crate build does not.
- A2. **The projection is the Rust API, not a second product.** A projected type, method or error
  has the Rust name (Swift casing aside) and the Rust meaning. A projection adds no behavior, no
  default, no convenience and no state: it makes generics concrete (`Live<Option<Profile>>`
  becomes one object), turns `impl Into<…>` and `impl Values<…>` into a UniFFI enum of the forms
  Rust accepts, and turns `self -> Self` builder steps into `Arc<Self> -> Arc<Self>` clones. When
  Swift needs something Rust apps also need, it is added to the owning crate's Rust API first and
  projected second (A13). The projection items live in the crate's feature-gated `uniffi` module,
  with Rust names prefixed `uniffi_` and renamed for Swift
  (`#[fava_uniffi::export(name = "packageProfile")] fn uniffi_profile(fava: &Arc<Fava>, key:
  PublicKey) -> Arc<LiveProfile>` beside the Rust `fava.profile(key) -> Live<Option<Profile>>` of
  `fava_profile::FavaProfile`, A20). Every
  `uniffi_*` item is private to that module, including the methods of an `impl Event { … }` block
  there: an inherent method is visible wherever its type is, so a `pub fn uniffi_id` on `Event`
  would be a second door for a Rust app with the feature on. UniFFI's generated glue is written
  in the same module and reaches private items. A projection type that exists only for Swift
  (`LiveProfile`) lives in that module and is not re-exported. With the feature off the module
  does not exist, and with it on a Rust app still sees one door, with one exception (A19, A34): the
  Swift-only types that another crate's projection must name (`PublicKeyValues`, `PublicKeyQuery`,
  `LiveCurrentPubkey`, `LiveBackfill`, and `LiveRelayRequests` in `fava::uniffi`; `LiveConnection`,
  `LiveConnectError`, and `LiveReqProgress` in `fava_relay::uniffi`; `LiveBackfill` and
  `LiveRelayRequests` in `fava_subscriptions::uniffi`) are `pub` in their crate's `pub mod uniffi`
  with the feature on. Every other item of each `uniffi` module stays private.
- A3. **No payload format.** Events, profiles, lists and live values cross as UniFFI objects:
  a handle to the Rust value, whose fields Swift reads one call at a time. Nothing is serialized
  ahead of being read, so FlatBuffers, JSON and UniFFI records of events are all unused. Numbers
  (timestamps, kinds) and text (relay answers) cross as UniFFI values; keys, ids, signatures and
  relay URLs cross as small objects (A16). Measured
  on the development Mac (Apple silicon, release build, UniFFI 0.32.2, Swift 6.4, one call each):
  an object handle 38 ns, a `u64` field 5 ns, a 280-byte `content` string 80 ns, a hex public key
  78 ns; a whole event as a UniFFI record 4,450 ns; 5,000 events as records 21 ms; a `Vec<u64>` of
  5,000 1.0 ms. A row that shows author, time and content costs about 0.2 µs of crossing; a UniFFI
  record copies every field of every event, 4.5 µs each, whether it is shown or not. FlatBuffers
  was not measured: it reads lazily on the Swift side, but Rust still encodes every field of every
  event into the buffer, a cost a handle never pays. These are Mac microbenchmarks. They are now
  the repo bench [`fava-uniffi-bench`](../../crates/fava-uniffi-bench/README.md), which also runs
  the export attribute's runtime entry on every call, and which reruns on a device once an app
  hosts it. Rerun on the development Mac on 2026-11-06 through `fava-cli swift` (release, median
  of runs, two runs): an object handle 28 to 32 ns, a `u64` field 10 ns, a 280-byte `content`
  85 to 89 ns, a hex public key as a string 77 ns, a whole event as a record 4,490 to 4,520 ns,
  5,000 events as records 21.4 to 21.6 ms, 5,000 event handles with nothing read 1.16 to 1.19 ms
  and with one field read each 1.54 ms, a `Vec<u64>` of 5,000 1.0 to 1.1 ms. The `u64` field costs
  5 ns more than the scratch figure: the export attribute enters the runtime on each call. The
  user chose handles over FlatBuffers (2026-11-06).

  The same bench measures a Rust change reaching Swift (`Ticker.tick()` until every `Observed`
  has read its new snapshot on the main actor, which is the Rust `set`, the wake task, the hop to
  the main actor and one snapshot crossing per observer), on the same Mac, release, median of
  rounds, two runs: 28 to 30 µs with one observer (p95 39 to 45 µs); with N observers listening
  to one value, one change takes 27 µs at N=1, 394 to 414 µs at N=100 (4 µs per observer) and
  3.5 to 3.7 ms at N=1,000 (3.5 to 3.7 µs per observer, p95 4.3 to 4.7 ms). The cost per
  observer is flat from 100 to 1,000. The keys,
  ids and signatures became objects in A16: the public key row changed from a 77 ns string to a
  40 ns object, and parsing one from hex is 150 ns.
- A4. **Push through a listener.** A projected live value has `snapshot()` (the current value, a
  handle) and `listen(listener) -> Listening`. `listen` takes the `Changes` cursor before it
  returns, then starts one task on the projection runtime (A6) that awaits `Changes::changed` and
  then awaits the Swift listener's async `changed()`. Swift calls `listen` before its first
  `snapshot()`, so a change between the two gives a redundant wake instead of a lost one (a fresh
  cursor counts the current value as seen, `fava-live/src/lib.rs` `changes`). Dropping `Listening`
  aborts the task, which releases the listener it held; it does not release the live value. The
  live object (and the `Live` it wraps, whose last drop ends the demand behind it) is released by
  its Swift holder: `Observed` holds its source and drops it together with its `Listening`. Changes
  that land while a wake is being handled give one more wake, not one each: a macOS `swift test`
  makes 2,000 changes in a burst on the main actor with no suspension, so no wake can run inside
  it, and sees at most 2 updates (the first wake and the one more). A wake already in flight
  when `Listening` drops may still arrive; it finds no holder and does nothing. The alternative,
  an async `changed()` exported to Swift, was rejected: UniFFI 0.32.2's Swift bindings do not pass
  Swift task cancellation to Rust (the generated code never calls `rust_future_cancel`), so a view
  that goes away would leave its wait pending until the next change.
- A5. **A feed crosses as deltas** (the user's choice, "Deltas now", 2026-11-06). The deltas are
  `fava-feed`'s own transitions, not a diff of two lists. `fava-feed` folds each
  `ObservationChange` (added or updated events, removed ids) into its ordered set in
  `State::apply` and `State::release`, the only places its order changes. `fava-feed` reports each
  such step as one `FeedChange`, in positions of its newest-first list:

  ```rust
  pub struct FeedChange {
      /// Positions in the list before this change, highest first.
      pub removed: Vec<usize>,
      /// Positions in the list after this change, lowest first, with the event now there.
      pub inserted: Vec<(usize, Arc<Event>)>,
      /// Positions after this change whose event was replaced by its same-id upgrade.
      pub updated: Vec<(usize, Arc<Event>)>,
  }
  ```

  Applying `removed` in order, then `inserted` in order, then `updated` to the earlier list gives
  the list `Feed::events()` reads now. A listener's first change is the whole current list as
  insertions. This is Rust API in `fava-feed`, built and tested there (step 4, Rust half; A13):
  `Feed::changes() -> FeedChanges`, whose `next().await` returns every `FeedChange` waiting, in
  order, as one vector, and `FeedChange::apply`. `Feed::events()` stays beside it, a different job
  ([fava-feed](feed.md) A22): readable state for Rust composition, where `changes()` is delivery
  to a copy in another language. The projection's listener task is therefore a loop on
  `FeedChanges::next` (aborted with `Listening`, A4), not a wake plus a drain.

  Built (step 4). `fava-feed`'s projection (`crates/fava-feed/src/uniffi.rs`) exports `Feed`
  (`Feed(subscriptions:)`, `loadOlder(count:)` and `listen(listener:)`; `Feed::events()` is not
  projected, because its snapshot crosses every event on every change, a second door beside the
  steps, and `live!` has no list form for the same reason), the record `FeedChange { removed: [UInt64], inserted:
  [PlacedEvent], updated: [PlacedEvent] }` with `PlacedEvent { index, id, event }` (the Rust
  `FeedChange`'s `usize` and tuples cannot cross, so the record is a Swift-only projection type
  named `FeedChange` in Swift), and the foreign trait `FeedListener.changed(steps:)`, async.
  `listen` takes `Feed::changes()` before it returns and starts one task on the projection runtime
  (`fava_uniffi::listening`) that loops on `FeedChanges::next` and awaits the listener with each
  batch, the deviation from a wake plus a drain that A4's live values use. Dropping the
  `Listening` aborts the task, which releases the listener and the feed's hold on its
  subscriptions.

  In Swift, `fava-feed`'s `swift/` holds the ordered array: an `@MainActor @Observable` `FeedRows`
  whose `items` are rows, each with the event's id (crossed once, in the change) and its `Event`
  handle, and whose `feed` is the `Feed` it follows (`public let feed: Feed`), so a screen holds
  one value, `@Held var rows: FeedRows`, and calls `rows.appeared(row, pageSize: 100)` from each
  row's `onAppear` (A31; `rows.feed.loadOlder(count:)` stays for a "load more" button). It is
  not a `Collection` (A24). Its one method applies a batch of `FeedChange`s exactly as
  above: `remove(at:)`, `insert(_:at:)` and assignment at the given positions. It never sorts,
  deduplicates, filters or searches; a position it is given is the only thing that places a row. A
  row's identity is its id and it is equal to another row only with the same `Event` handle (the
  Swift object delivered with the change, compared by identity, so no crossing), so an upgraded
  event redraws its row and nothing else does. The listener hands the main actor every
  `FeedChange` waiting since its last call as one batch, so a burst is one main-actor update with
  k crossings for k changed rows. The ids are not Swift values, though: `EventId` is a UniFFI
  object whose `Equatable` and `Hashable` are Rust calls, so SwiftUI's diff of a list's ids
  crosses once per hash and once per comparison, whatever changed (the first draft of this
  assumption said the diff had no crossing, which was wrong). Measured (below): 0.70 ms for 5,000
  rows, under the 2 ms mark, so the id stays an object. If a measurement on the phone misses the
  mark, the fix is to carry the id once more, as a Swift-native value (`Data` or the hex
  `String`) in `PlacedEvent`, for `Row.id` only. Rust computes each position from its
  ordered set, O(position) per changed event. The Swift
  array is a copy of `fava-feed`'s order; it is kept by applying the owner's own steps and
  nothing else, and `fixtures/swift-fava`'s `FeedRowsTests` checks it equals the feed's list, ids
  and signatures, after a scripted run of insertions at every position, same-id signature
  upgrades, a deletion and two refilters (a log-in as another key and back). The list it compares
  against comes from `listOfFeed(feed:)`, a function of the fixture's own native crate
  (`fixtures/swift-fava/src/lib.rs`), not from product API.

  Measured on the development Mac (release, median of rounds, `fava-uniffi-bench`, 2026-11-06,
  two runs; the Rust call is `arrive`, which stores and merges `k` notes at the head of the list):
  the first batch of 5,000 rows reaches `FeedRows` in 3.9 to 4.2 ms (0.8 µs a row); `k` = 1, 10
  and 100 new rows at the head of about 5,000 reach the main actor's rows in 35 to 45 µs, 135 to
  145 µs and 1.04 to 1.10 ms (11 to 14 µs a row at 10 and 100), of which a listener that applies
  nothing is handed them after 24 to 26 µs, 98 to 100 µs and 0.82 to 0.84 ms, and the `arrive`
  call itself is 2.2 to 2.5 µs, 15 µs and 0.75 to 0.81 ms (Rust's own store, merge and queue).
  Crossings are k plus one call per batch whatever the list holds, but the array operation
  `insert(_:at:)` at the head moves every row after it, a memmove: with 10 new rows, `FeedRows`
  takes 115 µs at 500 rows loaded, 139 µs at 5,000 and 271 µs at 50,000, while delivery is
  flat at 94, 98 and 105 µs. The Swift cost therefore grows with the list for head insertions
  (about 1.7, 4 and 16 µs a row at 500, 5,000 and 50,000 rows); the spec's "never the loaded
  count" holds for the crossings and for Rust, not for this array move. The showcase's list
  holds hundreds to a few thousand rows, so the head-insert memmove is accepted for now. If step 7
  shows it on the phone, the structural fix is swift-collections' `Deque` as the storage with
  Rust delivering contiguous runs (one `insert(contentsOf:at:)` per run), not a cache or a sort in
  Swift.

  The id diff (`id diff` rows of `fava-uniffi-bench`, one note arriving at the head of 5,000 rows,
  30 rounds, median): hashing the 5,000 old ids into a table and looking up the 5,001 new ones
  takes 0.70 ms (p95 0.77 ms), and `Array.difference(from:)` over the two id lists 0.12 ms
  (p95 0.13 ms). SwiftUI's own diff is not these exact calls, so the rows bound it from the
  two usual shapes; the phone run (step 7) measures the real one.

  SwiftUI builds only the visible rows. The list holds what the head first read (its `limit`),
  what arrives live after, and the pages `load_older` added: a source's `limit` bounds only its
  first read ([fava-feed](feed.md)), and with no `limit` the cache's first read is up to 500 events
  (`DEFAULT_QUERY_LIMIT`). The showcase puts `.limit(50)` on its head filter, the window the user
  asked for ("give me 50 items", 2026-05-26 07:52, Codex session
  `019e6343-0242-78a3-9d2c-3be94630ecf0`).
- A6. **One runtime, owned by `fava-uniffi`.** A process-wide multi-thread Tokio runtime starts
  with the first projected call. `fava-uniffi`'s export attribute, used in place of
  `#[uniffi::export]` by every projection, runs each exported function and method inside the
  runtime's context, so no projection enters it by hand and none can forget to; a call that spawns
  (`Fava::new`, `PublishBuilder::start`, `Feed::new`) finds a runtime as
  it does in a Rust app. Listener tasks (A4) run on it. A projected async call is polled with the
  runtime entered on every poll, from whichever thread Swift resumes it on: it is not spawned,
  because a method's future borrows `&self` and a spawned task must own its data. A future that
  spawns or sleeps inside still reaches the runtime. No step-3 call is async (the pipeline
  fixture's `sleep_then` proves the path). A Rust `async fn` is projected as `async` only when
  its own contract ends it without a party outside the process: it returns when its work is done
  or fails, and never waits for an event, a relay or a remote signer. The reason is that UniFFI's
  Swift bindings never cancel the Rust future (a cancelled Swift task leaves it pending), and
  the future is polled on Swift's cooperative thread pool, where a blocking call starves other
  tasks: a future that can wait on someone else would hold its continuation for as long as that
  someone is silent, with nobody left to receive its result. A call that ends only when
  something happens is a live value (A4), not an `async` function. `Fava::sign` is such a call
  (its documentation: "An offline remote signer keeps the future pending"), so it is not
  projected, and neither is `Signer::sign`. Signing is the publication's (A9): `PublishBuilder::start`
  returns at once, delivery signs with the session's signer, and a signer that has not answered
  leaves the event of `PublicationState` unsigned until it does, which the app reads from the
  live publication (`Fava.publication(id)`). Signing without publishing is the user's own
  ruling ("it should be fava.sign(raw_event) and use the raw_event.pubkey to get the fava signer",
  [EXPLICIT_REQUIREMENTS](../EXPLICIT_REQUIREMENTS.md)), so it returns in step 6, with
  compose and keys, as a live value (pending, then signed or failed) and not as an async call,
  read like a publication's state (A4). `Fava::start_signing` returns a handle with a live
  pending, signed, or failed status. Dropping it abandons an outstanding signer request.
  The Swift projection follows the same handle and status. UniFFI's own
  `async_runtime = "tokio"` is not used: it polls on a second runtime of its own. Swift sees no
  runtime. The attribute is a proc macro, so it lives in `fava-uniffi-macros`, which `fava-uniffi`
  re-exports (A11).
- A7. **Swift that is not generated** is limited to platform idiom and lives with the crate it
  serves, in that crate's `swift/` directory: `fava-uniffi`'s adapter that turns a live value into
  an `@Observable` read on the main actor; `fava-feed`'s `FeedRows`, which applies `FeedChange`s
  (A5); `fava`'s two SwiftUI property wrappers and environment entry; and one-line `LiveSource`
  conformances. `@Held(inputs) { fava in … }` keeps one projected object, such as a `FeedRows`,
  per view identity; `@Live(inputs) { fava in … }` keeps one `Observed` live value the same way.
  The inputs are required, with no overload that leaves them out: such a form keyed the closure on
  a constant, so a screen whose authors changed kept its old feed and nothing said so. A screen
  passes what its object depends on (`Held(authors) { … }`, `Live(key) { … }`). The
  closure runs only when the view has none yet or `inputs` changed (the key a row shows, for
  instance), never on a parent's body evaluation, so a re-rendered parent does not resubscribe and a
  reused view does not keep a stale key. A wrapper is declared in the view's `init`
  (`_rows = Held(authors) { fava in … }`), because Swift allows no trailing closure on an
  attribute. A feature hangs off `fava` (A20), so the closure writes `fava.profile(key)`. None of it branches on Nostr data, names a kind, tag or relay,
  keeps state other than the current handle, or holds a timer. A line that would is a missing Rust
  API. Built (step 4): `crates/fava/swift/HeldProperty.swift` and `LiveProperty.swift` are about 60
  lines each (the environment entry is in the first); `Held` and `Live` are `@MainActor`
  property wrappers whose `DynamicProperty` conformance is isolated to the main actor
  (`@MainActor DynamicProperty`), over a `@State` reference slot that survives the view struct
  being rebuilt by its parent. `Live<Value>` is generic over the value it reads and not over the
  source, so `@Live var profile: Profile?` infers; the closure's source only has to be a
  `LiveSource` of that value. `fixtures/swift-fava`'s `HeldLiveTests` hosts views in a window and
  counts the closure's runs: one per view and inputs, none on five parent re-renders, one for a
  row whose key changed (the other row untouched), the previous key's live value is released, and
  a screen whose `Held` input changed makes its `FeedRows` again.
- A8. **Errors.** A Rust error enum derives `uniffi::Error` where it is defined, flat
  (`#[uniffi(flat_error)]`), and reaches Swift as a thrown enum with the Rust variant names and the
  `Display` text as each case's `message` (`VerifyError.Unsigned(message:)`); no mirror enum. An
  error that is a struct with only a message (`fava_primitives::ParseError`,
  `fava_nip19::Error`) has no variants to carry: it derives `uniffi::Object` where it is defined,
  the projected function returns `Result<T, Arc<E>>`, and Swift throws the object, which has
  `description()`. `fava_nip19::Error` is `Nip19Error` in Swift, where `Error` is the standard
  protocol; the export impl names the type by an alias of that name (`fava_signer_local::Error`
  is `LocalSignerError` likewise). `PublishError` and `SqliteStoreError` are flat enums;
  `StoreFailure` is message-only. Failures that happen later live in state, as in Rust: a signing
  failure is the publication's `signing_error`, a relay's refusal its answer text. `SignError` is
  an enum that is never thrown to Swift and only read as state, which a flat error cannot be, so
  it derives `uniffi::Object` and has `description()`; Swift cannot match its variants, and no
  Swift wish needs to. A Rust panic crashes the app, as the user
  wants for bugs ("LET IT EXPLODE", 2026-08-15, [Product](product.md)): `fava-cli` builds the
  native library with `panic = "abort"`. Without it UniFFI turns a panic in a call into a catchable
  Swift error and Tokio swallows one in a task, so a dead listener would stop pushing silently.
- A9. **Signers and keys.** Swift logs in with a Rust signer (`fava-signer-local`) or a read-only
  key, through `Fava::log_in`. Where the key is kept is the app's: the showcase writes the 32
  private-key bytes (`LocalSigner::private_key_bytes`) to a file in its Application Support
  directory and logs in from them at launch (`TryFrom<[u8; 32]>`, projected as the constructor
  `LocalSigner.fromPrivateKeyBytes(bytes:)`), so a relaunch is still logged in. `fava-scope`'s
  `Session` is an object, not an enum: `Session.readOnly(key:)` for a key and
  `Session.signer(signer:)` for a signer, which takes an `AnySigner` (A17) that
  `LocalSigner.signer()` hands out; a UniFFI enum is closed, and a signer is open to every crate
  (`Fava.logIn(_:)`, and `withSession(_:)` on the builders). Private-key bytes cross as `Data` of exactly 32 bytes, through
  `fava_uniffi::PrivateKeyBytes`, one type for every projection that carries them
  (`Nip19::Nsec` today). The seed account is a real npub in source, as the user asked
  ("real, hardcoded bech32 entities", 2026-07-12), decoded at the edge with `fava_nip19::decode`;
  a short npub is `fava_nip19::encode(&Nip19::Npub(key))`. Swift does not implement `Signer` until a signer needs an Apple API;
  Secure Enclave keys are P-256 and cannot sign Nostr events, so no such signer is planned.
- A10. **Layout.** The iOS app is `examples/fava-showcase/`: `ios/` holds the SwiftUI app and its
  declarative project (`project.yml` for XcodeGen; the `.xcodeproj` is generated, not committed),
  and `crates/fava-showcase-native/` holds the app's native library: a `Cargo.toml` that lists the
  fava2 crates the app uses, each with `features = ["uniffi"]`, and a `lib.rs` of `pub use` lines
  that link them. That manifest is the app's feature declaration (2026-08-11); there is no other
  config file. XcodeGen is one tool
  outside Rust, against the user's dislike of required tools ("why is python required at all?",
  2026-08-12); the alternatives are committing the `.xcodeproj` (merge noise on every change) or
  `fava-cli` writing the project (Xcode's format inside the CLI). XcodeGen is installed here and
  the choice can change without touching anything else.
- A11. **New crates.** `fava-uniffi` owns what every projection shares: the runtime and export
  attribute (A6), the live-value projection (A4), `PrivateKeyBytes` (A9) and its Swift adapter.
  `fava-uniffi-macros` holds the export attribute, because a proc macro needs a crate of its own;
  `fava-uniffi` re-exports it and nothing else uses it directly. `fava-cli` is the Rust command
  that packages a native library for Swift (2026-08-12 "first-class … cli (in rust)"; no Python).
  The user's choice of a Cargo feature per crate (A1) settles where projections live; that these
  crates exist follows from it, since every feature-gated projection needs the shared runtime and
  something must package them. Three native crates use the pipeline:
  `fixtures/swift-pipeline` (the macOS `swift test`, with its `Package.swift`, tests and the
  `LiveSource` conformance of its live value in `swift/`), `fixtures/swift-fava` (the macOS
  `swift test` of an app's flow against a local relay, step 3) and `crates/fava-uniffi-bench` (the
  crossing bench, A3). None is an app; all are what `fava-cli swift` is run on. `fava`'s own
  `swift/` holds the `LiveSource` conformances of its live values and the `@Held` and `@Live`
  wrappers; `fava-feed`'s holds `FeedRows` and the conformance of its list; `fava-profile`'s the
  conformance of its live profile; `fava-relay`'s (`LiveRelay.swift`), `fava-subscriptions`'s
  (`LiveRelayRequests.swift`), and `fava-simple-groups`'s (`LiveSimpleGroupState.swift`) hold the
  `LiveSource` conformances for relay status, subscription lifecycle, and per-relay group state
  reads (A34).
- A12. **Decided: deltas** (2026-11-06). A5 is the design.
- A13. **Rust API changes the bindings need**, each in its owning crate, specified and tested there:
  - Done: `fava-profile`'s `fava.profile(key) -> Live<Option<Profile>>` (master `ee34447e` as a
    free function `profile(&fava, key)`; an extension trait since A20;
    [fava-profile](profile.md) A15). It is one `fava.subscribe` of the key's kind 0
    with an `on_change` that keeps the newest event in a `fava_live::Value`, held by the returned
    `Live`; dropping the last view sends CLOSE. It does not use `fava-feed`, which forces
    `groupable(false)` and no accepted staleness, so many names on screen would not share REQs.
  - Done (step 3), each in the owning crate and tested there:
    `PreparedRouter` is `Clone` and holds a `Fn(&Fava) -> R + Send + Sync` where it held a
    `FnOnce`, so one value builds a router for each `Fava` it is listed for ([fava](fava.md) A49
    and [routing](routing.md) A32 said "not `Clone`", an agent's decision: a Swift object cannot
    be given up to `Fava::new`, which would otherwise need a take-once cell and a failure for the
    second use; every `PreparedRouter::new` closure that moved a value now clones it);
    `impl PublicationStore for Arc<S>` in `fava-publications`, so `Fava::new` takes the shared
    store a projection holds; `FavaRelayPoolsBuilder` is `Clone`. No behavior changed.
    `Subscription` was made `Clone` for the listeners of the first A18 and is not any more: the
    listeners are gone. `Fava::new` still takes its publication store as `impl PublicationStore`
    and its cache as `Arc<dyn EventCache>`; giving the store the cache's form would delete the
    `Arc<S>` impl above but changes `Fava::new` and `FavaPublications::open`, and about 95 call
    sites, tests, READMEs and specs for no behavior, so the two forms stay (review item 3).
  - `fava-feed`: the `FeedChange` delivery of A5, from `State::apply` and `State::drop_key`
    (through `State::release`): built, with a property test that applying every delivered change
    to an empty list reproduces the feed's list (step 4, Rust half). `fava-uniffi`:
    `listening(task)` starts a delivery task that a `Listening` aborts (step 4, Swift half),
    tested there. `live!` had a `Vec<T>` form for `Feed::events()`, removed with that projection
    (A5).
  - Done after the step 4 review (A20 to A24): `fava_profile::FavaProfile` and
    `fava_follows::FavaFollows` (extension traits on `Fava`), `Profile::name_to_show`
    ([fava-profile](profile.md) A19), `fava::uniffi` public for three types, and the removal of
    the free functions `profile` and `follows`. Each has its tests in its crate.
  - Pending, not on master: `Event` derives `Hash` (today `PartialEq, Eq` only,
    `fava-primitives/src/lib.rs`). With deltas Swift rows compare by id and handle, so no step
    needs it yet; it is built when one does.
  - `fava-follows`: a follow and unfollow operation that applies the change to the account's latest
    contact list, so a button only calls it (2026-07-13), built on the delta-publishing primitives
    the user asked for ("a crate that is able to provide this nip02.follow(bob) …", 2026-08-19
    20:50, [Product](product.md)). It needs its own design (what a follow does before the latest
    list has arrived) and is not in the first showcase.
  - None for `fava-live`: a pull plus a wake-only cursor is the shape FFI wants (A4).
- A14. **Consumer-app build (confirmed 2026-11-06).** `fava-cli` is built and invoked through
  Bazel in this repository. `fava-cli swift <native crate> --out <dir>` retains its consumer
  Cargo-package input and builds that native library with Cargo
  in release for each `--target` (default `aarch64-apple-ios` and `aarch64-apple-ios-sim`; the
  macOS `swift test` and the bench pass `aarch64-apple-darwin`), with `panic = "abort"` (A8) and
  the deployment targets the package declares (iOS 17, macOS 14, the least `@Observable` needs).
  It generates Swift with `uniffi_bindgen`'s Swift generator from the first library, writes one
  module map that declares one C module per crate (`<crate>FFI`, over `<crate>FFI.h`), and emits a
  Swift package named `Fava` with two Swift targets over `FavaFFI.xcframework` (the static
  libraries and headers). `FavaGenerated` holds every generated file and compiles in Swift 5
  language mode, because Swift 6 mode rejects UniFFI 0.32.2's async callback code. `Fava` holds
  the top-level `swift/*.swift` files of each crate whose UniFFI module the library has (two files
  of one name are an error), compiles in Swift 6 language mode so the compiler checks the
  hand-written concurrency, depends on `FavaGenerated` and re-exports it, so an app writes
  `import Fava`; each hand-written file imports `FavaGenerated` itself. The set of crates comes
  from the library `generate` read, not from Cargo's metadata: the metadata unifies features
  across the workspace, so a crate can show `uniffi` on that the native crate's own build left
  off, and its Swift would name types that were never generated. Generated files are build
  output, never committed. The app itself uses Swift 6. `fava-cli` turns no feature on itself: it builds the app's native crate, whose
  `Cargo.toml` turns `uniffi` on for each crate it lists, so the feature set is declared once, in
  that manifest. It needs a full Xcode (`xcodebuild -create-xcframework`, the iOS SDKs), and runs
  Cargo and `xcodebuild` in the developer directory of the first of `DEVELOPER_DIR` and
  `xcode-select --print-path` that holds `usr/bin/xcodebuild`: `tools/bazelw` sets
  `DEVELOPER_DIR` to the Command Line Tools for Bazel's own C toolchain, and they have no
  `xcodebuild`, which stopped `bazel run` of the command until it resolved the directory as
  Apple's tools do (no environment variable in any command). It also removes `CC`, `CXX` and
  `SDKROOT` for the Cargo and `xcodebuild` children: `tools/bazelw` exports `CC` as that same
  Command Line Tools clang, which has no sysroot, and SQLite's build script (compiled C, first
  needed by `sqliteEventStore`) failed with `'stdio.h' file not found` until the Xcode's own
  clang and SDK were used.

  Bazel keeps one `:lib` target per crate. Its `crate_features` and its optional dependencies are
  a `select` on one repository flag, `--//:uniffi`, written with the three helpers in
  `tools/uniffi.bzl`, so a crate has the same two configurations under Bazel as under Cargo, with
  one name: `bazel test //...` builds and tests without the projections, and
  `bazel test --//:uniffi //...` builds them on the host and runs their Rust tests. Verification
  runs both; Cargo's equivalent is `--features uniffi`. `crate_universe` lists the optional
  `uniffi` crate as an ordinary dependency in `all_crate_deps(normal = True)`, so
  `without_uniffi` removes it and `uniffi_deps` adds it back under the flag; it does not list the
  workspace's own `fava-uniffi`, which a BUILD file names by label as it does every local crate.
  A native crate's own `rust_library` carries `target_compatible_with` on the flag, because it
  needs the projections. The iOS libraries come from Cargo through `fava-cli`, since Bazel here
  builds only `aarch64-apple-darwin`. `rust-toolchain.toml` lists the two iOS targets. Checked on
  2026-11-06: every app-facing crate cross-builds for `aarch64-apple-ios-sim`; `fava-cli swift`
  builds `fixtures/swift-pipeline` for both iOS targets into one XCFramework; four UniFFI crates
  linked into one static library compile into one Swift module with per-crate module maps and run
  on macOS.
- A15. **The showcase seeds real data.** It starts read-only as one real, hardcoded npub with a
  large follow list, routes through `OutboxRouter` with only `wss://purplepag.es` and
  `wss://relay.primal.net` as indexers (2026-07-12) and `FallbackRouter`, and shows that account's
  follows' notes. Creating a key turns it into a signing session that publishes real signed notes
  where routing sends them.
- A16. **Keys, ids, signatures and relay URLs are objects** (the orchestrating session's decision,
  2026-11-06). `PublicKey`, `EventId`, `Signature` and `RelayUrl` derive `uniffi::Object` where
  they are defined (A1) and cross as handles to a Rust value. Their only Swift constructors are
  `fromHex(text:)` (`parse(text:)` for a relay URL), which throw `ParseError`, so a malformed one
  cannot exist in Swift. They had crossed as `String` through a UniFFI custom type; UniFFI calls
  a non-throwing function with `try!` on its arguments, so a malformed string from Swift crashed
  the app, and Swift could not tell a key from an id. Now Swift has a distinct type for each.
  `toHex()` and `asStr()` are the Rust accessors; equality and hashing come from Rust's `Eq` and
  `Hash` through UniFFI's trait export, so the Swift classes are `Equatable` and `Hashable` with
  no hand-written Swift. Cost, on the development Mac, release: reading a public key from an event
  40 ns as an object (it allocates a handle and Swift frees it) against 77 ns as a hex string,
  and 150 ns to parse a key from hex, which only the edge pays. `Nip19` and `Coordinate` carry
  keys by value in their fields: UniFFI's object derive covers `Arc<T>`, `&T` and a returned `T`
  but not `T` in a field or a bare argument, so `fava_uniffi::by_value!` adds `Lower` and `Lift`
  for a `Clone` object (a lowered value is a new handle to a copy; a lifted one is a copy of what
  the handle points at). The bech32 text of a key is `fava-nip19`'s `encode(.npub(key))`;
  `PublicKey` has no bech32 method of its own, because an inherent method cannot be added to
  `fava-primitives`'s type from another crate and `fava-primitives` does not know NIP-19.
- A17. **Ports cross as an exported marker trait; a projected function hands out the trait
  object** (build step 3). `Fava::new` takes a `PublicationStore`, an `EventCache` and a pool over
  a `Transport`, and a session takes a `Signer`. Each is a Rust trait that many crates
  implement, and none can be exported as it is: `Signer::signature` returns a boxed future and
  `Signer::nip04` a borrowed `&dyn Encryption`, `Transport` returns boxed futures, `EventCache`
  takes `&[FilterSnapshot]` and `&BTreeSet<RelayUrl>`. Changing those traits (async methods,
  owned arguments) would touch the relay, the signer, the cache and every implementation, so that
  Swift could implement a signer, a transport or a cache that no app needs. Instead the crate that
  owns the trait exports an empty trait with it as supertrait, `AnySigner: Signer` in
  `fava-signer`, `AnyPublicationStore`, `AnyEventCache` and `AnyTransport` likewise; an
  implementing crate writes `impl AnyEventCache for MyCache {}` and one projected function that
  returns an `Arc<dyn AnyEventCache>` (`jsonPublicationStore(directory:)`,
  `sqliteEventStore(path:)`, `webSocketTransport()`, `LocalSigner.signer()`); the projection of
  `fava` takes the `Arc<dyn Any…>` and upcasts it to the Rust trait object. In Swift an `AnyX` is a
  class with no methods: an app can hold one and hand it on, and calls nothing on it. The first
  design, a Swift type per implementation that the port's functions would accept, does not exist
  in UniFFI 0.32.2: a trait's implementors do not conform to it in Swift and a function takes
  the trait's class, so only a function that returns the trait object produces one (checked in
  the generated `Fava.init(publicationStore: AnyPublicationStore, eventCache: AnyEventCache, …)`).
  The same rule makes `Session` an object (A9). The cache of every backend is
  `EventStore<B>`, so `fava-event-store` implements `AnyEventCache` for it once, and a backend
  crate's one function is `Arc::new(EventStore::new(backend))` (`sqliteEventStore(path:)`);
  nothing is forwarded or written per `EventCache` method.
- A18. **A subscription has no callbacks in Swift** (build step 4; step 3 had five, removed after
  review). `SubscribeBuilder`'s `on_change`, `on_event_seen`, `on_eose`, `on_closed` and
  `on_skipped` are not projected, and neither are the foreign traits that carried them
  (`ChangeListener`, `EventSeenListener`, `EoseListener`, `ClosedListener`, `SkippedListener`) or
  `fava-observations`' `ObservationChange` object, which only they delivered. They were a second
  door for "tell me when data changes" beside A4 and A5: Rust called them synchronously on the
  thread that delivers the event, so every app wrote locks, a main-actor hop and its own event
  list in Swift (the test's `Heard` class), and a listener the subscription held and the app held
  back kept the REQ open. A subscription's events reach Swift through `fava-feed`'s `Feed` (A5),
  which takes the unstarted `SubscribeBuilder` and applies the list's own steps on the main
  actor. A subscription's per-relay progress reaches Swift as a live projection of
  `requests()` and `backfill()` owned by `fava-subscriptions` (`Backfill`, `RelayRequest`,
  `LiveBackfill`, `LiveRelayRequests`) over `fava-relay`'s projections (`Relay`, `Connection`,
  `ReqState`, `ReqProgress`, `TransportError`, `LiveConnection`, `LiveConnectError`,
  `LiveReqProgress`), built in A34 for `fava-simple-groups`'s per-relay state subscriptions. Each
  `RelayRequest`'s `progress()` is a `LiveReqProgress` whose `state` is `ReqState.pending`,
  `.active`, or `.closed(String)` (the `CLOSED` message) and whose `eose` is whether the relay has
  answered the stored events, read as A4 reads a live value. A wake with a snapshot (A4) and a feed's steps (A5) are the only two ways Rust pushes into
  Swift. Each is started by Swift, ended by dropping a `Listening`, and received by hand-written
  Swift of the packages (`Observed`, `FeedRows`) that hops to the main actor; the app implements
  no listener.
- A19. **What `fava` crosses.** `Fava` (`init(_:_:_:_:)` of publication store, event cache, pool
  and routers, throwing a `StoreFailure`; `logIn(_:)`, `logOut()`, `currentPubkey()`,
  `subscribe(_:)`, `publish(_:)`, `publication(_:)`, `stopPublication(_:)`), `Filter`,
  `SubscribeBuilder` and `PublishBuilder` are objects whose builder steps return a changed copy
  (labels: A21). `Subscription` is not projected: a started subscription has no Swift job left, a
  bare one only warms the cache (the user ruled out "warming up of cache"), and `Feed` takes the
  unstarted builder, so neither `SubscribeBuilder.start()` nor `Subscription.close()` and `stop()`
  cross (the first draft had them). `publish(_:)` takes `fava-event-builder`'s `Publishable` as it is,
  `.builder(EventBuilder)` or `.event(Event)`; an `EventBuilder` is an object with `kind`,
  `setContent`, `tagPubkey`, `tagEvent`, `createdAt` and `reply`. `Filter`'s setters take what Rust's
  `Values` takes when a form exists: a list of ids, kinds, strings, coordinates or timestamps, and
  for the two key fields `authors` and `pubkeys` the enum `PublicKeyValues`: `.keys([PublicKey])`,
  `.live(LiveCurrentPubkey)`, the logged-in key as it changes, or `.query(PublicKeyQuery)`, the
  keys a query reads. `fava-follows`' `fava.follows(_:)` takes a `PublicKeyValues` and returns a
  `PublicKeyValues` (the `.query` case), so it goes in a filter as it is:
  `Filter().authors(fava.follows(.live(fava.currentPubkey())))`, with no `.query(...)` wrapped
  around it (built, step 4; the wrap was removed after review). `PublicKeyValues` implements
  Rust's `Values<PublicKey>`, so the projections that take one pass it on (`Filter.authors`,
  `follows`). `PublicKeyQuery` is the Swift-only object around `LiveQuery<PublicKey>`, which is
  generic and cannot be exported. Another crate's projection must name these two types and
  `LiveCurrentPubkey`, so they are `pub` in `fava::uniffi`, a public module with the feature on
  (the one exception to A2). `start()` on a `PublishBuilder` throws
  `PublishError` (a flat error, A8). A publication is a live `PublicationState` (A4): `record()` is
  the `PublicationRecord` object (`event()`, `session()`, `targets()`, `answers()` as a list of
  `AnswerFromRelay` since a map keyed by an object cannot cross, `routingFinished()`,
  `stopped()`, `isTerminal()`, `acceptedRelays()`, `unansweredRelays()`) and `signingError()` is
  a `SignError` object with `description()`. Routers are `outboxRouter(indexers:)`,
  `appRouter(relays:)` and `fallbackRouter()`, each a `PreparedRouter` object, and the pool is
  `FavaRelayPoolsBuilder(transport:)` with `reqDebounce(_:)`. Left out until an app needs them
  (none is a Swift wish yet): `Fava.query`, `Fava.sign` (A6), `Fava.decrypt`, `Fava.encrypt` and
  `Fava::with_encryption_store` (landed in `19a8f0ef`; decryption is a future that waits on a
  remote signer, so like `sign` it returns as a live value when an app reads private content, and
  the store is the app's port, A17), `Fava.relays`, `Fava.router::<R>()` and the routers'
  `add`/`remove`/`set`, `with_recent_check_capacity`, `Filter.custom_tags` and `snapshot`,
  bare `Subscription` (A18; `RelayRequest`, `Backfill`, `LiveRelayRequests`, and `LiveBackfill`
  are projected in `fava-subscriptions` and re-exported in `fava::uniffi` for `LatestSubscription`
  projections, A34), `Values` forms with no projected live value (a live kind list),
  the `content!` mentions and the tag, `id`, `pubkey` and `sig` setters of `EventBuilder`, which
  need `Tag` arguments. `fava-profile` projects `fava.profile(_:)`, a live `Profile?` with the
  readers `nameToShow`, `name`, `displayName`, `about`, `picture`, `banner`, `website`, `nip05`
  and `lud16` (editing is not projected), and `fava-follows` projects `fava.follows(_:)` only
  (`followed_keys` and `FollowList` are not).
- A20. **A feature hangs off `fava`, with one door** (the user's ruling, 2026-08-12: "we want to
  avoid having to pass around engine = ... in a million places"; feature APIs hang off the engine
  and never take `engine:`, recorded in `pads/swift-bindings-preferences.md`; the step 4 review
  applied it). Rust: an extension trait in the owning crate, `fava_profile::FavaProfile`
  (`fava.profile(key)`) and `fava_follows::FavaFollows` (`fava.follows(authors)`); the free
  functions `profile(&fava, key)` and `follows(&fava, authors)` are gone, with every caller
  (`examples/fava-repl` included, where `$fava.follows($me)` replaces `follows($fava, $me)`; the
  REPL's `Module::with_extension` adds methods to a type another module owns without making its
  name the module's). `Feed::new` takes no `Fava`, so it has nothing to hang. Swift: an
  `extension Fava` in the crate's `swift/` (`FavaProfile.swift`, `FavaFollows.swift`) is the
  public door, and the projected function is only its body. UniFFI 0.32.2 cannot make that
  function private, checked in its sources: `TopLevelFunctionTemplate.swift` writes `public func`
  and there is no option for another level; a method cannot be exported on an object another
  crate defines (the object would be declared a second time in the exporting crate's module);
  and `Config::rename` and `exclude` change names and presence, not visibility. So the export
  is named `packageProfile` and listed in the crate's `uniffi.toml`
  (`[bindings.swift] package_functions = ["packageProfile"]`), a key the repository's patched
  UniFFI adds (below), so the generated declaration is `package func packageProfile`.
  `fava-cli` rewrites nothing. The `Fava` target, where the extension lives, is in the same
  package and sees it; an app, in another package, does not (checked: a line in the fixture's
  test target that names `packageProfile` fails with "cannot find 'packageProfile' in scope").
  `bazel test --//:uniffi //crates/fava-cli:swift_visibility` keeps it so: it generates the Swift
  of `fixtures/swift-fava`'s static library and asserts `package func packageProfile` and
  `package func packageFollows` are declared and no `public func package*` is, so a UniFFI
  upgrade that drops the patch, or a `uniffi.toml` that loses its key, fails there.
  The generated declaration would otherwise be a second door next to the extension, with the
  `fava:` argument that the user asked to remove. The rule is in `fava-uniffi`'s README.
  **The UniFFI patch.** `third_party/uniffi_bindgen` is uniffi_bindgen 0.32.2 as published, plus
  one change (every changed line is marked `FAVA PATCH`): `Config` in
  `src/bindings/swift/gen_swift/mod.rs` gains `package_functions` (a set of Swift function names)
  and `function_keywords(name)`, and `TopLevelFunctionTemplate.swift` writes
  `config.function_keywords(func.name())` where it wrote `public func`. Cargo uses it through
  `[patch.crates-io]` in the root `Cargo.toml`; crate_universe reads the same `[patch]` for Bazel,
  so there is one copy. It corresponds to an upstream change that does not exist yet: a
  `[bindings.swift]` option to set the access level of generated top-level functions. When
  UniFFI has one, delete `third_party/uniffi_bindgen`, the `[patch]` and the `exclude`, and
  rename the key in the two `uniffi.toml` files.
- A21. **Argument labels follow the Swift API Design Guidelines, set per crate** (the user:
  "I don't know rust/kotlin/swift and I'm not familiar with its best practices, use your
  judgement"). UniFFI's `omit_argument_labels` is per module, so a crate's `uniffi.toml`
  (`[bindings.swift]`) sets it for all of that crate's functions, and `fava-cli swift` finds the
  files by writing a `[crate-roots]` table from Cargo's metadata for `uniffi_bindgen` (the
  library finds them itself only with a Cargo feature this command leaves off). `fava` omits them:
  nearly every call is one value that the method name already describes, so `Filter().kinds([1])
  .limit(50)`, `fava.subscribe([filter])`, `fava.publish(.builder(note))`, `fava.logIn(session)`,
  `.onRelays([relay])`. The cost is the one `Fava` initializer, `Fava(store, cache, pool,
  routers)`, whose four arguments are told apart by their types and which an app calls once.
  `fava-profile` omits them so that its live profile's `listen(_:)` is the shape `LiveSource`
  requires (the protocol's method is `listen(_:)` now), as every crate that declares a live value
  with `live!` must; a fixture crate that keeps labels conforms with a forwarding `listen(_:)`
  (`swift-pipeline`, `fava-uniffi-bench`). The other crates keep their labels, which read well
  where they are used: `Session.signer(signer:)`, `Feed(subscriptions:)`, `loadOlder(count:)`,
  `PublicKey.fromHex(text:)`, `sqliteEventStore(path:)`, `outboxRouter(indexers:)`.
- A22. **The name to show is Rust's** (the user, 2026-05-25 10:32: the presentation should say
  "hey, I want to render the name of the user, give me the name"; and 10:54: how a pubkey is
  shortened is the app's call). `Profile::name_to_show()` is `display_name`, else `name`
  (NIP-24), skipping a value that is empty or only whitespace, and `None` when neither has text.
  It parses the content once; the readers it replaces were called one after the other
  (`displayName() ?? name()`), each parsing the content, and each returned `Some("")` for an empty
  field, so a blank name was drawn. A `Profile` is the editing draft (`EventBuilder` inside), so
  the parse is not cached in it: the setters would have to clear a cache, and one parse per call
  is a row's whole cost. Swift draws `author?.nameToShow() ?? <the app's shortened npub>`, the
  shortening of `encode(.npub(key))` staying the app's line.
- A23. **`fava` reaches a view through the environment, and only there.** The app builds `Fava`
  once and sets it at the root, `.environment(\.fava, fava)`. `@Held` and `@Live` pass it to
  their closure; an action, such as the compose button of step 6, reads the same value in its
  handler, `@Environment(\.fava) private var fava`. An app keeps no other path to it for its
  views (a global, a `let` handed down, a model that holds it). The environment value is
  optional (`Fava?`), and the wrappers fail with the fix when it is `nil`. A non-optional value
  that fails in its default was tried and crashes at once: SwiftUI reads an environment key's
  default while installing a value. If step 6 writes the same `guard let fava` in three
  actions, the response is a wrapper that does it (the same `DynamicProperty` reading the same
  environment), not a second source of the value.
- A24. **Rows are read as an array inside `body`.** `List(rows)` over an `@Observable` collection
  of rows never redrew: SwiftUI reads a collection's elements after `body` returns, where
  Observation does not see the read, so the first (empty) list stayed on screen. The step 4
  screen had that fault and its test only built the view. `FeedRows.items` is the array, and
  `List(rows.items)` reads it inside `body`; `FeedRows` is therefore not a `Collection` (A5),
  and one way to read it remains. The screen test (`testAFeedScreenWithAuthorNamesDrawsItsRowsAndNames`)
  now reads back what was drawn: it waits for the list to have a row for each note (AppKit
  builds rows on its own schedule and tells nobody, the one place a test waits by looking),
  renders the list to pixels and recognizes the text with Vision. It asserts alice's name on
  each of her two rows (her `display_name` is empty, so `name_to_show` gives `name`), the three
  notes, bob's shortened npub (he has no profile) and no empty name. With `List(rows)` the same
  test finds an empty list.

- A25. **The showcase is built** (steps 5 and 6; corrected after review, step 7). `examples/fava-showcase/ios`
  is a SwiftUI app of two files (`ShowcaseApp.swift`, `Tabs.swift`) and XCUITests (`UITests/`),
  declared by `project.yml` (XcodeGen, A10); the native crate is `crates/fava-showcase-native`
  and has no code of its own beyond `pub use` lines. Four tabs of one `NavigationStack` each.
  **Home is always the seed npub's follows' feed**: `fava.follows(.keys([seed]))` with
  `.limit(50)`, a constant input that no log-in changes (the orchestrating session's decision,
  2026-11-06; it replaces "Home follows the logged-in key", under which a created key's Home went
  blank because the new key follows nobody). The same `NotesList` is Profile's notes
  (`.keys([key])`) and Account's own notes (`.live(fava.currentPubkey())`), so one view and one
  `@Held` serve three screens. A row navigates to the author's profile. `ProfileScreen` shows
  `nameToShow` and `about` of the author's live profile. **Account** draws from
  `fava.canSign()`, a live value of `fava` (A29): "Create a key" while the session cannot sign,
  and when it can, the own notes and a Compose sheet. The app keeps no log-in state of its own;
  at launch it logs in as the key file's key when the file exists, as the seed (read-only)
  otherwise. **Compose** publishes `EventBuilder().kind(1).setContent(text)` inside `do`/`catch`
  and shows a thrown `PublishError` (a failed first save of the record can happen at runtime), then
  the publication's live state: Rust's `signature()` text and one row per relay from
  `record().deliveries()` (A29). **Relays** shows `fava.openRequests()`, the REQs open across the
  pool (A29). Relaunch logs in from the key file and shows the notes from the SQLite cache.
  `fava.publication(id)` returns `Option`, because Rust accepts any id; for the id `start()` has
  just returned it cannot be `None` (`FavaPublications` never removes a record), so Compose assigns
  `published = fava.publication(id)` and draws the status when it is there.
- A26. **Routers: `[outboxRouter(indexers:), fallbackRouter(relays:)]`, as A15** (supersedes the
  earlier deviation that listed `appRouter`, which put `relay.damus.io` and `nos.lol` in every
  read and publication and so hid outbox routing; the user's rule in [Routing](routing.md),
  2026-09-10: the fallback is last and covers only what the outbox router left uncovered). Swift cannot reach the
  installed router to `add` to it (`Fava::router` is generic, A19), so the projection
  `fallbackRouter(relays:)` lists a `FallbackRouter` that starts with those relays (it is
  `FallbackRouter::build()` and `set(relays)`; Rust's `FallbackRouter` API is unchanged, as A29
  and A34 of [Routing](routing.md) rule: relays reach it through `add`, `remove` and `set`). The app's fallback relays are `wss://relay.damus.io` and
  `wss://nos.lol`; the indexers are `wss://purplepag.es` and `wss://relay.primal.net`. A created
  key has no kind 10002, so its note goes to the fallback relays only after the outbox router
  finds none.
- A27. **The non-UI Swift of the showcase**, in full: `ShowcaseApp.swift` (the seed npub and the
  `guard case .npub` that takes its key, the data directory with the `SHOWCASE_DATA_DIRECTORY`
  override the tests use, `keyFile`, the one `Fava` construction and its log-in) and, in
  `Tabs.swift` (a key file that is not a key leaves the app read-only as the seed and Account
  shows the error text, A28), the create-key handler (`generate`, `privateKeyBytes().write(to:)`, `logIn`, an
  error shown on failure), the Compose handler (`publish(...).start()`, an error shown on failure,
  `fava.publication(id)`), the short npub placeholder, one-line `Held` and `Live` closures, and
  `appearances.emitEvent` marking a row appearance for the scroll measurement. Nothing sorts,
  filters, dedupes, branches on a relay's or the signer's result, or formats event data, and
  nothing polls or sleeps. The branches A25 earlier listed (`RelayAnswer.message`, `sig() ??
  signingError ?? "unsigned"`) are gone: Rust gives the text (A29).
- A28. **The behavior tests.** `ShowcaseUITests` has four; the fourth writes a key file that is
  not a key, launches, and finds Home's rows, Account's error text and its "Create a key" button.
  The read half launches with an empty
  data directory, waits for a home row and for an author name that is not a shortened npub (a
  name Rust resolved from a kind 0), opens a profile and waits for its notes. The cancellation
  test reads the Relays tab's open REQs, opens a profile, sees the count rise, goes back and waits
  for it to return to what it was: leaving a profile closes its REQs. The full test creates a key,
  composes a note with a unique text, waits for a `signature` of 128 hex digits and a `delivery`
  row whose text contains `: accepted` (both are Rust's text, A29), closes the sheet, finds the
  note in the own notes, relaunches with the same directory and finds Compose and the note. Waits
  are `waitForExistence` and a polling `waitUntil` on what is drawn. The tests publish real notes
  with throwaway keys to real relays.
- A29. **Rust owns what the screens show of a publication, the session and the pool** (review of
  steps 5 and 6, 2026-11-06). `fava-publications`: `RelayAnswer` and `SignatureState` have
  `Display`; `PublicationRecord::deliveries()` lists each relay once with its answer or none;
  `RelayDelivery::status()` is `accepted`, `refused: <text>` or `waiting`;
  `PublicationState::signature_state()` is `Signed`, `Failed` or `Waiting`. The projection
  exposes `deliveries()` (relay and status) and `signature()`, and no longer `targets()`,
  `answers()` or `signingError()`. `fava`: `can_sign() -> Live<bool>` and, from `fava-relay-pools`,
  `open_requests() -> Live<usize>` (`Fava.openRequests()` in Swift), the sum of every relay's
  `subscriptions()`; the Relays tab is the one reader, and it is how a test outside the app's
  process reads the REQs. `live!` has `copy` and `clone` forms for plain `Copy` values and `Clone`
  UniFFI records/enums (A34). `fava-event-builder` omits
  argument labels (`EventBuilder().kind(1).setContent(text)`).
- A30. **Signposts.** The package times, on the main actor, `Observed.init`, `Observed.reread`
  and `FeedRows.apply` (with the batch's changed rows, k) as `os_signpost` intervals of subsystem
  `fava2.swift`; `FeedRows.apply` calls nothing in Rust, so its crossings are the one delivery
  that brought the batch. The app marks each row appearance (`fava2.showcase`), and the scroll
  test marks its phases and results (`fava2.uitest`). The p95 needs the whole sample, which
  XCTest's signpost metrics do not give, so `examples/fava-showcase/measure/signposts.py` reads
  them from `log stream`.
- A31. **A view makes one paging call; `@Live` takes a source the view holds (final fixes,
  2026-11-06).** The user ruled that `fava-feed` owns pagination; the first showcase copied the
  decision into its row code (`if rows.reachesBoundary(row) { rows.feed.loadOlder(count: 100) }`).
  Swift now has `FeedRows.appeared(_:pageSize:)`, which is `Feed.rowAppeared(createdAt:pageSize:)`
  ([fava-feed](feed.md) A24): the comparison with the boundary is Rust's, the page size is the
  app's explicit argument (no Swift default), and `Feed.boundary` and `LiveBoundary` are not
  projected. The hole of a list that fits the screen before any relay can page (no row appears
  again) is closed in Rust by remembering the oldest row that appeared with no boundary. `@Live`
  gains `init(_ source)` for a source the view already holds (a `LivePublication` a screen was
  given), keyed by the object's identity; the closure form stays for a source made from `Fava`.
  Both are one door each: the old `Live(ObjectIdentifier(x)) { _ in x }` is deleted.

- A32. **NIP-29 iPhone proof.** `fava-simple-groups` exposes the group operations the app needs
  through UniFFI. The group owns its NIP-29 tags and relay selection. Swift uses the ordinary
  reactive feed and publication APIs for the resulting reads and writes. A separate SwiftUI
  consumer opens a group on an isolated relay. A simulator run uses `nak` as a second client:
  it reads an app post from the relay and publishes an event the running app displays. The
  test report records the relay policy and the result of each exercised operation.

- A33. **Copy-builders for `FavaBuilder` and `OutboxRouterBuilder` (2026-12-02, [fava](fava.md)
  A56).** `FavaBuilder` replaces `Fava::uniffi_new`: `FavaBuilder(store, cache, pool)` chains
  `.routers(_:)` and `.recentCheckCapacity(_:)` (each returning a cloned copy, leaving the base
  untouched) and finishes with `try .build() -> Fava`. `OutboxRouterBuilder(indexers:)` replaces
  `outboxRouter(indexers:)`, chains `.authorMaxWriteRelays(max:)` (copy-builder), and finishes
  with `.build() -> PreparedRouter`. `fallbackRouter(relays:)` forwards directly to Rust's
  `FallbackRouter::build(relays)`.

- A34. **Relay/subscription lifecycle and per-relay `fava-simple-groups` state reads (2026-12-06,
  decision 4).** Every type is projected inside its owning crate behind its `uniffi` feature with
  push-based `LiveSource`/`Observed` reactivity and zero polling:
  - `fava-uniffi`: `fava_uniffi::live!` gains a `clone` arm (`($name, clone $value)`) for `Clone`
    UniFFI value types (records and enums such as `ReqProgress`) that cross by value rather than
    behind `Arc`.
  - `fava-relay`: adds `uniffi.toml` (`omit_argument_labels = true`), derives UniFFI directly on
    `Relay`, `Connection`, `ReqState`, `ReqProgress`, and `TransportError`, exposes
    `pub mod uniffi` with `Relay::{url, connection, connectError}`, `TransportError::description`,
    `LiveConnection`, `LiveConnectError`, and `LiveReqProgress`, and adds
    `crates/fava-relay/swift/LiveRelay.swift` (`LiveSource` conformances for those three live
    types).
  - `fava-subscriptions`: adds its own `uniffi` feature, `uniffi.toml` (`omit_argument_labels =
    true`), UniFFI derives on `Backfill` and `RelayRequest`, and `pub mod uniffi` exporting
    `RelayRequest::{relay, progress}` (keeping `filters` internal to Rust), `LiveBackfill`, and a
    dedicated `LiveRelayRequests` wrapper (returning `Vec<Arc<RelayRequest>>` on `snapshot()`,
    without adding a general list arm to `fava_uniffi::live!`), plus
    `crates/fava-subscriptions/swift/LiveRelayRequests.swift` (`LiveSource` conformances for
    `LiveBackfill` and `LiveRelayRequests`).
  - `fava`: enables `fava-relay/uniffi` and `fava-subscriptions/uniffi` under its `uniffi` feature
    and re-exports `LiveBackfill` and `LiveRelayRequests` in `fava::uniffi` so downstream crates
    projecting `LatestSubscription` need not depend on `fava-subscriptions` directly.
  - `fava-simple-groups`: removes eager group-wide `SimpleGroup.metadata(_:)`. Projects
    `SimpleGroup.relays()` and lazy per-relay `SimpleGroup.{metadata, admins, members}(_:)`
    returning `[SimpleGroup{Metadata,Admins,Members}Query]` in supplied relay order. Each query
    carries `relay()`, copy-builder option setters (`skipCache`, `closeOnEose`, `useRelays`,
    `withSession`, `acceptedStaleness`, `withoutAcceptedStaleness`, `groupable`), and `start() ->
    SimpleGroup{Metadata,Admins,Members}Subscription`. Each started subscription exposes
    `relay()`, `live() -> LiveSimpleGroup{Metadata,Admins,Members}`, `requests() ->
    LiveRelayRequests`, `backfill() -> LiveBackfill`, `close()`, and `stop()`. Snapshot objects
    (`SimpleGroupMetadata`, `SimpleGroupAdmins`, `SimpleGroupMembers`) expose `fromEvent(_:)`,
    `eventId()`, `relayPubkey()`, and their full decoded fields/entries (`SimpleGroupAdmin` record
    for admins; boolean getters `isPrivate`, `isRestricted`, `isHidden`, `isClosed`, `isLivekit`
    and raw `tags()` on metadata). `crates/fava-simple-groups/swift/LiveSimpleGroupState.swift`
    replaces `LiveSimpleGroupMetadata.swift` with `LiveSource` conformances for all three live
    snapshot types. `examples/fava-groups/ios/Sources/GroupScreen.swift` uses
    `group.metadata(fava)[0].start().live()`, and `fixtures/swift-fava` tests all three per-relay
    state reads and reactive lifecycle outcomes with zero polling.

## Design

### What crosses, and how

Every app-facing crate exports its own public API through UniFFI (A1); the app's native library
links the crates it chose; one generated Swift module holds them all. The Swift surface is the
Rust surface (A2):

| Rust | Swift |
|---|---|
| `Fava::builder(store, cache, pool).routers(routers).build()?` | `try FavaBuilder(store, cache, pool).routers(routers).build()`, from `jsonPublicationStore(directory:)`, `try sqliteEventStore(path:)`, `FavaRelayPoolsBuilder(transport: webSocketTransport())`, `[OutboxRouterBuilder(indexers:).build(), fallbackRouter(relays:)]` (A17, A21, A33) |
| `fava.log_in(session)`, `fava.log_out()` | `fava.logIn(.signer(signer: local.signer()))` or `.readOnly(key:)`, `fava.logOut()` (A9) |
| `fava.current_pubkey() -> Live<Option<PublicKey>>` | `fava.currentPubkey()`, a live object |
| `fava.start_signing(draft) -> Signing` | `fava.startSigning(draft)`, holding the handle while observing `status()` |
| `fava.active_session() -> Option<Session>` | `fava.activeSession()`, a snapshot for a multi-step operation |
| `LocalSigner::try_from` with decoded key bytes | `LocalSigner.fromPrivateKeyBytes(bytes:)` for stored bytes, or `LocalSigner.fromSecretKey(text:)` for nsec or hex input |
| `Filter::new().kinds([1]).authors(fava.current_pubkey())` | `Filter().kinds([1]).authors(.live(fava.currentPubkey()))` |
| `fava.subscribe(filter).on_change(f).start()` | none: the events reach Swift through a `Feed` (A18) |
| `Filter::new().kinds([1]).authors(fava.follows(fava.current_pubkey()))` | `Filter().kinds([1]).authors(fava.follows(.live(fava.currentPubkey())))` (A20) |
| `Feed::new([fava.subscribe(filter)])`, `.changes()`, `.load_older(n)` | `FeedRows(Feed(subscriptions: [fava.subscribe([filter])]))` (which listens), `rows.items`, `rows.appeared(row, pageSize: n)` for `feed.row_appeared(created_at, n)` (A31) |
| `fava.profile(key) -> Live<Option<Profile>>`, `profile.name_to_show()` | `fava.profile(key)`, a live object whose snapshot is a `Profile` or `nil`; `profile.nameToShow()` (A20, A22) |
| `fava.publish(builder).start()?` | `try fava.publish(.builder(builder)).start()` |
| `fava.publication(id) -> Option<Live<PublicationState>>` | `fava.publication(id)`, a live object |
| `group.{metadata,admins,members}(&fava) -> Vec<(RelayUrl, LatestQuery<T>)>` | `group.{metadata,admins,members}(fava)` -> `[SimpleGroup{Metadata,Admins,Members}Query]`, each `.start()` returning a subscription with `live()`, `requests()`, `backfill()`, `close()`, `stop()` (A34) |
| `RelayRequest::{relay, progress}`, `Relay::{url, connection, connect_error}`, `Backfill` | `RelayRequest` (`relay()`, `progress()`), `Relay` (`url()`, `connection()`, `connectError()`), `LiveRelayRequests`, `LiveBackfill`, `LiveReqProgress`, `LiveConnection`, `LiveConnectError` (A34) |
| `PublishError`, `fava_nip19::Error` | thrown Swift errors (A8) |
| `SignError` in `PublicationState` | `SignError`, an object with `description()` (A19) |

The Swift column's names are illustrative; every public name goes through the user's name review.
The rows of steps 3 and 4 are built and run by `fixtures/swift-fava`.

Events cross as handles and are read field by field (A3). A live value crosses as an object with
`snapshot()` and `listen(_:)` (A4); `fava-uniffi` provides the macro each crate uses to declare one
per value type. A feed crosses as its own `FeedChange` steps (A5).

```text
relay frame ─▶ fava-events ─▶ fava-observations ─ObservationChange─▶ fava-feed State::apply
                                                                          │ FeedChange
                         fava-feed projection task (drains all waiting) ◀─┘
                                   │ await listener.changed(batch)
                         Swift: MainActor FeedRows applies positions ─▶ SwiftUI diffs the ids (one hash
                                  and one comparison crossing per row, A5) and draws visible rows
```

### What the app developer writes

The app's native library (A10):

```toml
# examples/fava-showcase/crates/fava-showcase-native/Cargo.toml
[lib]
crate-type = ["staticlib"]

[dependencies]
fava = { workspace = true, features = ["uniffi"] }
fava-event-store-sqlite = { workspace = true, features = ["uniffi"] }
fava-publications-store-json = { workspace = true, features = ["uniffi"] }
fava-relay-pools = { workspace = true, features = ["uniffi"] }
fava-event-builder = { workspace = true, features = ["uniffi"] }
fava-transport-websocket = { workspace = true, features = ["uniffi"] }
fava-router-outbox = { workspace = true, features = ["uniffi"] }
fava-router-fallback = { workspace = true, features = ["uniffi"] }
fava-signer-local = { workspace = true, features = ["uniffi"] }
fava-feed = { workspace = true, features = ["uniffi"] }
fava-profile = { workspace = true, features = ["uniffi"] }
fava-follows = { workspace = true, features = ["uniffi"] }
fava-nip19 = { workspace = true, features = ["uniffi"] }
```

`fava-cli swift examples/fava-showcase/crates/fava-showcase-native --out examples/fava-showcase/ios/build`
builds the package the Xcode project depends on (A14).
Repository maintainers build and invoke `fava-cli` through `tools/bazelw run
//crates/fava-cli:fava-cli -- swift ...`, with absolute input/output paths. The packaging command
accepts the consumer app's Cargo native package and compiles it with Cargo; consumers supply no
Bazel project. This consumer packaging contract is separate from the repository build workflow.

The app's Swift. Everything outside `body` is the non-UI Swift; names illustrative:

```swift
import SwiftUI
import Fava

@main
struct ShowcaseApp: App {
    let fava: Fava = {
        let dir = URL.applicationSupportDirectory
        let indexers = ["wss://purplepag.es", "wss://relay.primal.net"].map { try! RelayUrl.parse(text: $0) }
        let fava = try! FavaBuilder(
            jsonPublicationStore(directory: dir.appending(path: "publications").path),
            try! sqliteEventStore(path: dir.appending(path: "events.sqlite").path),
            FavaRelayPoolsBuilder(transport: webSocketTransport())
        )
        .routers([OutboxRouterBuilder(indexers: indexers).build(), fallbackRouter(relays: [])])
        .build()
        if let key = try? Data(contentsOf: dir.appending(path: "private-key")) {
            fava.logIn(.signer(signer: try! LocalSigner.fromPrivateKeyBytes(bytes: key).signer()))
        } else if case .npub(let seed) = try! decode(text: seedNpub) {   // a real npub, hardcoded
            fava.logIn(.readOnly(key: seed))
        }
        return fava
    }()

    var body: some Scene {
        WindowGroup { Home().environment(\.fava, fava) }   // the one way a view gets fava (A23)
    }
}

struct Home: View {
    @Held var rows: FeedRows

    init() {
        // Nothing in Swift decides this feed: the follows of the logged-in key are a live value
        // in Rust, so the one input is a constant. A screen that takes a key passes the key.
        _rows = Held("home") { fava in
            FeedRows(Feed(subscriptions: [   // FeedRows applies the feed's FeedChanges (A5)
                fava.subscribe([Filter().kinds([1]).limit(50)
                    .authors(fava.follows(.live(fava.currentPubkey())))])
            ]))
        }
    }

    var body: some View {
        List(rows.items) { row in                // identity: the event's id (A5), never the offset
            NoteRow(event: row.event)
                .onAppear { rows.appeared(row, pageSize: 100) }
        }
    }
}

struct AuthorName: View {
    let key: PublicKey
    @Live var author: Profile?
    init(key: PublicKey) { self.key = key; _author = Live(key) { fava in fava.profile(key) } }

    var body: some View {
        // The name is Rust's; the shortened npub is the app's choice (A22).
        Text(author?.nameToShow() ?? String(((try? encode(value: .npub(key))) ?? "").prefix(12)))
    }
}
```

`fixtures/swift-fava/Tests/SwiftFavaTests/FeedScreen.swift` compiles and hosts this screen
(`FeedScreen(authors: [PublicKey])`, whose one input is the list of authors, with `NoteRow`
showing `AuthorName(key: event.pubkey())` and `event.content()`), and the test reads back what it
drew (A24), so what is written here is checked, not illustrative.

`FeedRows` holds the `Feed` and applies its `FeedChange`s; the first argument of `@Held` and
`@Live` is their inputs (A7). `NoteRow` shows `AuthorName(key: event.pubkey())`, a relative
time the app formats from `event.createdAt()`, and `event.content()`. Composing and publishing is one call, `try fava.publish(.builder(
EventBuilder().kind(1).setContent(text))).start()`, from a handler that reads
`@Environment(\.fava)` (A23), and the note appears at once in every matching
feed through the same live query (local-first). Creating a key is `LocalSigner.generate()`,
writing its `privateKeyBytes()` to the file and `fava.logIn`. A note's per-relay answers come from
`fava.publication(id)` and show Rust's text for each relay (A29).

The non-UI Swift is the app construction and key file and one call per action or live value. It
has two conditionals: whether the key file exists at launch (the app's storage), and the `guard
case .npub` that takes the key out of the decoded seed at the input edge. Nothing branches over
event data. The rest is SwiftUI.

What happens when `AuthorName` appears: `@Live` asks `fava-profile` for the key's live profile,
which subscribes to its kind 0; routing sends the request to the indexers and, once known, the
author's write relays; the row shows the short npub, then the name when the event arrives. When
the row is gone, `@Live`'s handle drops, `Listening` aborts, the live profile drops and its
subscription ends. That rests on `List` releasing a row's state once the row is far off screen,
which SwiftUI does not document (a `LazyVStack` keeps it); the scroll test counts subscriptions
opened per row and REQs left open to check it.

### The Swift that is not generated

All of it is platform idiom (A7). Its whole shape:

```swift
// crates/fava-uniffi/swift/Live.swift
public protocol LiveSource: AnyObject, Sendable {
    associatedtype Value
    func snapshot() -> Value
    func listen(_ listener: LiveListener) -> Listening
}

@MainActor @Observable
public final class Observed<Source: LiveSource> {
    public private(set) var value: Source.Value
    @ObservationIgnored private let source: Source
    @ObservationIgnored private var listening: Listening?
    public init(_ source: Source) {
        let wake = Wake<Source>()
        let listening = source.listen(wake)   // cursor first, so no change is lost (A4)
        self.source = source
        self.value = source.snapshot()
        self.listening = listening
        wake.observed = self
    }
    fileprivate func reread() { value = source.snapshot() }
}

@MainActor
private final class Wake<Source: LiveSource>: LiveListener {   // main-actor isolated, so Sendable
    weak var observed: Observed<Source>?
    func changed() async { observed?.reread() }
}
```

This file is built and tested (`fixtures/swift-pipeline`). A wake that lands before `observed` is set
hops to the main actor behind `init`, so it finds `observed` set.

`fava`'s `swift/` adds `@Held` and `@Live` (each a `@MainActor` property wrapper whose
`DynamicProperty` conformance is isolated to the main actor, with `@State` storage and the `fava`
from the environment; in `update()` it runs its closure only when it holds nothing yet or its
inputs differ from the ones it was built with) and the environment entry. `fava-feed`'s adds
`FeedRows`:

```swift
// crates/fava-feed/swift/FeedRows.swift
@MainActor @Observable
public final class FeedRows {
    public struct Row: Identifiable, Equatable {
        public let id: EventId
        public let event: Event
        public static func == (a: Row, b: Row) -> Bool { a.id == b.id && a.event === b.event }
    }
    @ObservationIgnored public let feed: Feed
    public private(set) var items: [Row] = []
    @ObservationIgnored private var listening: Listening?
    public init(_ feed: Feed) {
        self.feed = feed
        let wake = FeedWake()
        listening = feed.listen(listener: wake)   // the feed's queue exists when this returns
        wake.rows = self
    }
    fileprivate func apply(_ steps: [FeedChange]) {      // positions from fava-feed, applied as given
        for step in steps {
            for position in step.removed { items.remove(at: Int(position)) }
            for placed in step.inserted { items.insert(Row(id: placed.id, event: placed.event), at: Int(placed.index)) }
            for placed in step.updated { items[Int(placed.index)] = Row(id: placed.id, event: placed.event) }
        }
    }
}
```

`FeedWake` is the same weak, main-actor hop as `Wake` above, for `FeedListener.changed(steps:)`.
A crate that declares a live value with `live!` leaves its argument labels off (A21), so its
live types conform to `LiveSource` with one line in its crate's `swift/`. These
files compile in Swift 6 mode (A14), so the compiler checks their concurrency; none uses
`@unchecked Sendable` (`Wake` and `FeedWake` are `@MainActor`, which makes them `Sendable`). A file
that needs `@unchecked` states the reason in a comment beside it.

### Threads

Swift calls Rust from the main actor; every projected sync call returns without waiting on the
network: subscribing and publishing start work and return. Rust work runs on the runtime (A6) and
on fava-events' own thread. A wake reaches Swift through the listener and hops to the main actor;
the main actor reads one snapshot per wake, or applies one batch of `FeedChange`s. Starting an observation reads the cache on the
caller's thread (`fava-observations`), so each `AuthorName` that appears runs one SQLite read on
the main actor: a cached name is in the first frame, with no flicker, and the scroll test times
row creation to show what it costs.

### The showcase app

`examples/fava-showcase` (A10, A15) shows:

1. **Home**: the seeded account's follows' kind 1 notes, newest first, the 50 newest first
   (`.limit(50)`), new ones as they arrive, older pages when the last row appears; each row's
   author name loads because the row shows it.
2. **Profile**: tapping an author shows their profile and their notes, the same `Feed` with
   `authors(.keys([key]))`.
3. **Compose**: with a created key, a kind 1 note is published and appears in the account's own
   notes at once, unsigned until signed, then with each relay's answer as the relay sent it.
4. **Relaunch**: the app comes back logged in as the created key, its notes from the cache.

Stock SwiftUI, semantic colors, native navigation; no spinner: a missing name shows the short
npub, a missing feed shows an empty list that fills.

### Verification

The agent builds, runs and drives the app itself (XcodeBuildMCP), against real relays. Behavior
runs in the simulator; the performance gate runs on a connected iPhone, because the simulator runs
on the Mac's CPU and says little about a phone.

- **Behavior** (simulator): an XCUITest launches the app, waits for home rows from relays, opens a
  profile, creates a key, publishes a note, sees it at once and sees at least one relay's answer,
  terminates and relaunches the app, and finds itself logged in with the note shown.
- **Scroll performance** (iPhone): an XCUITest pages the home feed to at least 3,000 rows, then
  swipes fast up and down 50 times while new notes keep arriving from relays into the feed and
  into every author name on screen (the multiplexing the user measures first, A8 of
  [Product](product.md)). It runs twice: from an empty cache, and after a relaunch with the cache
  full. Pass marks: XCTest's scroll hitch time ratio under 5 ms/s (Apple's "good" band); p95
  main-actor time under 2 ms per feed update and under 1 ms per row creation, from `os_signpost`
  intervals around `FeedRows.apply`, `Observed.init` and `Observed.reread`. Each `FeedRows.apply`
  interval records the batch's changed rows, k, and its crossings: they must be k plus one call,
  never the loaded count. At the end, the rows' ids equal the feed's own list, read through a function of the test's
  native crate as `FeedRowsTests` does (A5), not through product API. It counts profile
  subscriptions opened
  per row appearance (one) and, through `fava.pool()` and each `Relay::subscriptions()`, the REQs
  open after the swiping: no more than the rows on screen need, given that the pool's debounce
  joins requests made together into one REQ.
- **No device attached**: the same tests run in the simulator and the results are recorded as
  simulator numbers, not as a pass; the device run is then still owed, and the report says so.
- **FFI costs**: the crossing microbenchmark (A3) is the repo bench `fava-uniffi-bench`, beside
  `fava-delivery-bench`. It covers single crossings, the wake latency of one change and its
  fan-out to 1, 100 and 1,000 `Observed` values, the first batch of 5,000 `FeedRows`, and `k` = 1,
  10 and 100 new rows at the head of a feed of about 5,000 (also 10 of 500 and 10 of 50,000) as
  `FeedRows` rows and as delivery to a listener that applies nothing, and the id diff of a list of
  5,000 rows when one note arrives (A5). It runs on the Mac now; on the iPhone it runs
  once an app hosts it (step 7).
- **No polling, no Swift logic**: the review checks the generated package's hand-written files
  against A7 and the app's Swift for timers, sleeps and Nostr data branching.
- **Rust owners**: each Rust API change (A13) has its own tests in its crate; the projections
  compile and run under Bazel with `--//:uniffi` on the
  host, and a macOS `swift test` (`fixtures/swift-pipeline`) crosses an event, a live wake and
  errors. A second macOS `swift test` (`fixtures/swift-fava`) does what an app does, through the
  one door Swift has (live values and feeds observed on the main actor; no hand-written listener
  or lock): `FeedRowsTests` applies a scripted run of `FeedChange` steps (insertions at every
  position, same-id upgrades, a deletion, two refilters) and ends with `FeedRows` equal to the
  feed's list (read through `listOfFeed`, a function of the fixture's native crate, A5);
  `HeldLiveTests` counts the closure runs of `@Held` and `@Live` in hosted views across parent
  re-renders and key changes (including a feed made again when its input changes) and reads back
  what the feed screen of this spec drew (A24); `AppFlowTests`,
  against the local `fava-local-relay` (`//:local-relay`, built over `fava-relay-server` and
  `fava-event-store-sqlite`), constructs a `Fava` with a SQLite cache on disk, the
  WebSocket transport and the outbox router, logs in with a generated key, shows a feed, publishes,
  and is pushed its note into the feed and the relay's `OK` into the publication's state, and a
  second client with a cache of its own is sent the note by the relay (the relay's echo to the
  publisher's own REQ is not visible through a feed, whose cache already holds the note). The whole
  proof today:

  ```sh
  cargo fmt --all --check
  cargo clippy --workspace --exclude e2e-support --all-targets -- -D warnings
  tools/bazelw build --config=clippy //crates/... //examples/... //fixtures/... //benchmarks/...
  tools/bazelw test //...
  tools/bazelw test --//:uniffi //...
  tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-pipeline" --out "$PWD/fixtures/swift-pipeline/build" --target aarch64-apple-darwin
  swift test --package-path fixtures/swift-pipeline
  tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/crates/fava-uniffi-bench" --out "$PWD/crates/fava-uniffi-bench/build" --target aarch64-apple-darwin
  swift run --package-path crates/fava-uniffi-bench -c release crossing-bench
  tools/bazelw build //:local-relay
  tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-fava" --out "$PWD/fixtures/swift-fava/build" --target aarch64-apple-darwin
  relay_bin="$(tools/bazelw cquery --output=files //:local-relay)"
  python3 fixtures/e2e-support/live/run-supervised.py --relay-bin "$PWD/$relay_bin" \
    -- env FAVA_RELAY_URL={relay} swift test --package-path fixtures/swift-fava
  ```

Results go in `docs/measurements/` with the device, build and date. Instruments' Time Profiler on
the device is the diagnostic when a mark fails.

### Build order (steps 1 to 7 are built; step 7's device run is owed)

Each step lands on master on its own.

1. Done (master `ee34447e`): `fava-profile`'s `profile(&fava, key)`, with tests and README (A13).
   `Event: Hash` is pending and built only when a step needs it.
2. Done: `fava-uniffi` (runtime, export attribute, live projection), the `uniffi` feature and the
   `--//:uniffi` Bazel flag, projections of `fava-primitives` and `fava-nip19`, `fava-cli swift`,
   and the crossing bench (`fava-uniffi-bench`); a macOS `swift test` (`fixtures/swift-pipeline`)
   crosses an event, errors, NIP-19 values and a live wake. It proves the pipeline on one thing
   first. The projection covers: the key, id, signature and relay URL objects (A16) with their
   throwing constructors, the timestamp, `Event`
   (every field, `coordinate`, `computeId`, `verify`), `Coordinate`, the three kind rules, and `fava-nip19`'s `Nip19`, `encode`, `decode`, `encodeEvent` and
   `encodePubkey`. Left out until an app needs them: `Tag` and `Tags` as arguments, the
   `KIND_*` constants (UniFFI exports no constants), `FilterSnapshot`, `PreparedEvent`,
   `matches_filter` and the `event_ids`-style mapping functions, which exist to feed Rust's
   `flat_map`. Run it with the commands in
   [`fixtures/swift-pipeline/README.md`](../../fixtures/swift-pipeline/README.md) and
   [`crates/fava-uniffi-bench/README.md`](../../crates/fava-uniffi-bench/README.md).
3. Done: projections of `fava` (construction, sessions, filters, subscribe, publish,
   publications) and the backends it is built from: `fava-event-store-sqlite`,
   `fava-publications-store-json`, `fava-transport-websocket`, `fava-relay-pools`' builder, the
   three routers, `fava-signer-local`, and what those take or return: `fava-event-builder`'s
   `EventBuilder` and `Publishable`, `fava-scope`'s `Session`, `fava-signer`'s `SignError`,
   and `fava-publications`' state, record, id, answers and errors. A17 to A19 are the design and
   list what is left out. Its subscription listeners and the `ObservationChange` projection that
   carried them were removed in step 4 after review (A18). The macOS `swift test`
   `fixtures/swift-fava` runs an app's flow against a local relay (Verification). Rust API
   changes made for it (A13): `PreparedRouter` is a `Clone` recipe, `PublicationStore for Arc<S>`,
   `FavaRelayPoolsBuilder` is `Clone`.
4. Done: `fava-feed`'s `FeedChange` delivery in Rust, with its tests and spec (A5), and then the
   projections of `fava-feed` (`Feed`, `FeedChange`, `FeedListener`, and `FeedRows` in Swift),
   `fava-profile` (`fava.profile(_:)`, `Profile`) and `fava-follows` (`fava.follows(_:)`, which
   returns the `PublicKeyValues` a filter takes); `@Held` and `@Live`; the removal of step 3's
   subscription listeners (A18). `fixtures/swift-fava` has the scripted `FeedRows` test, the
   `@Held`/`@Live` closure-count test, the drawn-screen test and the relay app flow;
   `fava-uniffi-bench` has the `FeedRows`, delivery and id-diff rows. The step 4 review's
   changes (A20 to A24) are done: features hang off `fava`, labels, `name_to_show`, no
   `Feed.events()`, no `Subscription`, `FeedRows` keeps its feed and has `items`, `@Held` and
   `@Live` require their inputs. Deviations from this spec as written: the `FeedChange` Swift
   record is a projection type (`usize` and tuples cannot cross); the listener task loops on
   `FeedChanges::next`; `Live<Value>` is generic over the value, not the source; `fava::uniffi`
   is public for three Swift-only types that `fava-follows` names (A19); the array move of a head
   insertion grows with the list (A5).
5. Done: `examples/fava-showcase`: read-only home and profile screens against real relays; the
   behavior test's read half (A25 to A28).
6. Done: keys, compose, publication answers, relaunch; the full behavior test. Signing without
   publishing (A6) is still pending: the showcase has no screen that needs it, so no UI was
   invented for it.
7. Built, simulator numbers only (2026-11-06): `ScrollUITests` and the signpost reader
   (A30); numbers in
   [`docs/measurements/swift-showcase-scroll-simulator.md`](../measurements/swift-showcase-scroll-simulator.md).
   `FeedRows.apply` p95 0.44 ms and `Observed.init` p95 0.10 ms against the marks of 2 ms and 1 ms.
   The 3,000 rows are reached on the simulator after the boundary paging (feed A23, A24) and
   fling-speed swipes (3,084 rows in 588 s from an empty cache, 3,094 in 672 s from a full one);
   the earlier stops at 1,926 and 613 were `fava-feed`'s last-row trigger, and then a swipe pace of
   about 1.3 row appearances a second against a 900 s cap. Not measured: the hitch ratio (the
   simulator records none), and the end-of-run
   check that the rows equal the feed's list (the test runs outside the app's process, and no
   product API exists for it; `FeedRowsTests` checks it in the fixture). The iPhone run is owed.
   Open REQs after the swiping: none left open, in a run that logged every relay's REQs (97 to
   100 from an empty cache, 46 to 54 from a full one). Every REQ counted had a holder; the feed
   heads, follow lists and relay lists were the same before and after, no page stayed open, and
   the difference is the kind 0 REQs of the author names held at each reading, other authors after
   the run. `List` holds about 4 rows past the screen, whose names keep their subscriptions: that
   many more than the rows on screen need, and it does not grow with swiping.
8. `fava-follows` follow and unfollow on the delta-publishing primitives (2026-08-19 20:50,
   [Product](product.md); its own design first), then a follow button in the showcase.

### Decisions

The three questions on the `/Users/pablofernandez/Work/fava2/pads/questions` pad (19 to 21) are answered (2026-11-06):

- **Handles** (A3): events cross as handles read field by field; no FlatBuffers, JSON or records.
- **Cargo feature per crate** (A1, A14): each crate's projection is in its `uniffi` module behind
  its `uniffi` feature, one Bazel target per crate with the `--//:uniffi` flag.

```rust
// crates/fava-profile/src/uniffi.rs, compiled only with the `uniffi` feature
#[fava_uniffi::export(name = "packageProfile")]   // package-visible; fava.profile(key) is the Swift door (A20)
fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey) -> Arc<LiveProfile> {
    LiveProfile::new(fava.profile(key))
}
```

- **Deltas now** (A5, A12): a feed crosses as `fava-feed`'s `FeedChange` steps, applied
  mechanically by `FeedRows`.
