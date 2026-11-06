# Swift bindings

How a Swift app uses fava2: each app-facing crate projects its own public API through UniFFI, a
Rust command packages an app's chosen crates as one Swift package, and an iOS app in `examples/`
proves it with real relays and real signed events. Nothing here is on master yet
([Product](product.md) A1).

## Requested

### The request

> make the swift bindings using ffi or uniffi or whatever is called, use digdig to read my preferences in terms of behavior of how I expected nmp / fava to behave in terms of makign iOS apps that are powered by it. Design, architect, no hacks, no bullshit, and make an ios app that showcases that things work

> ensure we don't end up repeating mistakes done in previous attempts of building this stuff -- ensure we don't end up with a ton of duplicated code that was supposed to be in rust to be duplicated in swift, and that performance is correct, etc, etc

2026-11-06, Claude Code session (exact id and UTC times unavailable). This greenlights native
code, which the 2026-08-19 15:05 message below held back ("Until I greenlight this"). The quotes
that follow were found with digdig in the NMP and fava v1 sessions, as the request asks; they are
about predecessor code, and each says how it carries.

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

## Assumptions

- A1. **One projection per crate, behind its `uniffi` feature** (the user's choice, 2026-11-06).
  Each app-facing crate exports its own public API through UniFFI, in the crate, compiled only
  with the crate's `uniffi` Cargo feature: `uniffi` is an optional dependency, and the projection
  is one `#[cfg(feature = "uniffi")] mod uniffi;`. No separate binding crate per crate and no
  central crate projecting the others. A crate's change and its projection's change land together,
  and a third-party crate projects itself the same way. A Rust app that does not turn the feature
  on compiles and sees none of it. The app's native crate turns it on for each crate it lists
  (A10). Cargo's feature unification means a workspace-wide `cargo build` with that native crate
  selected compiles the projections too; a per-crate build does not.
- A2. **The projection is the Rust API, not a second product.** A projected type, method or error
  has the Rust name (Swift casing aside) and the Rust meaning. A projection adds no behavior, no
  default, no convenience and no state: it makes generics concrete (`Live<Option<Profile>>`
  becomes one object), turns `impl Into<…>` and `impl Values<…>` into a UniFFI enum of the forms
  Rust accepts, and turns `self -> Self` builder steps into `Arc<Self> -> Arc<Self>` clones. When
  Swift needs something Rust apps also need, it is added to the owning crate's Rust API first and
  projected second (A13). The projection items live in the crate's feature-gated `uniffi` module,
  with Rust names prefixed `uniffi_` and renamed for Swift
  (`#[fava_uniffi::export(name = "profile")] fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey)
  -> Arc<LiveProfile>` beside the Rust `profile(&fava, key) -> Live<Option<Profile>>`). With the
  feature off they do not exist, so a Rust app sees one door.
- A3. **No payload format.** Events, profiles, lists and live values cross as UniFFI objects:
  a handle to the Rust value, whose fields Swift reads one call at a time. Nothing is serialized
  ahead of being read, so FlatBuffers, JSON and UniFFI records of events are all unused. Small
  values (keys, ids, timestamps, kinds, relay URLs, relay answers) cross as UniFFI values. Measured
  on the development Mac (Apple silicon, release build, UniFFI 0.32.2, Swift 6.4, one call each):
  an object handle 38 ns, a `u64` field 5 ns, a 280-byte `content` string 80 ns, a hex public key
  78 ns; a whole event as a UniFFI record 4,450 ns; 5,000 events as records 21 ms; a `Vec<u64>` of
  5,000 1.0 ms. A row that shows author, time and content costs about 0.2 µs of crossing; a UniFFI
  record copies every field of every event, 4.5 µs each, whether it is shown or not. FlatBuffers
  was not measured: it reads lazily on the Swift side, but Rust still encodes every field of every
  event into the buffer, a cost a handle never pays. These are Mac microbenchmarks from a scratch
  crate; build step 2 lands them in the repo, beside `fava-delivery-bench`, so they can be rerun
  on a device. The user chose handles over FlatBuffers (2026-11-06).
- A4. **Push through a listener.** A projected live value has `snapshot()` (the current value, a
  handle) and `listen(listener) -> Listening`. `listen` takes the `Changes` cursor before it
  returns, then starts one task on the projection runtime (A6) that awaits `Changes::changed` and
  then awaits the Swift listener's async `changed()`. Swift calls `listen` before its first
  `snapshot()`, so a change between the two gives a redundant wake instead of a lost one (a fresh
  cursor counts the current value as seen, `fava-live/src/lib.rs` `changes`). Dropping `Listening` aborts the task and releases the value, which ends the demand
  behind it. Several Rust changes during one Swift update give one wake: measured, 2,000 changes in
  a burst gave 10 main-actor updates, each simulating 1 ms of SwiftUI work. A wake already in flight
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
  insertions. This is new Rust API in `fava-feed`, specified and tested there (A13). Whether
  `events()` stays beside it is `fava-feed`'s decision, open in [fava-feed](feed.md).

  In Swift, `fava-feed`'s `swift/` holds the ordered array: an `@MainActor @Observable` `FeedRows`,
  a `RandomAccessCollection` of rows, each with the event's id (crossed once, in the change) and
  its `Event` handle. Its one method applies a batch of `FeedChange`s exactly as above:
  `remove(at:)`, `insert(_:at:)` and assignment at the given positions. It never sorts,
  deduplicates, filters or searches; a position it is given is the only thing that places a row. A
  row's identity is its id and it is equal to another row only with the same `Event` handle, so an
  upgraded event redraws its row and nothing else does. The projection's listener task drains
  every `FeedChange` waiting since the last call and hands them to Swift as one batch, so a burst
  is one main-actor update with k crossings for k changed rows, and SwiftUI then diffs ids already
  in Swift, with no crossing. Rust computes each position from its ordered set, O(position) per
  changed event. The Swift array is a copy of `fava-feed`'s order; it is kept by applying the
  owner's own steps and nothing else, and its Swift package test checks it equals `events()` after a
  scripted run of inserts, removals, upgrades and a refilter.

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
  (`Fava::new`, `SubscribeBuilder::start`, `PublishBuilder::start`, `Feed::new`) finds a runtime as
  it does in a Rust app. Listener tasks (A4) run on it; projected async calls (`Fava::sign`) spawn
  onto it and await the task. UniFFI's own `async_runtime = "tokio"` is not used: it polls on a
  second runtime of its own. Swift sees no runtime.
- A7. **Swift that is not generated** is limited to platform idiom and lives with the crate it
  serves, in that crate's `swift/` directory: `fava-uniffi`'s adapter that turns a live value into
  an `@Observable` read on the main actor; `fava-feed`'s `FeedRows`, which applies `FeedChange`s
  (A5); `fava`'s two SwiftUI property wrappers and environment entry; and one-line `LiveSource`
  conformances. `@Held(inputs) { fava in … }` keeps one projected object, such as a `Feed`, per
  view identity; `@Live(inputs) { fava in … }` keeps one `Observed` live value the same way. The
  closure runs only when the view has none yet or `inputs` changed (the key a row shows, for
  instance), never on a parent's body evaluation, so a re-rendered parent does not resubscribe and a
  reused view does not keep a stale key. Features keep Rust's shape, `profile(fava, key)` as in Rust's
  `profile(&fava, key)`: if features should hang off `fava` (the 2026-08-12 "own engine" request),
  that changes the Rust API first and Swift follows. None of it branches on Nostr data, names a kind, tag or relay,
  keeps state other than the current handle, or holds a timer. A line that would is a missing Rust
  API. Estimated size: about 80 lines in all.
- A8. **Errors.** Each Rust error type derives `uniffi::Error` where it is defined and reaches
  Swift as a thrown enum with the Rust variant names and the `Display` text; no mirror enum.
  Failures that happen later live in state, as in Rust: a signing failure is the publication's
  `signing_error`, a relay's refusal its answer text. A Rust panic crashes the app, as the user
  wants for bugs ("LET IT EXPLODE", 2026-08-15, [Product](product.md)): `fava-cli` builds the
  native library with `panic = "abort"`. Without it UniFFI turns a panic in a call into a catchable
  Swift error and Tokio swallows one in a task, so a dead listener would stop pushing silently.
- A9. **Signers and keys.** Swift logs in with a Rust signer (`fava-signer-local`) or a read-only
  key, through `Fava::log_in`. Where the key is kept is the app's: the showcase writes the 32
  private-key bytes (`LocalSigner::private_key_bytes`) to a file in its Application Support
  directory and logs in from them at launch (`TryFrom<[u8; 32]>`, projected as a constructor), so a
  relaunch is still logged in. The seed account is a real npub in source, as the user asked
  ("real, hardcoded bech32 entities", 2026-07-12), decoded at the edge with `fava_nip19::decode`;
  a short npub is `fava_nip19::encode(&Nip19::Npub(key))`. Swift does not implement `Signer` until a signer needs an Apple API;
  Secure Enclave keys are P-256 and cannot sign Nostr events, so no such signer is planned.
- A10. **Layout.** The iOS app is `examples/fava-showcase/`: `ios/` holds the SwiftUI app and its
  declarative project (`project.yml` for XcodeGen; the `.xcodeproj` is generated, not committed),
  and `crates/fava-showcase-native/` holds the app's native library: a `Cargo.toml` that lists the
  fava2 crates the app uses and a `lib.rs` of `pub use` lines that link them. That manifest is the
  app's feature declaration (2026-08-11); there is no other config file. XcodeGen is one tool
  outside Rust, against the user's dislike of required tools ("why is python required at all?",
  2026-08-12); the alternatives are committing the `.xcodeproj` (merge noise on every change) or
  `fava-cli` writing the project (Xcode's format inside the CLI). XcodeGen is installed here and
  the choice can change without touching anything else.
- A11. **New crates.** `fava-uniffi` owns what every projection shares: the runtime and export
  attribute (A6), the live-value projection (A4), and its Swift adapter. `fava-cli` is the Rust
  command that packages a native library for Swift (2026-08-12 "first-class … cli (in rust)"; no
  Python). The user's choice of a Cargo feature per crate (A1) settles where projections live;
  that these two crates exist follows from it, since every feature-gated projection needs the
  shared runtime and something must package them.
- A12. **Decided: deltas** (2026-11-06). A5 is the design.
- A13. **Rust API changes the bindings need**, each in its owning crate, specified and tested there:
  - Done: `fava-profile`'s `profile(fava: &Fava, key) -> Live<Option<Profile>>` (master
    `ee34447e`; [fava-profile](profile.md) A15). It is one `fava.subscribe` of the key's kind 0
    with an `on_change` that keeps the newest event in a `fava_live::Value`, held by the returned
    `Live`; dropping the last view sends CLOSE. It does not use `fava-feed`, which forces
    `groupable(false)` and no accepted staleness, so many names on screen would not share REQs.
  - `fava-feed`: the `FeedChange` delivery of A5, from `State::apply` and `State::release`.
  - Pending, not on master: `Event` derives `Hash` (today `PartialEq, Eq` only,
    `fava-primitives/src/lib.rs`). With deltas Swift rows compare by id and handle, so no step
    needs it yet; it is built when one does.
  - `fava-follows`: a follow and unfollow operation that applies the change to the account's latest
    contact list, so a button only calls it (2026-07-13), built on the delta-publishing primitives
    the user asked for ("a crate that is able to provide this nip02.follow(bob) …", 2026-08-19
    20:50, [Product](product.md)). It needs its own design (what a follow does before the latest
    list has arrived) and is not in the first showcase.
  - None for `fava-live`: a pull plus a wake-only cursor is the shape FFI wants (A4).
