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

## Assumptions

- A1. **One projection per crate.** Each app-facing crate exports its own public API through
  UniFFI, in the crate, with `uniffi` as an ordinary dependency: no Cargo feature, no separate
  binding crate per crate, no central crate that projects every other one. A crate's change and
  its projection's change land together, and a third-party crate projects itself the same way.
  The alternatives, a `uniffi` Cargo feature per crate or one binding crate that projects every
  app-facing crate, are weighed in the decision requests. Open as a boundary decision: the user
  reserved new boundaries (A11).
- A2. **The projection is the Rust API, not a second product.** A projected type, method or error
  has the Rust name (Swift casing aside) and the Rust meaning. A projection adds no behavior, no
  default, no convenience and no state: it makes generics concrete (`Live<Option<Profile>>`
  becomes one object), turns `impl Into<…>` and `impl Values<…>` into a UniFFI enum of the forms
  Rust accepts, and turns `self -> Self` builder steps into `Arc<Self> -> Arc<Self>` clones. When
  Swift needs something Rust apps also need, it is added to the owning crate's Rust API first and
  projected second (A13). The projection items live in one `uniffi` module per crate, marked
  `#[doc(hidden)]`, with Rust names prefixed `uniffi_` and renamed for Swift
  (`#[uniffi::export(name = "profile")] fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey) ->
  Arc<LiveProfile>` beside the Rust `profile(&fava, key) -> Live<Option<Profile>>`). They are
  still public Rust items, so a Rust app can see a second door to the same job (`LiveProfile`, the
  `Arc<Self>` builder steps, the enums that stand in for `Values`); the module and the prefix keep
  them out of the documented API, and a reviewer refuses any Rust caller of them.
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
  crate; build step 1 lands them in the repo, beside `fava-delivery-bench`, so they can be rerun
  on a device. Open: the
  user asked for FlatBuffers (2026-05-26, 2026-07-10) and never said whether UniFFI replaces them;
  this is the recommendation in the first decision request.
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
- A5. **A live list of events: snapshots first, deltas if the measurement says so.**
  `Feed::events()` is `Live<Vec<Arc<Event>>>`. Two ways to bring it to SwiftUI, with n the loaded
  events and k the ones that changed:
  - **Snapshot.** Each wake hands Swift one `Events` handle to the new Rust `Arc<Vec<Arc<Event>>>`,
    read as a `RandomAccessCollection`. SwiftUI then reads every element's id to diff: n crossings
    per update on the main actor. With the id as the event id's hex string and a Swift object per
    element that is about 120 ns each (0.6 ms for 5,000, Mac); with an index-based collection whose
    `Identifiable` id is a `UInt64` read by index (`id(at:)`, the first 8 bytes of the event id) it
    is about 13 ns each (65 µs for 5,000), and the `Event` object is fetched only for rows SwiftUI
    builds. Rust also rebuilds the ordered `Vec` in `list()` on each read after a change, O(n log n)
    over its `BTreeMap`. A whole-list call is no faster: `Vec<u64>` of 5,000 took 1.0 ms.
  - **Deltas.** fava2's Rust already works in deltas (`ObservationChange` carries added, updated
    and removed events, which `fava-feed` folds into its ordered set). `fava-feed` would publish the
    positional changes too, Swift applies them to an array of ids and handles it holds: k crossings
    per update, then SwiftUI's O(n) diff over ids already in Swift, with no crossing. The cost is
    an ordered list in Swift kept in step with `fava-feed`'s, and a new delivery shape in
    `fava-feed`.
  The first implementation is the index-based snapshot, because it adds nothing to `fava-feed`;
  build step 7 measures the whole update on a device and decides (A12). Either way SwiftUI builds
  only the visible rows. Rows compare by value: UniFFI returns a new Swift object for each handle,
  so `Event` exports `Eq` and `Hash` (A13). The list holds what the head first read (its `limit`),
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
  an `@Observable` read on the main actor and the `RandomAccessCollection` conformance of
  `Events`; `fava`'s two SwiftUI property wrappers and environment entry; and one-line `LiveSource`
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
- A11. **New crates.** `fava-uniffi` owns what every projection shares: the runtime (A6), the
  live-value projection (A4), the `Events` list (A5), and their Swift adapters. `fava-cli` is the
  Rust command that packages a native library for Swift (2026-08-12 "first-class … cli (in
  rust)"; no Python). Both are new boundaries; open until the user confirms them.
- A12. **Open: list deltas or list snapshots.** A5 builds the index-based snapshot first; the
  user's 2026-06-13 words lean to deltas, and the device measurement of build step 7 decides
  unless the user rules first. The decision request is in the last section.
- A13. **Rust API changes the bindings need**, each in its owning crate, specified and tested there:
  - `fava-profile`: a live profile of a key, `profile(&fava, key) -> Live<Option<Profile>>`,
    which subscribes to the key's kind 0 under routing and ends its subscription when the last view
    drops. [fava-profile](profile.md) A9 excluded it; the 2026-05-25 words require it, for Rust
    apps as much as Swift.
  - `fava-primitives`: `Event` derives `Hash` (today `PartialEq, Eq` only,
    `fava-primitives/src/lib.rs`), so its projection gives Swift `Hashable` (A5).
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
  the app itself uses Swift 6. Bazel builds and tests every crate, projections included, on the
  host; the iOS libraries come from Cargo through `fava-cli`, since Bazel here builds only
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
per value type. A live list is, in the first build, one `Events` snapshot per change (A5).

```text
relay frame ─▶ fava-events ─▶ fava-observations ─▶ fava-feed Value::set
                                                         │ wake (coalesced)
                         fava-uniffi listener task ◀─────┘
                                   │ await listener.changed()
                         Swift: MainActor reads events.snapshot()  ─▶ SwiftUI diffs ids, draws visible rows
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
    @Live var notes: Events
    init(feed: Feed) {
        self.feed = feed
        _notes = Live(ObjectIdentifier(feed)) { _ in feed.events() }   // as Rust: feed.events()
    }

    var body: some View {
        List(notes) { note in                    // identity: the event's id (A5), never the offset
            NoteRow(note: note)
                .onAppear { if note == notes.last { feed.loadOlder(100) } }   // Eq from Rust (A13)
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

The `Feed` is held as in Rust and its events observed as in Rust, `feed.events()`; the first
argument of `@Live` is its inputs (A7). `NoteRow` shows `AuthorName(note.pubkey())`, a relative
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
its inputs differ from the ones it was built with) and the environment entry; `fava-uniffi`'s adds
`extension Events: RandomAccessCollection`, indexed, with `id(at:)` as the element identity (A5). Each projected live type
conforms to `LiveSource` with one line in its crate's `swift/`. The generated code compiles in
Swift 5 mode (A14), so the compiler does not check this file's `@unchecked Sendable`; review does.

### Threads

Swift calls Rust from the main actor; every projected sync call returns without waiting on the
network: subscribing and publishing start work and return. Rust work runs on the runtime (A6) and
on fava-events' own thread. A wake reaches Swift through the listener and hops to the main actor;
the main actor reads one snapshot per wake. Starting an observation reads the cache on the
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
  intervals around `Observed.init` and `Observed.reread`. It counts profile subscriptions opened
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
  compile and run under Bazel on the host, with a macOS `swift test` that crosses an event and a
  live wake.

Results go in `docs/measurements/` with the device, build and date. Instruments' Time Profiler on
the device is the diagnostic when a mark fails.

### Build order (not met by master)

Each step lands on master on its own. Step 1 needs nothing from the user; step 2 and later wait for
the answers on the new crates and projection placement (A1, A11).

1. `fava-profile`: `profile(&fava, key)` in Rust, with tests and README; `Event` derives `Hash`
   (A13). Useful to Rust apps on its own.
2. `fava-uniffi` (runtime, export attribute, live projection, `Events`), projections of
   `fava-primitives` and `fava-nip19`, `fava-cli swift`, and the crossing bench; a macOS
   `swift test` crosses an event and a live wake. Proves the pipeline on one thing first.
3. Projections of `fava` (construction, sessions, filters, subscribe, publish, publications) and
   the backends it is built from: `fava-event-store-sqlite`, `fava-publications-store-json`,
   `fava-transport-websocket`, the routers, `fava-signer-local`.
4. Projections of `fava-feed`, `fava-profile`, `fava-follows`; `@Held` and `@Live`.
5. `examples/fava-showcase`: read-only home and profile screens against real relays; the behavior
   test's read half.
6. Keys, compose, publication answers, relaunch; the full behavior test.
7. The scroll test and its measurements on the iPhone; snapshots or deltas is settled here (A12);
   fixes land in the owning crate.
8. `fava-follows` follow and unfollow on the delta-publishing primitives (2026-08-19 20:50,
   [Product](product.md); its own design first), then a follow button in the showcase.

### Decision requests

These are open (A1, A3, A11, A12) and go on the `fava2/questions` pad as decision requests.

**FlatBuffers or handles (A3).** In NMP the user asked for FlatBuffers instead of JSON
(2026-05-26) and still expected them after choosing UniFFI ("we are supposed to use flatbuffers for
passing things through the ffi", 2026-07-10); he never said whether UniFFI replaces them.
Recommended: no payload at all. Swift holds a handle to the Rust event and reads only the fields a
row shows.

```swift
note.content()      // 80 ns: copies this one string
note.createdAt()    // 5 ns
// FlatBuffers or a UniFFI record: Rust encodes every field of every event, shown or not
```

Measured on the Mac: a row's three fields cost about 0.2 µs to cross; a whole event as a UniFFI
record costs 4.5 µs, and 5,000 of them 21 ms, longer than a frame. FlatBuffers was not measured;
Swift would read it lazily, but Rust must still encode every event it sends. It would also be a
second format beside UniFFI's own, for the same crossing.

**New crates and where projections live (A1, A11).** Recommended: every app-facing crate carries
its UniFFI projection itself, always compiled, and two new crates hold what they share
(`fava-uniffi`) and the packaging command (`fava-cli`).

```rust
// recommended: crates/fava-profile/src/uniffi.rs, beside the Rust API in lib.rs
#[doc(hidden)]
#[fava_uniffi::export(name = "profile")]
pub fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey) -> Arc<LiveProfile> {
    LiveProfile::new(crate::profile(fava, key))
}
```

- **Recommended, always compiled.** A crate's API and its projection change together, and Bazel
  and Cargo build the same thing. Cost: Rust-only apps compile `uniffi` and its macros too, and
  see the hidden projection items (`uniffi_profile`, `LiveProfile`, `Arc<Self>` builder steps, the
  enums standing in for `Values`) as public Rust items: a second door kept out of the docs and out
  of use by review only (A2).
- **A `uniffi` Cargo feature per crate.** Rust-only apps compile nothing extra. Cost: every crate
  gets `#[cfg(feature = "uniffi")]`, and Bazel, which sets features per target, would need a second
  target per crate or would build a different crate than Cargo does. The hidden items exist only
  when the feature is on.