- A14. **Build.** `fava-cli` builds the native library with Cargo for `aarch64-apple-ios` and
  `aarch64-apple-ios-sim`, generates Swift with `uniffi_bindgen` in library mode, writes one
  module map that declares one C module per crate, and emits a Swift package: `FavaFFI.xcframework`
  (the static libraries and headers) and a `Fava` target with every generated file and every linked
  crate's `swift/` files. Generated files are build output, never committed. The generated Swift
  compiles in Swift 5 language mode (Swift 6 mode rejects UniFFI 0.32.2's async callback code);
  the app itself uses Swift 6. `fava-cli` turns no feature on itself: it builds the app's native
  crate, whose `Cargo.toml` turns `uniffi` on for each crate it lists, so the feature set is
  declared once, in that manifest.

  Bazel keeps one `:lib` target per crate. Its `crate_features` and its optional `uniffi`
  dependency are a `select` on one repository flag, `--//:uniffi`, so a crate has the same two
  configurations under Bazel as under Cargo, with one name: `bazel test //...` builds and tests
  without the projections, and `bazel test --//:uniffi //...` builds them on the host and runs
  their Rust tests. Verification runs both; Cargo's equivalent is `--features uniffi`. Build step
  2 confirms how `crate_universe` reports the optional dependency, since the workspace's feature
  unification may list it as an ordinary dependency, and the `select` covers either. The iOS
  libraries come from Cargo through `fava-cli`, since Bazel here builds only
  `aarch64-apple-darwin`. `rust-toolchain.toml` lists the two iOS targets. Checked on 2026-11-06:
  every app-facing crate cross-builds for `aarch64-apple-ios-sim`; two UniFFI crates linked into
  one static library and compiled into one Swift module with per-crate module maps ran on macOS.
- A15. **The showcase seeds real data.** It starts read-only as one real, hardcoded npub with a
  large follow list, routes through `OutboxRouter` with only `wss://purplepag.es` and
  `wss://relay.primal.net` as indexers (2026-07-12) and `FallbackRouter`, and shows that account's
  follows' notes. Creating a key turns it into a signing session that publishes real signed notes
  where routing sends them.

## Design

### What crosses, and how

Every app-facing crate exports its own public API through UniFFI (A1); the app's native library
links the crates it chose; one generated Swift module holds them all. The Swift surface is the
Rust surface (A2):

| Rust | Swift |
|---|---|
| `Fava::new(store, cache, pool, routers)` | `try Fava(publicationStore:eventCache:pool:routers:)` |
| `fava.log_in(signer)`, `fava.log_out()` | `fava.logIn(.signer(…))`, `fava.logOut()` |
| `fava.current_pubkey() -> Live<Option<PublicKey>>` | `fava.currentPubkey()`, a live object |
| `Filter::new().kinds([1]).authors(follows(&fava, fava.current_pubkey()))` | `Filter().kinds([1]).authors(.query(follows(fava, .live(fava.currentPubkey()))))` |
| `Feed::new([fava.subscribe(filter)])`, `.events()`, `.load_older(n)` | `Feed([fava.subscribe([filter])])`, `.events()`, `.loadOlder(n)` |
| `fava.publish(builder).start()?` | `try fava.publish(.builder(builder)).start()` |
| `fava.publication(id) -> Option<Live<PublicationState>>` | `fava.publication(id)`, a live object |
| `PublishError`, `SignError`, `fava_nip19::Error` | thrown Swift enums (A8) |

The Swift column's names are illustrative; every public name goes through the user's name review.

Events cross as handles and are read field by field (A3). A live value crosses as an object with
`snapshot()` and `listen(_:)` (A4); `fava-uniffi` provides the macro each crate uses to declare one
per value type. A feed crosses as its own `FeedChange` steps (A5).

```text
relay frame ─▶ fava-events ─▶ fava-observations ─ObservationChange─▶ fava-feed State::apply
                                                                          │ FeedChange
                         fava-feed projection task (drains all waiting) ◀─┘
                                   │ await listener.changed(batch)
                         Swift: MainActor FeedRows applies positions ─▶ SwiftUI diffs ids in Swift, draws visible rows
```

### What the app developer writes

The app's native library (A10):

```toml
# examples/fava-showcase/crates/fava-showcase-native/Cargo.toml
[lib]
crate-type = ["staticlib"]

[dependencies]
fava.workspace = true
fava-event-store-sqlite.workspace = true
fava-publications-store-json.workspace = true
fava-transport-websocket.workspace = true
fava-router-outbox.workspace = true
fava-router-fallback.workspace = true
fava-signer-local.workspace = true
fava-feed.workspace = true
fava-profile.workspace = true
fava-follows.workspace = true
fava-nip19.workspace = true
```

`fava-cli swift examples/fava-showcase/crates/fava-showcase-native --out examples/fava-showcase/ios/build`
builds the package the Xcode project depends on (A14).

The app's Swift. Everything outside `body` is the non-UI Swift; names illustrative:

```swift
import SwiftUI
import Fava

@main
struct ShowcaseApp: App {
    let fava: Fava = {
        let dir = URL.applicationSupportDirectory
        let fava = try! Fava(
            publicationStore: JsonPublicationStore(directory: dir.appending(path: "publications")),
            eventCache: try! SqliteEventStore(path: dir.appending(path: "events.sqlite")),
            pool: FavaRelayPools.builder(transport: WebSocketTransport()),
            routers: [OutboxRouter.build(indexers: ["wss://purplepag.es", "wss://relay.primal.net"]),
                      FallbackRouter.build()])
        if let key = try? Data(contentsOf: dir.appending(path: "private-key")) {
            fava.logIn(.signer(try! LocalSigner(privateKeyBytes: key)))
        } else if case .npub(let seed) = try! decode(seedNpub) {   // a real npub, hardcoded
            fava.logIn(.readOnly(seed))
        }
        return fava
    }()

    var body: some Scene {
        WindowGroup { Home().environment(\.fava, fava) }
    }
}

struct Home: View {
    @Held({ fava in Feed([fava.subscribe([Filter().kinds([1]).limit(50)
        .authors(.query(follows(fava, .live(fava.currentPubkey()))))])]) })
    var feed: Feed

    var body: some View { Notes(feed: feed) }
}

struct Notes: View {
    let feed: Feed
    @Held var rows: FeedRows
    init(feed: Feed) {
        self.feed = feed
        _rows = Held(ObjectIdentifier(feed)) { _ in FeedRows(feed) }   // applies feed's FeedChanges (A5)
    }

    var body: some View {
        List(rows) { row in                      // identity: the event's id (A5), never the offset
            NoteRow(note: row.event)
                .onAppear { if row.id == rows.last?.id { feed.loadOlder(100) } }
        }
    }
}

struct AuthorName: View {
    let key: PublicKey
    @Live var profile: Profile?
    init(_ key: PublicKey) { self.key = key; _profile = Live(key) { profile(fava: $0, key: key) } }

    var body: some View {
        Text(profile?.displayName() ?? profile?.name() ?? String(try! encode(.npub(key)).prefix(12)))
    }
}
```

The `Feed` is held as in Rust, and `FeedRows` applies its `FeedChange`s; the first argument of
`@Held` and `@Live` is their inputs (A7). `NoteRow` shows `AuthorName(note.pubkey())`, a relative
time the app formats from `note.createdAt()`, and `note.content()`. Composing and publishing is one call, `try fava.publish(.builder(
EventBuilder().kind(1).setContent(text))).start()`, and the note appears at once in every matching
feed through the same live query (local-first). Creating a key is `LocalSigner.generate()`,
writing its `privateKeyBytes()` to the file and `fava.logIn`. A note's per-relay answers come from
`@Live(id) { $0.publication(id) }` and show each relay's text verbatim.

The non-UI Swift is the app construction and key file (about 15 lines) and one call per action
or live value. It has two conditionals: whether the key file exists, and the `case .npub` that
takes the key out of the decoded seed at the input edge. Nothing branches over event data. The
rest is SwiftUI.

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
    func listen(listener: LiveListener) -> Listening
}

@MainActor @Observable
public final class Observed<Source: LiveSource> {
    public private(set) var value: Source.Value
    @ObservationIgnored private let source: Source
    @ObservationIgnored private var listening: Listening?
    public init(_ source: Source) {
        self.source = source
        let wake = Wake<Source>()
        listening = source.listen(listener: wake)   // cursor first, so no change is lost (A4)
        value = source.snapshot()
        wake.observed = self
    }
    fileprivate func reread() { value = source.snapshot() }
}

private final class Wake<Source: LiveSource>: LiveListener, @unchecked Sendable {
    weak var observed: Observed<Source>?
    func changed() async { await MainActor.run { observed?.reread() } }
}
```

`fava`'s `swift/` adds `@Held` and `@Live` (each a `DynamicProperty` with `@State` storage and the
`fava` from the environment; in `update()` it runs its closure only when it holds nothing yet or
its inputs differ from the ones it was built with) and the environment entry. `fava-feed`'s adds
`FeedRows`:

```swift
// crates/fava-feed/swift/FeedRows.swift
@MainActor @Observable
public final class FeedRows: RandomAccessCollection {
    public struct Row: Identifiable, Equatable {
        public let id: EventId
        public let event: Event
        public static func == (a: Row, b: Row) -> Bool { a.id == b.id && a.event === b.event }
    }
    public private(set) var rows: [Row] = []
    @ObservationIgnored private var listening: Listening?
    public init(_ feed: Feed) { listening = feed.listen(listener: FeedWake(self)) }
    fileprivate func apply(_ batch: [FeedChange]) {      // positions from fava-feed, applied as given
        for change in batch {
            for i in change.removed { rows.remove(at: Int(i)) }
            for e in change.inserted { rows.insert(Row(id: e.id, event: e.event), at: Int(e.index)) }
            for e in change.updated { rows[Int(e.index)] = Row(id: e.id, event: e.event) }
        }
    }
    public var startIndex: Int { 0 }
    public var endIndex: Int { rows.count }
    public subscript(i: Int) -> Row { rows[i] }
}
```

`FeedWake` is the same weak, main-actor hop as `Wake` above. Each projected live type
conforms to `LiveSource` with one line in its crate's `swift/`. The generated code compiles in
Swift 5 mode (A14), so the compiler does not check this file's `@unchecked Sendable`; review does.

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
  never the loaded count. At the end, the rows' ids equal `feed.events()`'s. It counts profile
  subscriptions opened
  per row appearance (one) and, through `fava.relays()` and each `Relay::subscriptions()`, the REQs
  open after the swiping: no more than the rows on screen need, given that the pool's debounce
  joins requests made together into one REQ.
- **No device attached**: the same tests run in the simulator and the results are recorded as
  simulator numbers, not as a pass; the device run is then still owed, and the report says so.
- **FFI costs**: the crossing microbenchmark (A3) is a repo bench beside `fava-delivery-bench` and
  runs on the Mac and on the iPhone.
- **No polling, no Swift logic**: the review checks the generated package's hand-written files
  against A7 and the app's Swift for timers, sleeps and Nostr data branching.
- **Rust owners**: each Rust API change (A13) has its own tests in its crate; the projections
  compile and run under Bazel with `--//:uniffi` and under Cargo with `--features uniffi` on the
  host, and a macOS `swift test` crosses an event, a live wake and a scripted `FeedChange` run
  whose `FeedRows` must equal `events()`.