- **One `fava-swift` crate projecting every app-facing crate.** Keeps `uniffi` and every
  projection item out of the Rust crates, so a Rust app sees one door; the app's native crate
  already depends on all it chose, so the extra dependency costs little. Cost: every crate change
  breaks a second crate, it grows with every feature, and a third-party crate still projects
  itself, so there are two ways to do it.

**List deltas or list snapshots (A5, A12).** A feed of 5,000 loaded notes gets one new note.

- **Snapshot.** Swift gets one handle to the new list. SwiftUI then reads all 5,000 ids through
  FFI to diff: 5,000 crossings per update, about 65 µs with a `UInt64` id read by index or 0.6 ms
  with hex ids and an object per row (Mac). Rust rebuilds the ordered list, O(n log n). Nothing
  new in `fava-feed`.
- **Deltas.** Rust sends "inserted at 0: this event": one crossing. Swift applies it to the array
  of ids and handles it holds, and SwiftUI diffs ids already in Swift, with no crossing. Cost: a
  second ordered list, in Swift, kept in step with `fava-feed`'s, and a positional-change output in
  `fava-feed` (its Rust already folds `ObservationChange` deltas).

Your words lean to deltas ("delta-based even per-project might still be desirable", 2026-06-13).
Recommended: build the index-based snapshot first, since it changes no Rust crate, and let the
iPhone scroll test (step 7) decide, with new notes arriving during the swipe; switch to deltas if
the feed-update mark fails or if you prefer deltas now.