Results go in `docs/measurements/` with the device, build and date. Instruments' Time Profiler on
the device is the diagnostic when a mark fails.

### Build order (not met by master)

Each step lands on master on its own.

1. Done (master `ee34447e`): `fava-profile`'s `profile(&fava, key)`, with tests and README (A13).
   `Event: Hash` is pending and built only when a step needs it.
2. `fava-uniffi` (runtime, export attribute, live projection), the `uniffi` feature and the
   `--//:uniffi` Bazel flag, projections of `fava-primitives` and `fava-nip19`, `fava-cli swift`,
   and the crossing bench; a macOS `swift test` crosses an event and a live wake. Proves the
   pipeline on one thing first.
3. Projections of `fava` (construction, sessions, filters, subscribe, publish, publications) and
   the backends it is built from: `fava-event-store-sqlite`, `fava-publications-store-json`,
   `fava-transport-websocket`, the routers, `fava-signer-local`.
4. `fava-feed`'s `FeedChange` delivery in Rust, with its tests and spec (A5); then projections of
   `fava-feed` (with `FeedRows`), `fava-profile`, `fava-follows`; `@Held` and `@Live`.
5. `examples/fava-showcase`: read-only home and profile screens against real relays; the behavior
   test's read half.
6. Keys, compose, publication answers, relaunch; the full behavior test.
7. The scroll test and its measurements on the iPhone; fixes land in the owning crate.
8. `fava-follows` follow and unfollow on the delta-publishing primitives (2026-08-19 20:50,
   [Product](product.md); its own design first), then a follow button in the showcase.

### Decisions

The three questions on the `/Users/pablofernandez/Work/fava2/pads/questions` pad (19 to 21) are answered (2026-11-06):

- **Handles** (A3): events cross as handles read field by field; no FlatBuffers, JSON or records.
- **Cargo feature per crate** (A1, A14): each crate's projection is in its `uniffi` module behind
  its `uniffi` feature, one Bazel target per crate with the `--//:uniffi` flag.

```rust
// crates/fava-profile/src/uniffi.rs, compiled only with the `uniffi` feature
#[fava_uniffi::export(name = "profile")]
pub fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey) -> Arc<LiveProfile> {
    LiveProfile::new(crate::profile(fava, key))
}
```

- **Deltas now** (A5, A12): a feed crosses as `fava-feed`'s `FeedChange` steps, applied
  mechanically by `FeedRows`.
